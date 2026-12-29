//! Gedeelde switch-logica, gebruikt door tray, hotkeys, SSID-watcher en IPC.
//! Houdt gateway-berekening, DNS, recents-bijwerken, tray-tooltip en events
//! op één plek zodat alle triggers identiek gedrag vertonen.

use crate::changes;
use crate::network::dhcp::DhcpServer;
use crate::network::{adapter, dns, ip};
use crate::settings::{self, DnsPreset, DnsSettings, GatewayMode, RecentIp, Settings};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

/// Een Windows-melding: voor wat de gebruiker moet weten terwijl het venster dicht kan zijn,
/// zoals na een sneltoets.
pub fn notice(app: &AppHandle, body: &str) {
    let _ = app.notification().builder().title("T8-Lan").body(body).show();
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreviousConfig {
    pub adapter_name: String,
    pub was_dhcp: bool,
    pub ip: Option<String>,
    pub subnet: Option<String>,
    pub gateway: Option<String>,
    /// De DNS-servers die met de hand waren ingesteld; leeg als ze van de DHCP-server kwamen.
    /// `None` als dat niet te lezen was, of bij herstelgegevens van 0.6.3 en ouder.
    #[serde(default)]
    pub dns: Option<Vec<Ipv4Addr>>,
}

pub struct UndoState {
    pub prev: Mutex<Option<PreviousConfig>>,
    pub next: Mutex<Option<PreviousConfig>>,
}

impl UndoState {
    pub fn new() -> Self {
        Self {
            prev: Mutex::new(None),
            next: Mutex::new(None),
        }
    }
}

/// Eén wijziging aan de netwerkkaarten tegelijk: twee netsh-opdrachten door elkaar geven een
/// half ingestelde kaart, en een dubbele klik maakt "ongedaan maken" onbruikbaar.
static TURN: Mutex<()> = Mutex::new(());

/// Wacht op je beurt om een netwerkkaart te wijzigen.
pub fn wait_turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Als [`wait_turn`], maar met een foutmelding als er al een wijziging loopt.
pub fn take_turn() -> Result<MutexGuard<'static, ()>, String> {
    match TURN.try_lock() {
        Ok(guard) => Ok(guard),
        Err(TryLockError::Poisoned(e)) => Ok(e.into_inner()),
        Err(TryLockError::WouldBlock) => Err(say!(
            "Er loopt nog een andere wijziging. Wacht even en probeer het opnieuw.",
            "Another change is still running. Wait a moment and try again."
        )),
    }
}

/// De beurt bij de start, voor `work` op een eigen draad: Windows kan er lang over doen en het
/// venster wacht daar niet op. Komt pas terug als die draad de beurt heeft, zodat er niets voor
/// kan dringen.
pub fn first_turn(work: impl FnOnce() + Send + 'static) {
    let (ready, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _turn = wait_turn();
        let _ = ready.send(());
        work();
    });
    let _ = wait.recv();
}

/// De beurt bij het afsluiten. Hooguit tien seconden wachten: een lopende wissel werkt aan het
/// eind het systeemvak bij en heeft daar de hoofddraad voor nodig, die hier staat te wachten.
pub fn last_turn() -> Option<MutexGuard<'static, ()>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match take_turn() {
            Ok(turn) => return Some(turn),
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
}

/// De beurt voor een wissel van `adapter_name`. Een wifi-regel wacht, een klik of sneltoets
/// niet. Zolang de eigen DHCP-server op de kaart draait, blijft die kaart zoals hij is.
fn turn_for(app: &AppHandle, adapter_name: &str, trigger: &str) -> Result<MutexGuard<'static, ()>, String> {
    let turn = if trigger == "ssid" { wait_turn() } else { take_turn()? };
    not_serving(app, adapter_name)?;
    Ok(turn)
}

/// Fout als de eigen DHCP-server op deze kaart draait.
pub fn not_serving(app: &AppHandle, adapter_name: &str) -> Result<(), String> {
    match app.try_state::<Arc<DhcpServer>>().and_then(|s| s.adapter()) {
        Some(serving) if serving == adapter_name => {
            Err(say!(
                "De DHCP-server draait op {adapter_name}. Zet die eerst uit op het tabblad DHCP.",
                "The DHCP server is running on {adapter_name}. Switch it off on the DHCP tab first."
            ))
        }
        _ => Ok(()),
    }
}

pub fn capture_current(adapter_name: &str) -> Option<PreviousConfig> {
    let adapters = adapter::list_adapters().ok()?;
    let a = adapters.into_iter().find(|a| a.friendly_name == adapter_name)?;
    Some(PreviousConfig {
        dns: dns::own(a.luid),
        adapter_name: a.friendly_name,
        was_dhcp: a.is_dhcp,
        ip: a.current_ip,
        subnet: a.current_subnet,
        gateway: a.current_gateway,
    })
}

/// Zet een eerder vastgelegde configuratie terug op zijn adapter. Gebruikt door undo/redo
/// en door de DHCP-server (herstel bij stoppen). Een statische config zonder gateway
/// (zoals de DHCP-server die zelf zet) wordt ook zonder gateway hersteld.
pub fn apply_config(app: &AppHandle, cfg: &PreviousConfig) -> Result<(), String> {
    tell_restoring(app, &cfg.adapter_name);
    restore(cfg)
}

pub fn tell_restoring(app: &AppHandle, card: &str) {
    crate::tray::update_tooltip(app, &say!(
        "T8-Lan: zet {card} terug...",
        "T8-Lan: restoring {card}..."
    ));
}

/// Hetzelfde zonder de melding bij het systeemvak, voor als dat er nog niet is.
pub fn restore(cfg: &PreviousConfig) -> Result<(), String> {
    changes::restore_address(cfg)?;
    let now = capture_current(&cfg.adapter_name);
    let Some(servers) = dns_to_restore(cfg, now.as_ref())? else {
        return Ok(());
    };
    // Het hulpdeel zette ze al mee terug. Staan ze er nu niet, dan pasten ze niet in de vraag.
    let set = match changes::helper() {
        Some(_) => Err(servers.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>().join(", ")),
        None => dns::set(&cfg.adapter_name, servers),
    };
    set.map_err(|e| say!(
        "Het adres staat weer goed, maar de DNS-servers niet. Stel die in Windows zelf in. ({e})",
        "The address has been restored, but the DNS servers have not. Set them yourself in Windows. ({e})"
    ))
}

/// Welke DNS-servers er nog terug moeten; `None` als er niets hoeft te gebeuren. Staan ze al
/// goed, dan blijven we eraf: dat scheelt tijd als Windows wordt afgesloten. Weten we niet wat er
/// stond, dan blijven we er ook af, met een melding: wissen zou een eigen instelling kosten.
fn dns_to_restore<'a>(cfg: &'a PreviousConfig, now: Option<&PreviousConfig>) -> Result<Option<&'a [Ipv4Addr]>, String> {
    let current = now.and_then(|n| n.dns.as_deref());
    match cfg.dns.as_deref() {
        Some(wanted) => Ok((current != Some(wanted)).then_some(wanted)),
        // Adres en DNS allebei van de DHCP-server: dan is er niets meer om naar te kijken.
        None if cfg.was_dhcp && current.is_some_and(<[_]>::is_empty) => Ok(None),
        None => Err(say!(
            "Het adres staat weer goed. T8-Lan weet niet welke DNS-servers er stonden; kijk die na in Windows.",
            "The address has been restored. T8-Lan does not know which DNS servers were set; check them in Windows."
        )),
    }
}

pub fn restore_address(cfg: &PreviousConfig) -> Result<(), String> {
    if cfg.was_dhcp {
        return ip::set_dhcp(&cfg.adapter_name);
    }
    match (&cfg.ip, &cfg.subnet, &cfg.gateway) {
        (Some(ip_addr), Some(subnet), Some(gateway)) => {
            ip::set_static(&cfg.adapter_name, ip_addr, subnet, gateway)
        }
        (Some(ip_addr), Some(subnet), None) => {
            ip::set_static_no_gateway(&cfg.adapter_name, ip_addr, subnet)
        }
        _ => Err(incomplete()),
    }
}

pub fn incomplete() -> String {
    say!(
        "De vorige instelling is niet compleet. Stel de netwerkkaart zelf in op het tabblad Adapter.",
        "The previous setting is incomplete. Set the network card yourself on the Adapter tab."
    )
}

/// Onthoud de stand van voor de wissel voor "ongedaan maken"; een nieuwe wissel maakt "opnieuw" leeg.
fn record_undo(app: &AppHandle, adapter_name: &str) {
    let Some(state) = app.try_state::<Arc<UndoState>>() else { return };
    if let (Some(prev), Ok(mut guard)) = (capture_current(adapter_name), state.prev.lock()) {
        *guard = Some(prev);
    }
    if let Ok(mut guard) = state.next.lock() {
        *guard = None;
    }; // de `;` geeft het slot terug voor `state` verdwijnt (Rust 2021)
}

fn compute_gateway(ip: &str, subnet: &str, s: &Settings) -> Result<String, String> {
    if s.gateway_mode == GatewayMode::Manual {
        return s
            .gateway_manual
            .clone()
            .filter(|g| !g.is_empty())
            .ok_or_else(|| say!(
                "Vul eerst een gateway in op het tabblad Adapter.",
                "Enter a gateway on the Adapter tab first."
            ));
    }
    let ip_addr: Ipv4Addr = ip.parse().map_err(|_| ip::bad_ip(ip))?;
    let mask_addr: Ipv4Addr = subnet.parse().map_err(|_| ip::bad_mask(subnet))?;
    let network = u32::from(ip_addr) & u32::from(mask_addr);
    let host_bits = !u32::from(mask_addr);
    let host = match s.gateway_mode {
        GatewayMode::AutoLast => host_bits.saturating_sub(1),
        _ => 1,
    };
    Ok(Ipv4Addr::from(network | host).to_string())
}

/// Primaire en optionele secundaire DNS volgens de voorkeur in de DNS-tab.
pub(crate) fn resolve_dns(dns: &DnsSettings) -> (String, Option<String>) {
    match dns.preset {
        DnsPreset::Cloudflare => ("1.1.1.1".into(), Some("1.0.0.1".into())),
        DnsPreset::Google => ("8.8.8.8".into(), Some("8.8.4.4".into())),
        DnsPreset::Opendns => ("208.67.222.222".into(), Some("208.67.220.220".into())),
        DnsPreset::Quad9 => ("9.9.9.9".into(), Some("149.112.112.112".into())),
        DnsPreset::Custom => {
            // Een oudere versie bewaarde bij elke toetsaanslag, dus er kan een half adres staan.
            let valid = |s: &Option<String>| s.clone().filter(|s| s.parse::<Ipv4Addr>().is_ok());
            (valid(&dns.custom_primary).unwrap_or_default(), valid(&dns.custom_secondary))
        }
    }
}

/// De DNS-servers die met een vast adres meegaan; leeg als ze moeten blijven zoals ze zijn.
fn dns_for_static(dns: &DnsSettings) -> Vec<Ipv4Addr> {
    let (primary, secondary) = resolve_dns(dns);
    if !dns.apply_on_switch || primary.is_empty() {
        return Vec::new();
    }
    [Some(primary), secondary].into_iter().flatten().filter_map(|s| s.parse().ok()).collect()
}

fn bump_recent(s: &mut Settings, adapter: &str, ip: &str) {
    let list = s
        .recent_ips_by_adapter
        .entry(adapter.to_string())
        .or_default();
    let label = list.iter().find(|r| r.ip == ip).and_then(|r| r.label.clone());
    list.retain(|r| r.ip != ip);
    list.insert(
        0,
        RecentIp {
            ip: ip.to_string(),
            label,
            last_used: Some(crate::util::now_ms()),
        },
    );
    list.truncate(5);
}

fn emit_result(app: &AppHandle, ok: bool, msg: String, trigger: &str) {
    let _ = app.emit(
        "switch-result",
        serde_json::json!({ "ok": ok, "msg": msg, "trigger": trigger }),
    );
}

/// Een gelukte wissel; bij een sneltoets is het venster vaak dicht, dus dan ook een Windows-melding.
fn done(app: &AppHandle, trigger: &str, msg: String) {
    if trigger == "hotkey" {
        notice(app, &format!("✓ {msg}"));
    }
    emit_result(app, true, msg, trigger);
}

pub fn no_card_chosen() -> String {
    say!(
        "Er is nog geen netwerkkaart gekozen. Kies er een op het tabblad Adapter.",
        "No network card has been chosen yet. Choose one on the Adapter tab."
    )
}

/// Markeer een mislukte switch: optionele hotkey-toast en een `switch-result`-event
/// met de foutmelding. Gedeeld door alle faalpaden.
pub fn fail(app: &AppHandle, trigger: &str, msg: String) {
    if trigger == "hotkey" {
        notice(app, &format!("✗ {msg}"));
    }
    emit_result(app, false, msg, trigger);
}

/// Meldt hoe een wissel afliep aan het venster, en geeft het de aanroeper terug.
fn report(app: &AppHandle, trigger: &str, outcome: Result<String, String>) -> Result<(), String> {
    match outcome {
        Ok(msg) => {
            done(app, trigger, msg);
            Ok(())
        }
        Err(e) => {
            fail(app, trigger, e.clone());
            Err(e)
        }
    }
}

/// Zet de kaart op DHCP. Blokkeert: aanroepen vanaf een eigen draad.
pub fn do_dhcp(app: &AppHandle, adapter_name: &str, trigger: &str) -> Result<(), String> {
    report(app, trigger, dhcp(app, adapter_name, trigger))
}

/// Zet de kaart op een vast adres, met masker, gateway en DNS uit de instellingen, en zet het adres
/// bovenaan de recente. Blokkeert: aanroepen vanaf een eigen draad.
pub fn do_static(app: &AppHandle, adapter_name: &str, ip_addr: &str, trigger: &str) -> Result<(), String> {
    report(app, trigger, fixed(app, adapter_name, ip_addr, trigger))
}

fn dhcp(app: &AppHandle, adapter_name: &str, trigger: &str) -> Result<String, String> {
    let _turn = turn_for(app, adapter_name, trigger)?;
    record_undo(app, adapter_name);
    crate::tray::update_tooltip(app, &say!("T8-Lan: zet {adapter_name} op DHCP...", "T8-Lan: switching {adapter_name} to DHCP..."));
    changes::to_dhcp(adapter_name)?;
    Ok(say!("DHCP op {adapter_name}", "DHCP on {adapter_name}"))
}

fn fixed(app: &AppHandle, adapter_name: &str, ip_addr: &str, trigger: &str) -> Result<String, String> {
    let _turn = turn_for(app, adapter_name, trigger)?;
    // Niet met de standaard verder: dan krijgt de kaart een ander masker en andere DNS dan gekozen.
    let s = settings::load(app)?;
    let subnet = s.subnet.clone();
    ip::check_static(ip_addr, &subnet)?;
    let gateway = compute_gateway(ip_addr, &subnet, &s)?;
    record_undo(app, adapter_name);

    crate::tray::update_tooltip(app, &say!("T8-Lan: stelt {ip_addr} in...", "T8-Lan: setting {ip_addr}..."));

    changes::to_static(adapter_name, ip_addr, &subnet, &gateway, &dns_for_static(&s.dns))?;
    let _ = settings::update(app, |s| bump_recent(s, adapter_name, ip_addr));
    let _ = crate::tray::rebuild(app);
    Ok(say!("Statisch {ip_addr} op {adapter_name}", "Static {ip_addr} on {adapter_name}"))
}

/// Ping-timeout voor de internetcheck in de tray. Ruim genomen: via 4G/hotspots of een
/// drukke klantrouter zit een DNS-ping geregeld boven de 700 ms, en dat is geen "offline".
const TRAY_PING_TIMEOUT_MS: u32 = 1500;

/// Tray-status: de tekst (modus + IP van de gekozen adapter) en de responstijd van de
/// internetcheck (ping naar de ingestelde DNS, fallback 1.1.1.1), `None` bij geen
/// antwoord. De aanroeper bepaalt met hysterese en recente geschiedenis of het oranje
/// (wisselvallig) of rood (offline) wordt; één gemiste ping is nog geen storing.
pub fn tray_status(app: &AppHandle) -> (String, Option<u32>) {
    let s = settings::load(app).unwrap_or_default();
    let (dns, _) = resolve_dns(&s.dns);
    let target = if dns.is_empty() { "1.1.1.1" } else { &dns };
    let rtt = crate::network::ping::ping_once(target, TRAY_PING_TIMEOUT_MS).rtt_ms;

    let adapters = match adapter::list_adapters() {
        Ok(a) => a,
        Err(_) => return ("T8-Lan".into(), rtt),
    };
    let selected = match &s.selected_adapter {
        Some(r) => adapters.iter().find(|a| a.friendly_name == r.friendly_name),
        None => adapters.iter().find(|a| a.is_up && a.current_ip.is_some()),
    };
    let text = match selected {
        Some(a) => {
            let mode = if a.is_dhcp { "DHCP".into() } else { say!("Statisch", "Static") };
            match &a.current_ip {
                Some(ip) => format!("{mode} {ip}"),
                None => say!("{mode}, geen IP", "{mode}, no IP"),
            }
        }
        None => say!("geen netwerkkaart", "no network card"),
    };
    (text, rtt)
}

pub fn selected_adapter_name(app: &AppHandle) -> Option<String> {
    settings::load(app)
        .ok()
        .and_then(|s| s.selected_adapter.map(|r| r.friendly_name))
}

/// Er is maar een beurt in het hele programma; proeven die hem pakken gaan na elkaar.
#[cfg(test)]
pub(crate) static ALONE: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::GatewayMode;

    /// H2: opruimen bij de start mag het venster niet ophouden, en er mag niets voordringen.
    #[test]
    fn slow_clean_up_holds_the_turn_but_not_the_start() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let (finish, slow) = std::sync::mpsc::channel::<()>();
        let started = Instant::now();
        first_turn(move || {
            let _ = slow.recv_timeout(Duration::from_secs(5));
        });
        assert!(started.elapsed() < Duration::from_secs(2), "de start wacht op het opruimen");
        assert!(take_turn().is_err(), "een wissel dringt voor tijdens het opruimen");
        drop(finish);
        drop(wait_turn());
    }

    #[test]
    fn only_one_switch_at_a_time() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let first = take_turn().unwrap();
        assert!(take_turn().is_err());
        drop(first);
        assert!(take_turn().is_ok());
    }

    #[test]
    fn a_half_typed_dns_server_is_not_used() {
        let mut dns = Settings::default().dns;
        dns.preset = DnsPreset::Custom;
        dns.custom_primary = Some("1.1.".into());
        dns.custom_secondary = Some("9.9.9.9".into());
        assert_eq!(resolve_dns(&dns), (String::new(), Some("9.9.9.9".into())));
        assert!(dns_for_static(&dns).is_empty());
        dns.preset = DnsPreset::Quad9;
        dns.apply_on_switch = true;
        assert_eq!(dns_for_static(&dns), [Ipv4Addr::new(9, 9, 9, 9), Ipv4Addr::new(149, 112, 112, 112)]);
        dns.apply_on_switch = false;
        assert!(dns_for_static(&dns).is_empty());
    }

    #[test]
    fn own_dns_servers_come_back() {
        let own = vec![Ipv4Addr::new(9, 9, 9, 9), Ipv4Addr::new(1, 1, 1, 1)];
        let nothing: &[Ipv4Addr] = &[];
        let config = |was_dhcp, dns: Option<&[Ipv4Addr]>| PreviousConfig {
            adapter_name: "Ethernet".into(),
            was_dhcp,
            ip: None,
            subnet: None,
            gateway: None,
            dns: dns.map(<[Ipv4Addr]>::to_vec),
        };
        let (automatic, unknown) = (config(true, Some(&[])), config(true, None));
        for was_dhcp in [true, false] {
            let before = config(was_dhcp, Some(&own));
            // Weg, onleesbaar of kaart niet te zien: terugzetten. Staat het er nog: afblijven.
            for now in [Some(&automatic), Some(&unknown), None] {
                assert_eq!(dns_to_restore(&before, now), Ok(Some(&own[..])), "{was_dhcp}");
            }
            assert_eq!(dns_to_restore(&before, Some(&before)), Ok(None), "{was_dhcp}");
            // De volgorde telt mee: Windows vraagt de eerste server het eerst.
            let swapped = config(was_dhcp, Some(&[own[1], own[0]]));
            assert_eq!(dns_to_restore(&before, Some(&swapped)), Ok(Some(&own[..])), "{was_dhcp}");
            // Kwam het van de DHCP-server, dan mag er geen eigen server blijven staan.
            let none = config(was_dhcp, Some(&[]));
            assert_eq!(dns_to_restore(&none, Some(&before)), Ok(Some(nothing)), "{was_dhcp}");
        }
        // Niet bekend wat er stond (ook bij herstelgegevens van 0.6.3): afblijven en het zeggen.
        assert!(dns_to_restore(&unknown, Some(&config(true, Some(&own)))).is_err());
        assert!(dns_to_restore(&unknown, None).is_err());
        assert!(dns_to_restore(&config(false, None), Some(&automatic)).is_err());
        assert_eq!(dns_to_restore(&unknown, Some(&automatic)), Ok(None));
    }

    /// Leest alleen. Zonder de DNS-servers in de vastgelegde stand valt er later niets terug te zetten.
    #[test]
    fn the_current_setting_includes_the_dns_servers() {
        for a in adapter::list_adapters().unwrap().iter().filter(|a| a.is_up) {
            let now = capture_current(&a.friendly_name).unwrap();
            assert!(now.dns.is_some(), "{}", a.description);
            assert_eq!(now.dns, dns::own(a.luid), "{}", a.description);
        }
    }

    fn settings_with(mode: GatewayMode, manual: Option<&str>) -> Settings {
        Settings { gateway_mode: mode, gateway_manual: manual.map(str::to_string), ..Default::default() }
    }

    #[test]
    fn gateway_auto_first_is_dot_one() {
        let s = settings_with(GatewayMode::AutoFirst, None);
        assert_eq!(
            compute_gateway("192.168.1.50", "255.255.255.0", &s).unwrap(),
            "192.168.1.1"
        );
    }

    #[test]
    fn gateway_auto_last_is_dot_254() {
        let s = settings_with(GatewayMode::AutoLast, None);
        assert_eq!(
            compute_gateway("192.168.1.50", "255.255.255.0", &s).unwrap(),
            "192.168.1.254"
        );
    }

    #[test]
    fn gateway_auto_first_respects_mask() {
        // /16 → eerste host is x.x.0.1
        let s = settings_with(GatewayMode::AutoFirst, None);
        assert_eq!(
            compute_gateway("10.5.20.30", "255.255.0.0", &s).unwrap(),
            "10.5.0.1"
        );
    }

    #[test]
    fn gateway_manual_returns_configured_value() {
        let s = settings_with(GatewayMode::Manual, Some("10.0.0.9"));
        assert_eq!(
            compute_gateway("192.168.1.50", "255.255.255.0", &s).unwrap(),
            "10.0.0.9"
        );
    }

    #[test]
    fn gateway_manual_missing_is_error() {
        let s = settings_with(GatewayMode::Manual, None);
        assert!(compute_gateway("192.168.1.50", "255.255.255.0", &s).is_err());
    }

    #[test]
    fn gateway_invalid_ip_is_error() {
        let s = settings_with(GatewayMode::AutoFirst, None);
        assert!(compute_gateway("geen-ip", "255.255.255.0", &s).is_err());
    }
}
