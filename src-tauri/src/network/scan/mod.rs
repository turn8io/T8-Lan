//! Netwerkscan: ontdek alle bezette IP's in een bereik en verrijk camera's, NVR's,
//! intercoms, relaiskaarten en alarmpanelen met merk en type.
//!
//! Het bereik is standaard het eigen subnet van de gekozen adapter (uit IP en masker), of
//! een door de monteur opgegeven subnet. Twee routes:
//!
//! - **Eigen subnet (on-link):** ARP-sweep via de gekozen adapter, plus Hikvision SADP en
//!   ONVIF als multicast en een Devantech-broadcast (relaiskaarten).
//! - **Ander subnet (gerouteerd):** ARP en multicast komen niet door een router, dus daar
//!   bepalen een ping en enkele TCP-poorten of een adres leeft.
//!
//! In beide gevallen gaat er ook een ONVIF-probe rechtstreeks naar elk adres: die geeft het
//! type terug, ook als multicast niet aankomt en ook door een router heen.
//!
//! Bewust "rustig": korte poortchecks en gerichte fingerprints (NX op 7001, intercoms via
//! hun webpagina, Devantech op 17494 en ATS-identify op 5555/32000 alleen voor
//! niet-camera's, plus één Devantech-broadcast op 30303). Geen
//! poort-bruteforce, geen credential-tests.

mod devantech;
mod http;
mod intercom;
mod listen;
mod onvif;
mod oui;
mod probe;
mod range;
mod sadp;
mod xml;

pub use range::{plan, ScanPlan};

use crate::network::{ip, netsh, ping};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Korte timeout voor de TCP-poortchecks (klikbaarheid + camerabevestiging).
const PORT_TIMEOUT: Duration = Duration::from_millis(400);
/// Hoe lang we naar SADP-antwoorden (Hikvision) luisteren tijdens de scan.
const SADP_LISTEN: Duration = Duration::from_secs(3);
/// Hoe lang we naar ONVIF-antwoorden op de multicast-probe luisteren.
const ONVIF_LISTEN: Duration = Duration::from_millis(2500);
/// Luistertijd voor antwoorden op de Devantech-broadcast (relaiskaarten).
const DEVANTECH_LISTEN: Duration = Duration::from_millis(2500);
/// Luistertijd voor de ONVIF-probes per adres: drie rondes met een seconde ertussen, want
/// de eerste ronde valt deels weg zolang Windows de buren nog niet via ARP kent.
const ONVIF_UNICAST_LISTEN: Duration = Duration::from_millis(3500);
/// Veiligheidsplafond voor de ARP-fase. Alle probes vuren tegelijk: levende apparaten
/// antwoorden binnen milliseconden, lege adressen melden zich pas na de systeem-ARP-timeout
/// (~1–2 s). We wachten tot álle probes gemeld hebben (of dit plafond).
const ARP_MAX_WAIT: Duration = Duration::from_secs(3);
/// Tweede ARP-ronde voor adressen die in ronde één niet antwoordden. Bij honderden
/// gelijktijdige broadcasts (zeker via WiFi of een drukke switch) raakt wel eens een
/// request of reply kwijt; ronde twee vindt die alsnog.
const ARP_RETRY_WAIT: Duration = Duration::from_secs(2);
/// Plafond voor de leeft-het-check in een gerouteerd subnet: ping plus twee poortchecks.
const ROUTED_MAX_WAIT: Duration = Duration::from_secs(4);
const ROUTED_PING_MS: u32 = 800;
/// Poorten die een apparaat verraden dat geen ping beantwoordt (web en RTSP).
const ROUTED_PORTS: [u16; 2] = [80, 554];
/// Kleine stack voor de korte probe-threads (we vuren er honderden tegelijk af).
const PROBE_STACK: usize = 64 * 1024;
/// Hoe lang we na de sweep nog op de herkenning wachten. Een eerlijk apparaat is binnen een
/// halve minuut klaar; een traag of kwaadwillend apparaat mag de scan niet vasthouden.
const FINISH_WAIT: Duration = Duration::from_secs(45);
/// Zoveel apparaten neemt één ontdekkingsronde hooguit aan: meer dan er in het grootste
/// bereik passen, maar een einde aan een stroom verzonnen antwoorden.
const MAX_FOUND: usize = 1024;

/// Herkomst van merk en type, oplopend in betrouwbaarheid. De UI voegt meldingen voor
/// hetzelfde IP samen en laat per veld de hoogste rang winnen.
mod rank {
    /// Alleen een fabrikant uit het MAC-adres.
    pub const OUI: u8 = 1;
    /// ONVIF `name`-scope: op het apparaat aanpasbaar, dus minder hard dan `hardware`.
    pub const ONVIF_NAME: u8 = 2;
    pub const ONVIF_HARDWARE: u8 = 3;
    /// Het apparaat antwoordde op een zoekvraag van zijn eigen merk (SADP, Devantech).
    pub const ANSWERED: u8 = 4;
    /// Het apparaat heeft zichzelf geïdentificeerd (NX, intercom, ATS-paneel).
    pub const FINGERPRINT: u8 = 5;
}

/// Eén ontdekt apparaat. Het MAC-adres blijft bewust intern (alleen voor de OUI-lookup).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// IPv4-adres, bv. "192.168.1.64".
    pub ip: String,
    /// Merk ("Hikvision") of volledig productlabel ("Nx Witness V6.1"); `None` indien onbekend.
    pub brand: Option<String>,
    /// Typenummer ("DS-2CD2387G3-LIS2UY/SL"), los van het merk; `None` indien onbekend.
    pub model: Option<String>,
    /// Herkomst van merk en type, zie [`rank`]; 0 als geen van beide bekend is.
    pub rank: u8,
    /// `true` als het apparaat (vrijwel zeker) een camera of NVR is.
    pub is_camera: bool,
    /// Optionele derde regel (bv. firmware of de paneelnaam van een alarmsysteem).
    pub detail: Option<String>,
    /// Klikbare webinterface-URL, of `None` als er geen webpoort open staat.
    pub web_url: Option<String>,
}

/// Gebeurtenis tijdens een scan.
pub enum ScanEvent {
    Device(DeviceInfo),
    Progress { done: usize, total: usize },
    /// Iets waardoor de scan minder vindt dan mogelijk; de code wordt in de UI vertaald:
    /// `"sadp"` (multicast-socket mislukt), `"firewall"` (geen inkomende regel voor deze
    /// exe) of `"routed"` (ander subnet: geen ARP en SADP).
    Warning(&'static str),
}

/// Voer de scan uit. Roept `on_event` aan zodra een apparaat is ontdekt en verrijkt, zodat
/// de UI resultaten live toont. De callback komt vanuit meerdere worker-threads.
pub fn scan_devices<F>(plan: ScanPlan, on_event: F)
where
    F: Fn(ScanEvent) + Send + Sync + 'static,
{
    let on_event = Arc::new(on_event);
    let listeners = start_listeners(&plan, &on_event);
    let ScanPlan { iface, hosts, on_link } = plan;
    let total = hosts.len();
    if !on_link {
        on_event(ScanEvent::Warning("routed"));
    }

    let targets: Vec<String> = hosts.iter().map(Ipv4Addr::to_string).collect();
    let mut finder = Finder { iface, on_event: Arc::clone(&on_event), enriching: Vec::new() };
    let done = if on_link {
        // Ronde 1: álle ARP-probes tegelijk, via de gekozen adapter. Ronde 2: alleen de
        // adressen die niet antwoordden, als vangnet tegen verloren broadcasts.
        let arp = move |ip_addr: &str| ip::check_ip_conflict(ip_addr, Some(iface)).ok().flatten().map(Some);
        let (silent, done) = finder.sweep(targets, ARP_MAX_WAIT, arp, true);
        if !silent.is_empty() {
            // Voortgang blijft op het niveau van ronde 1 staan; ronde 2 is kort.
            finder.sweep(silent, ARP_RETRY_WAIT, arp, false);
        }
        done
    } else {
        let alive = move |ip_addr: &str| routed_alive(iface, ip_addr).then_some(None);
        finder.sweep(targets, ROUTED_MAX_WAIT, alive, true).1
    };
    // Niet-geantwoorde adressen (leeg) tellen als afgerond voor de voortgangsbalk.
    if done < total {
        on_event(ScanEvent::Progress { done: total, total });
    }

    wait_for(finder.enriching.into_iter().chain(listeners).collect(), FINISH_WAIT);
}

/// Alles wat naast de sweep zijn eigen antwoorden verzamelt, elk op een eigen draad.
fn start_listeners<F>(plan: &ScanPlan, on_event: &Arc<F>) -> Vec<thread::JoinHandle<()>>
where
    F: Fn(ScanEvent) + Send + Sync + 'static,
{
    type Job = fn(Ipv4Addr, &[Ipv4Addr], &dyn Fn(ScanEvent));
    // ONVIF rechtstreeks per adres: werkt ook als multicast niet aankomt of het bereik
    // achter een router ligt, en de modelinfo stroomt vaak al binnen vóór de sweep klaar is.
    let mut jobs: Vec<Job> = Vec::new();
    jobs.push(|iface, hosts, report| {
        onvif::discover_unicast(iface, hosts, ONVIF_UNICAST_LISTEN, |d| report(ScanEvent::Device(d)))
    });
    if plan.on_link {
        jobs.push(|iface, hosts, report| {
            let found = |d| report(ScanEvent::Device(d));
            if sadp::discover(iface, SADP_LISTEN, |ip| hosts.contains(&ip), found).is_err() {
                report(ScanEvent::Warning("sadp"));
            }
        });
        jobs.push(|iface, hosts, report| {
            onvif::discover(iface, ONVIF_LISTEN, |ip| hosts.contains(&ip), |d| report(ScanEvent::Device(d)))
        });
        // Devantech-relaiskaarten antwoorden op een broadcast, ook vanaf hun noodadres
        // in een ander subnet.
        jobs.push(|iface, hosts, report| {
            let found = |d| report(ScanEvent::Device(d));
            devantech::discover(iface, DEVANTECH_LISTEN, |ip| hosts.contains(&ip), found)
        });
        // SADP-antwoorden komen als multicast binnen en hebben de inkomende firewallregel
        // van de installer nodig; een exe op een andere plek heeft die niet.
        jobs.push(|_, _, report| {
            if !firewall_rule_present() {
                report(ScanEvent::Warning("firewall"));
            }
        });
    }

    let iface = plan.iface;
    let hosts = Arc::new(plan.hosts.clone());
    jobs.into_iter()
        .map(|job| {
            let (hosts, on_event) = (Arc::clone(&hosts), Arc::clone(on_event));
            thread::spawn(move || job(iface, &hosts, &*on_event))
        })
        .collect()
}

/// Wacht tot alle draden klaar zijn, maar niet langer dan `max_wait`; wie dan nog bezig is,
/// loopt los van de scan af.
fn wait_for(handles: Vec<thread::JoinHandle<()>>, max_wait: Duration) {
    let deadline = Instant::now() + max_wait;
    while Instant::now() < deadline && !handles.iter().all(|h| h.is_finished()) {
        thread::sleep(Duration::from_millis(50));
    }
}

/// Leeft dit adres in een gerouteerd subnet? Ping eerst, twee keer: bij honderden pings
/// tegelijk raakt er wel eens één kwijt (gemeten op een alarmpaneel). Apparaten die ICMP
/// negeren verraden zich via een open web- of RTSP-poort.
fn routed_alive(iface: Ipv4Addr, ip_addr: &str) -> bool {
    let ping = || ping::ping_once(ip_addr, ROUTED_PING_MS).rtt_ms.is_some();
    ping() || ping() || ROUTED_PORTS.iter().any(|&p| probe::port_open(iface, ip_addr, p, PORT_TIMEOUT))
}

/// Bestaat de inkomende firewallregel "T8-Lan" voor de exe die nu draait?
fn firewall_rule_present() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return true;
    };
    let exe = exe.to_string_lossy().to_lowercase();
    netsh::output("netsh.exe", &["advfirewall", "firewall", "show", "rule", "name=T8-Lan", "verbose"])
        .is_ok_and(|out| out.to_lowercase().contains(&exe))
}

/// Wat alle rondes van één scan delen: de kaart, waar ontdekte apparaten heen gaan, en de
/// draden die nog aan het verrijken zijn.
struct Finder<F> {
    iface: Ipv4Addr,
    on_event: Arc<F>,
    enriching: Vec<thread::JoinHandle<()>>,
}

impl<F: Fn(ScanEvent) + Send + Sync + 'static> Finder<F> {
    /// Eén ronde over `targets`: alle probes tegelijk, antwoorden via een channel, tot alle
    /// probes gemeld hebben of `max_wait` verstrijkt. `probe` geeft `Some(mac)` voor een bezet
    /// adres (`mac` is `None` als dat onbekend is, zoals achter een router) en `None` voor een
    /// leeg adres. Bezette adressen worden direct (parallel) verrijkt; met `report` meldt elk
    /// antwoord de voortgang. Geeft de adressen die (nog) niet bezet bleken, en hoeveel er antwoordden.
    fn sweep<C>(&mut self, targets: Vec<String>, max_wait: Duration, probe: C, report: bool) -> (Vec<String>, usize)
    where
        C: Fn(&str) -> Option<Option<String>> + Send + Copy + 'static,
    {
        let (iface, total) = (self.iface, targets.len());
        let mut pending: Vec<String> = targets.clone();
        let (tx, rx) = mpsc::channel::<(String, Option<Option<String>>)>();
        for ip_addr in targets {
            let tx = tx.clone();
            let _ = thread::Builder::new().stack_size(PROBE_STACK).spawn(move || {
                let found = probe(&ip_addr);
                let _ = tx.send((ip_addr, found));
            });
        }
        drop(tx);

        let deadline = Instant::now() + max_wait;
        let mut done = 0usize;
        while done < total {
            let remaining = match deadline.checked_duration_since(Instant::now()) {
                Some(r) if !r.is_zero() => r,
                _ => break,
            };
            match rx.recv_timeout(remaining) {
                Ok((ip_addr, found)) => {
                    done += 1;
                    if report {
                        (self.on_event)(ScanEvent::Progress { done, total });
                    }
                    if let Some(mac) = found {
                        pending.retain(|p| p != &ip_addr);
                        let on_event = Arc::clone(&self.on_event);
                        // Lukt een draad niet (te veel tegelijk), dan mist dit apparaat; `thread::spawn`
                        // zou het hele programma stoppen.
                        let spawned = thread::Builder::new().spawn(move || {
                            on_event(ScanEvent::Device(enrich(iface, &ip_addr, mac.as_deref())));
                        });
                        self.enriching.extend(spawned);
                    }
                }
                Err(_) => break,
            }
        }
        (pending, done)
    }
}

/// Verrijk een bezet IP met merk/product en een eventuele klikbare webinterface. `mac` is
/// `None` in een gerouteerd subnet; dan valt de OUI-herkenning weg.
///
/// Slimme volgorde: NX op 7001, dan intercoms (vóór de cameraclassificatie, want een 2N
/// heeft ook RTSP open en zou anders "camera, merk onbekend" worden), dan camera/NVR
/// (cameramerk via OUI of RTSP-poort 554). De Devantech-probe (17494) en de duurdere
/// ATS-alarmprobe (5555/32000) draaien we **alleen** als het apparaat géén camera/NVR is -
/// zo sturen we nooit zo'n packet naar camera's.
fn enrich(iface: Ipv4Addr, ip_addr: &str, mac: Option<&str>) -> DeviceInfo {
    let device = |brand: Option<String>, model, rank: u8, is_camera: bool, detail, web_url| DeviceInfo {
        ip: ip_addr.to_string(),
        rank: if brand.is_some() { rank } else { 0 },
        brand,
        model,
        is_camera,
        detail,
        web_url,
    };

    // NX-NVR (Network Optix) op 7001 wordt áltijd gecheckt: ook als er op poort 80 een
    // andere app draait, willen we weten dat 7001 een NX-server is.
    if let Some(product) = probe::nx_fingerprint(iface, ip_addr) {
        let url = format!("https://{ip_addr}:{}/static/index.html#/", probe::NX_PORT);
        return device(Some(product), None, rank::FINGERPRINT, true, None, Some(url));
    }

    // Webpoorten één keer checken: bepalen de klikbare URL en of een http-probe zin heeft.
    let http_open = probe::port_open(iface, ip_addr, 80, PORT_TIMEOUT);
    let https_open = probe::port_open(iface, ip_addr, 443, PORT_TIMEOUT);
    let url = web_url(ip_addr, http_open, https_open);

    if let Some(ic) = intercom::fingerprint(ip_addr, http_open, https_open) {
        return device(Some(ic.brand), ic.model, rank::FINGERPRINT, false, Some(ic.detail), Some(ic.web_url));
    }

    // Cameraherkenning via MAC-OUI (gratis) + RTSP-poort 554. Is het een camera, dan
    // tonen we het merk en slaan we de ATS-probe over. Ook een intercom die zijn type niet
    // gaf heeft RTSP open; die houdt zijn eigen merk en is geen "camera, merk onbekend".
    let rtsp_open = || probe::port_open(iface, ip_addr, 554, PORT_TIMEOUT);
    if let Some((brand, is_camera)) = with_video(mac, rtsp_open) {
        return device(brand.map(str::to_string), None, rank::OUI, is_camera, None, url);
    }

    // Geen camera → misschien een Devantech-relaiskaart (TCP 17494, alleen lezen).
    if let Some((model, detail)) = devantech::fingerprint(iface, ip_addr) {
        return device(Some(devantech::BRAND.to_string()), Some(model), rank::FINGERPRINT, false, Some(detail), url);
    }

    // Geen camera of relaiskaart → kandidaat-alarmpaneel. ATS-identify (Aritech/Carrier) op poort 5555,
    // fallback 32000: type/generatie/firmware op regel 2, paneelnaam op regel 3 (detail).
    if let Some((label, panel_name)) = probe::ats_fingerprint(iface, ip_addr) {
        return device(Some(label), None, rank::FINGERPRINT, false, Some(panel_name), url);
    }

    // Geen ATS-antwoord → val terug op een eventueel beveiligingsmerk via de OUI.
    let brand = mac.and_then(oui::lookup_other_brand).map(str::to_string);
    device(brand, None, rank::OUI, false, None, url)
}

/// Merk van een apparaat met beeld, en of het een camera is. `None` als het geen beeld geeft.
fn with_video(mac: Option<&str>, rtsp_open: impl Fn() -> bool) -> Option<(Option<&'static str>, bool)> {
    if let Some(brand) = mac.and_then(oui::lookup_brand) {
        return Some((Some(brand), true));
    }
    let other_brand = mac.and_then(oui::lookup_other_brand);
    rtsp_open().then_some((other_brand, other_brand.is_none()))
}

/// Klikbare webinterface-URL: poort 80 (http) heeft voorkeur, anders 443 (https).
fn web_url(ip_addr: &str, http_open: bool, https_open: bool) -> Option<String> {
    if http_open {
        Some(format!("http://{ip_addr}"))
    } else if https_open {
        Some(format!("https://{ip_addr}"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn slow_device_does_not_hold_the_scan() {
        let started = Instant::now();
        let slow = thread::spawn(|| thread::sleep(Duration::from_secs(5)));
        wait_for(vec![slow], Duration::from_millis(100));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn an_intercom_with_video_keeps_its_brand() {
        let look = |mac, rtsp| with_video(Some(mac), || rtsp);
        assert_eq!(look("7C:1E:B3:00:00:01", true), Some((Some("2N intercom"), false)));
        assert_eq!(look("7C:1E:B3:00:00:01", false), None);
        assert_eq!(look("44:19:B6:00:00:01", false), Some((Some("Hikvision"), true)));
        assert_eq!(look("AB:CD:EF:00:00:01", true), Some((None, true)));
        assert_eq!(with_video(None, || true), Some((None, true)));
    }

    /// Live: `T8_SCAN_IP=192.168.1.225 cargo test --lib scan_live -- --ignored --nocapture`,
    /// optioneel met `T8_SCAN_MASK` en `T8_SCAN_TARGET` (ander subnet).
    #[test]
    #[ignore]
    fn scan_live() {
        let iface = std::env::var("T8_SCAN_IP").expect("T8_SCAN_IP");
        let mask = std::env::var("T8_SCAN_MASK").ok();
        let target = std::env::var("T8_SCAN_TARGET").ok();
        let plan = plan(&iface, mask.as_deref(), target.as_deref()).expect("plan");
        println!("{} adressen, on_link={}", plan.hosts.len(), plan.on_link);
        let found: Arc<Mutex<Vec<DeviceInfo>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&found);
        let start = Instant::now();
        scan_devices(plan, move |ev| match ev {
            ScanEvent::Device(d) => sink.lock().unwrap().push(d),
            ScanEvent::Warning(w) => println!("waarschuwing: {w}"),
            ScanEvent::Progress { .. } => {}
        });
        let mut list = found.lock().unwrap().clone();
        list.sort_by_key(|d| d.ip.parse::<Ipv4Addr>().map(u32::from).unwrap_or(0));
        println!("scan in {:.1}s, {} meldingen", start.elapsed().as_secs_f32(), list.len());
        for d in &list {
            println!(
                "  {:<15} r{} {:<24} {:<26} {:<34} {}",
                d.ip,
                d.rank,
                d.brand.as_deref().unwrap_or("-"),
                d.model.as_deref().unwrap_or("-"),
                d.detail.as_deref().unwrap_or(""),
                d.web_url.as_deref().unwrap_or("")
            );
        }
    }
}
