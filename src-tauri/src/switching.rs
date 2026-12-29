//! Gedeelde switch-logica, gebruikt door tray, hotkeys, SSID-watcher en IPC.
//! Houdt gateway-berekening, DNS, recents-bijwerken, tray-tooltip en events
//! op één plek zodat alle triggers identiek gedrag vertonen.

use crate::network::dhcp::DhcpServer;
use crate::network::{adapter, dns, ip};
use crate::settings::{self, DnsPreset, DnsSettings, GatewayMode, RecentIp, Settings};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

/// Show a Windows toast — only used for hotkey-triggered switches, since the
/// window is closed then and the in-app pulse is invisible.
fn toast_hotkey(app: &AppHandle, body: &str) {
    let _ = app
        .notification()
        .builder()
        .title("T8-Lan")
        .body(body)
        .show();
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreviousConfig {
    pub adapter_name: String,
    pub was_dhcp: bool,
    pub ip: Option<String>,
    pub subnet: Option<String>,
    pub gateway: Option<String>,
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
    let card = &cfg.adapter_name;
    crate::tray::update_tooltip(app, &say!(
        "T8-Lan: zet {card} terug...",
        "T8-Lan: restoring {card}..."
    ));
    restore(cfg)
}

/// Hetzelfde zonder de melding bij het systeemvak, voor als dat er nog niet is.
pub fn restore(cfg: &PreviousConfig) -> Result<(), String> {
    if cfg.was_dhcp {
        ip::set_dhcp(&cfg.adapter_name)?;
        let _ = dns::set_dhcp_dns(&cfg.adapter_name);
        return Ok(());
    }
    match (&cfg.ip, &cfg.subnet, &cfg.gateway) {
        (Some(ip_addr), Some(subnet), Some(gateway)) => {
            ip::set_static(&cfg.adapter_name, ip_addr, subnet, gateway)
        }
        (Some(ip_addr), Some(subnet), None) => {
            ip::set_static_no_gateway(&cfg.adapter_name, ip_addr, subnet)
        }
        _ => Err(say!(
            "De vorige instelling is niet compleet. Stel de netwerkkaart zelf in op het tabblad Adapter.",
            "The previous setting is incomplete. Set the network card yourself on the Adapter tab."
        )),
    }
}

fn record_undo(app: &AppHandle, adapter_name: &str) {
    if let Some(state) = app.try_state::<Arc<UndoState>>() {
        if let Some(prev) = capture_current(adapter_name) {
            if let Ok(mut guard) = state.prev.lock() {
                *guard = Some(prev);
            }
        }
        // A new switch invalidates any pending redo.
        if let Ok(mut guard) = state.next.lock() {
            *guard = None;
        }
    }
}

pub fn compute_gateway(ip: &str, subnet: &str, s: &Settings) -> Result<String, String> {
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
        toast_hotkey(app, &format!("✓ {msg}"));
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
        toast_hotkey(app, &format!("✗ {msg}"));
    }
    emit_result(app, false, msg, trigger);
}

/// Switch the given adapter to DHCP. Blocking — call from a worker thread.
pub fn do_dhcp(app: &AppHandle, adapter_name: &str, trigger: &str) {
    let _turn = match turn_for(app, adapter_name, trigger) {
        Ok(turn) => turn,
        Err(e) => return fail(app, trigger, e),
    };
    record_undo(app, adapter_name);
    crate::tray::update_tooltip(app, &say!("T8-Lan: zet {adapter_name} op DHCP...", "T8-Lan: switching {adapter_name} to DHCP..."));
    match ip::set_dhcp(adapter_name) {
        Ok(()) => {
            let _ = dns::set_dhcp_dns(adapter_name);
            done(app, trigger, say!("DHCP op {adapter_name}", "DHCP on {adapter_name}"));
        }
        Err(e) => fail(app, trigger, e),
    }
}

/// Switch the given adapter to a static IP, applying subnet/gateway/DNS from
/// settings and updating the recents list. Blocking — call from a worker thread.
pub fn do_static(app: &AppHandle, adapter_name: &str, ip_addr: &str, trigger: &str) {
    let _turn = match turn_for(app, adapter_name, trigger) {
        Ok(turn) => turn,
        Err(e) => return fail(app, trigger, e),
    };
    let s = settings::load(app).unwrap_or_default();
    let subnet = s.subnet.clone();
    if let Err(e) = ip::check_static(ip_addr, &subnet) {
        return fail(app, trigger, e);
    }
    let gateway = match compute_gateway(ip_addr, &subnet, &s) {
        Ok(g) => g,
        Err(e) => {
            return fail(app, trigger, e);
        }
    };
    record_undo(app, adapter_name);

    crate::tray::update_tooltip(app, &say!("T8-Lan: stelt {ip_addr} in...", "T8-Lan: setting {ip_addr}..."));

    match ip::set_static(adapter_name, ip_addr, &subnet, &gateway) {
        Ok(()) => {
            if s.dns.apply_on_switch {
                let (p, sec) = resolve_dns(&s.dns);
                if !p.is_empty() {
                    let _ = dns::set_static_dns(adapter_name, &p, sec.as_deref());
                }
            }
            let _ = settings::update(app, |s| bump_recent(s, adapter_name, ip_addr));
            let _ = crate::tray::rebuild(app);
            done(app, trigger, say!("Statisch {ip_addr} op {adapter_name}", "Static {ip_addr} on {adapter_name}"));
        }
        Err(e) => fail(app, trigger, e),
    }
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
    let dns_target = {
        let (p, _) = resolve_dns(&s.dns);
        if p.is_empty() { "1.1.1.1".to_string() } else { p }
    };
    let rtt = crate::network::ping::ping_once(&dns_target, TRAY_PING_TIMEOUT_MS).rtt_ms;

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

/// Resolve the most recent static IP for the selected adapter (for the static hotkey).
pub fn last_static_ip(app: &AppHandle) -> Option<(String, String)> {
    let s = settings::load(app).unwrap_or_default();
    let adapter = s.selected_adapter.as_ref()?.friendly_name.clone();
    let ip = s
        .recent_ips_by_adapter
        .get(&adapter)
        .and_then(|list| list.first())
        .map(|r| r.ip.clone())?;
    Some((adapter, ip))
}

pub fn selected_adapter_name(app: &AppHandle) -> Option<String> {
    settings::load(app)
        .ok()
        .and_then(|s| s.selected_adapter.map(|r| r.friendly_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::GatewayMode;

    /// Er is maar een beurt in het hele programma; proeven die hem pakken gaan na elkaar.
    static ALONE: Mutex<()> = Mutex::new(());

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
    }

    fn settings_with(mode: GatewayMode, manual: Option<&str>) -> Settings {
        let mut s = Settings::default();
        s.gateway_mode = mode;
        s.gateway_manual = manual.map(str::to_string);
        s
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
