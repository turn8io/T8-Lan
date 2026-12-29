use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

const SETTINGS_FILE: &str = "settings.json";
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub version: u32,
    #[serde(default)]
    pub selected_adapter: Option<AdapterRef>,
    #[serde(default = "default_subnet")]
    pub subnet: String,
    #[serde(default = "default_gateway_mode")]
    pub gateway_mode: GatewayMode,
    #[serde(default)]
    pub gateway_manual: Option<String>,
    #[serde(default)]
    pub dns: DnsSettings,
    #[serde(default)]
    pub recent_ips_by_adapter: HashMap<String, Vec<RecentIp>>,
    #[serde(default)]
    pub ping: PingSettings,
    #[serde(default)]
    pub window: Option<WindowPos>,
    #[serde(default = "default_true")]
    pub global_hotkey_enabled: bool,
    #[serde(default = "default_hotkey_dhcp")]
    pub hotkey_dhcp: String,
    #[serde(default = "default_hotkey_static")]
    pub hotkey_static: String,
    #[serde(default)]
    pub ssid_rules: Vec<SsidRule>,
    #[serde(default)]
    pub examples_seeded: bool,
    /// Door de monteur bewaarde scanbereiken ("192.168.101.1-254"), naast het eigen subnet.
    #[serde(default)]
    pub scan_ranges: Vec<String>,
    /// Automatisch starten bij aanmelden (Taakplanner-taak). Standaard aan: T8-Lan is
    /// bedoeld als altijd-aanwezige tray-tool.
    #[serde(default = "default_true")]
    pub autostart: bool,
    #[serde(default)]
    pub dhcp: DhcpSettings,
    /// UI-taal: "auto" (Windows-weergavetaal) of een vaste code (nl, en, de, fr, it, es).
    #[serde(default = "default_language")]
    pub language: String,
    /// Update-melding: versie waarvoor de gebruiker "10 starts niet tonen" koos, en het
    /// resterende aantal starts. Een nieuwere versie dan de gesnoozede reset dit.
    #[serde(default)]
    pub update_snooze_version: Option<String>,
    #[serde(default)]
    pub update_snooze_remaining: u32,
}

fn default_language() -> String {
    "auto".to_string()
}

/// Instellingen van de ingebouwde DHCP-server (tab "DHCP").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DhcpSettings {
    /// Statisch IP dat de eigen adapter krijgt zolang de server draait.
    #[serde(default = "default_dhcp_server_ip")]
    pub server_ip: String,
    #[serde(default = "default_subnet")]
    pub subnet: String,
    /// Eerste adres van de uitgifte-pool.
    #[serde(default = "default_dhcp_pool_start")]
    pub pool_start: String,
    /// Aantal adressen in de pool (scope).
    #[serde(default = "default_dhcp_pool_size")]
    pub pool_size: u32,
    #[serde(default = "default_dhcp_lease_secs")]
    pub lease_secs: u32,
    /// WiFi-hotspot met de DHCP-server erachter: netwerknaam, WPA2-wachtwoord en de kaart.
    #[serde(default = "default_hotspot_ssid")]
    pub hotspot_ssid: String,
    #[serde(default = "default_hotspot_password")]
    pub hotspot_password: String,
    /// Friendly name van de WiFi-kaart voor de hotspot; `None` laat Windows kiezen.
    #[serde(default)]
    pub hotspot_adapter: Option<String>,
    /// DHCP-server meedraaien op de hotspot. Uit: apparaten gebruiken een vast IP in het
    /// subnet van `server_ip`, dat de hotspot-adapter dan nog steeds krijgt.
    #[serde(default = "default_true")]
    pub hotspot_dhcp: bool,
    /// Internet delen via de hotspot: een WinNAT-regel voor het subnet. Ook live te
    /// wisselen; de DNS-voorkeur van de gebruiker wordt altijd al uitgedeeld.
    #[serde(default)]
    pub hotspot_internet: bool,
}

impl Default for DhcpSettings {
    fn default() -> Self {
        Self {
            server_ip: default_dhcp_server_ip(),
            subnet: default_subnet(),
            pool_start: default_dhcp_pool_start(),
            pool_size: default_dhcp_pool_size(),
            lease_secs: default_dhcp_lease_secs(),
            hotspot_ssid: default_hotspot_ssid(),
            hotspot_password: default_hotspot_password(),
            hotspot_adapter: None,
            hotspot_dhcp: true,
            hotspot_internet: false,
        }
    }
}

fn default_hotspot_ssid() -> String {
    "T8-Lan".to_string()
}
/// Staat in de openbare handleiding; de hotspot start er niet mee.
pub const KNOWN_HOTSPOT_PASSWORD: &str = "T8online";
fn default_hotspot_password() -> String {
    KNOWN_HOTSPOT_PASSWORD.to_string()
}

fn default_dhcp_server_ip() -> String {
    "192.168.8.8".to_string()
}
fn default_dhcp_pool_start() -> String {
    "192.168.8.100".to_string()
}
fn default_dhcp_pool_size() -> u32 {
    50
}
fn default_dhcp_lease_secs() -> u32 {
    3600
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterRef {
    pub friendly_name: String,
    pub luid: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum GatewayMode {
    AutoFirst,
    AutoLast,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DnsSettings {
    pub apply_on_switch: bool,
    pub preset: DnsPreset,
    pub custom_primary: Option<String>,
    pub custom_secondary: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DnsPreset {
    #[default]
    Cloudflare,
    Google,
    Opendns,
    Quad9,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentIp {
    pub ip: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub last_used: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PingSettings {
    #[serde(default = "default_ping_target")]
    pub target: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WindowPos {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SsidRule {
    pub ssid: String,
    pub action: SsidAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "type", content = "value")]
pub enum SsidAction {
    Dhcp,
    StaticIp(String),
}

fn default_subnet() -> String {
    "255.255.255.0".to_string()
}
fn default_gateway_mode() -> GatewayMode {
    GatewayMode::AutoFirst
}
fn default_ping_target() -> String {
    "1.1.1.1".to_string()
}
fn default_true() -> bool {
    true
}
fn default_hotkey_dhcp() -> String {
    "Control+Alt+KeyD".to_string()
}
fn default_hotkey_static() -> String {
    "Control+Alt+KeyS".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            selected_adapter: None,
            subnet: default_subnet(),
            gateway_mode: default_gateway_mode(),
            gateway_manual: None,
            dns: DnsSettings::default(),
            recent_ips_by_adapter: HashMap::new(),
            scan_ranges: Vec::new(),
            ping: PingSettings {
                target: default_ping_target(),
            },
            window: None,
            global_hotkey_enabled: true,
            hotkey_dhcp: default_hotkey_dhcp(),
            hotkey_static: default_hotkey_static(),
            ssid_rules: Vec::new(),
            examples_seeded: false,
            autostart: true,
            dhcp: DhcpSettings::default(),
            language: default_language(),
            update_snooze_version: None,
            update_snooze_remaining: 0,
        }
    }
}

pub fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(crate::text::unexpected)?;
    Ok(dir.join(SETTINGS_FILE))
}

pub fn load(app: &AppHandle) -> Result<Settings, String> {
    let settings = read(app)?;
    crate::text::follow(&settings.language);
    Ok(settings)
}

fn read(app: &AppHandle) -> Result<Settings, String> {
    let path = settings_path(app)?;
    if !path.exists() {
        return Ok(Settings::default());
    }
    let raw = std::fs::read_to_string(&path).map_err(crate::text::unexpected)?;
    serde_json::from_str::<Settings>(&raw)
        .or_else(|e| {
            // Bewaren, niet overschrijven: labels en regels zijn er vaak nog uit te halen.
            eprintln!("settings.json kapot, terug naar de standaard: {e}");
            let _ = std::fs::rename(&path, path.with_extension("kapot.json"));
            Ok(Settings::default())
        })
        .map(migrate)
}

/// Opgeslagen standaardwaarden uit een eerdere versie naar de huidige standaard. Alleen
/// een waarde die precies de oude standaard is, want die was nooit de keuze van de
/// gebruiker; een zelfgekozen waarde blijft staan.
fn migrate(mut s: Settings) -> Settings {
    // 0.4.x leverde "turn8-lan" als hotspot-wachtwoord, 0.5.0 maakte dat "T8online".
    if s.dhcp.hotspot_password == "turn8-lan" {
        s.dhcp.hotspot_password = default_hotspot_password();
    }
    s
}

/// Lezen, wijzigen en schrijven als één stap. Het venster, het systeemvak en een lopende
/// wissel schrijven allemaal; zonder slot overschrijft de een de wijziging van de ander.
pub fn update(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut settings = load(app)?;
    change(&mut settings);
    save(app, &settings)?;
    Ok(settings)
}

/// Alleen de velden die het venster wijzigt. Het venster stuurt nooit zijn hele kopie terug:
/// die kan ouder zijn dan wat een wissel of het systeemvak intussen heeft bewaard.
pub type Changes = serde_json::Map<String, serde_json::Value>;

/// Voer `changes` door in de bewaarde instellingen en geef het geheel terug.
pub fn change(app: &AppHandle, changes: Changes) -> Result<Settings, String> {
    let mut outcome = Ok(());
    let settings = update(app, |s| match merged(s, changes) {
        Ok(new) => *s = new,
        Err(e) => outcome = Err(e),
    })?;
    outcome.map(|()| settings)
}

fn merged(current: &Settings, changes: Changes) -> Result<Settings, String> {
    let mut all = serde_json::to_value(current).map_err(crate::text::unexpected)?;
    for (key, value) in changes {
        // De vensterplek houdt de kern zelf bij.
        match all.get_mut(&key) {
            Some(field) if key != "window" => *field = value,
            _ => return Err(crate::text::unexpected(key)),
        }
    }
    serde_json::from_value(all).map_err(crate::text::unexpected)
}

fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    write_json(&settings_path(app)?, settings)
}

fn not_saved(e: std::io::Error) -> String {
    say!(
        "T8-Lan kan zijn instellingen niet opslaan. Controleer of de schijf niet vol is. ({e})",
        "T8-Lan cannot save its settings. Check that the disk is not full. ({e})"
    )
}

/// Schrijf via een tijdelijk bestand, zodat een onderbreking nooit een half bestand achterlaat.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(not_saved)?;
    }
    let tmp = path.with_extension("json.tmp");
    let raw = serde_json::to_string_pretty(value).map_err(crate::text::unexpected)?;
    std::fs::write(&tmp, raw).map_err(not_saved)?;
    std::fs::rename(&tmp, path).map_err(not_saved)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_default_password_migrates_but_own_choice_stays() {
        let mut s = Settings::default();
        s.dhcp.hotspot_password = "turn8-lan".into();
        assert_eq!(migrate(s).dhcp.hotspot_password, "T8online");

        let mut s = Settings::default();
        s.dhcp.hotspot_password = "eigen-keuze".into();
        assert_eq!(migrate(s).dhcp.hotspot_password, "eigen-keuze");
    }

    fn changes(raw: &str) -> Changes {
        serde_json::from_str(raw).unwrap()
    }

    #[test]
    fn a_change_leaves_every_other_setting_alone() {
        let mut s = Settings::default();
        s.update_snooze_remaining = 7;
        s.subnet = "255.255.0.0".into();
        let new = merged(&s, changes(r#"{"autostart": false}"#)).unwrap();
        assert!(!new.autostart);
        assert_eq!(new.update_snooze_remaining, 7);
        assert_eq!(new.subnet, "255.255.0.0");
    }

    #[test]
    fn unknown_or_wrong_changes_are_refused() {
        let s = Settings::default();
        for raw in [r#"{"bestaat_niet": 1}"#, r#"{"window": null}"#, r#"{"autostart": "ja"}"#] {
            assert!(merged(&s, changes(raw)).is_err(), "{raw}");
        }
    }
}
