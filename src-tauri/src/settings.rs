mod file;
mod folder;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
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
    /// Voor welke rest van een vorige keer we al om een beheerder vroegen; dat doen we een keer.
    #[serde(default)]
    pub restore_asked: Option<String>,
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
    /// Een assistent mag T8-Lan bedienen (MCP). Alleen in het venster aan of uit te zetten.
    #[serde(default)]
    pub mcp_enabled: bool,
    /// Bij elke ingrijpende stap van een assistent eerst vragen in het venster. Alleen in het venster.
    #[serde(default = "default_true")]
    pub mcp_ask: bool,
}

fn default_language() -> String {
    "auto".to_string()
}

/// Instellingen van de ingebouwde DHCP-server (tab "DHCP"). Een ontbrekend veld krijgt de waarde
/// uit `Default`; dat is de enige plek waar de standaarden staan.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DhcpSettings {
    /// Statisch IP dat de eigen adapter krijgt zolang de server draait.
    pub server_ip: String,
    pub subnet: String,
    /// Eerste adres van de uitgifte-pool.
    pub pool_start: String,
    /// Aantal adressen in de pool (scope).
    pub pool_size: u32,
    pub lease_secs: u32,
    /// WiFi-hotspot met de DHCP-server erachter: netwerknaam, WPA2-wachtwoord en de kaart.
    pub hotspot_ssid: String,
    pub hotspot_password: String,
    /// Friendly name van de WiFi-kaart voor de hotspot; `None` laat Windows kiezen.
    pub hotspot_adapter: Option<String>,
    /// DHCP-server meedraaien op de hotspot. Uit: apparaten gebruiken een vast IP in het
    /// subnet van `server_ip`, dat de hotspot-adapter dan nog steeds krijgt.
    pub hotspot_dhcp: bool,
    /// Internet delen via de hotspot: een WinNAT-regel voor het subnet. Ook live te
    /// wisselen; de DNS-voorkeur van de gebruiker wordt altijd al uitgedeeld.
    pub hotspot_internet: bool,
}

impl Default for DhcpSettings {
    fn default() -> Self {
        Self {
            server_ip: "192.168.8.8".to_string(),
            subnet: default_subnet(),
            pool_start: "192.168.8.100".to_string(),
            pool_size: 50,
            lease_secs: 3600,
            hotspot_ssid: "T8-Lan".to_string(),
            hotspot_password: KNOWN_HOTSPOT_PASSWORD.to_string(),
            hotspot_adapter: None,
            hotspot_dhcp: true,
            hotspot_internet: false,
        }
    }
}

/// Staat in de openbare handleiding; de hotspot start er niet mee.
pub const KNOWN_HOTSPOT_PASSWORD: &str = "T8online";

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
            window: None,
            global_hotkey_enabled: true,
            hotkey_dhcp: default_hotkey_dhcp(),
            hotkey_static: default_hotkey_static(),
            ssid_rules: Vec::new(),
            examples_seeded: false,
            autostart: true,
            restore_asked: None,
            dhcp: DhcpSettings::default(),
            language: default_language(),
            update_snooze_version: None,
            update_snooze_remaining: 0,
            mcp_enabled: false,
            mcp_ask: true,
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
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
    file::read(&settings_path(app)?).map(|(settings, _)| migrate(settings))
}

/// Bij de start: was het bestand kapot, zet dan meteen iets goeds terug. `true` als dat zo was; de
/// gebruiker hoort dat te weten.
pub fn mend(app: &AppHandle) -> Result<bool, String> {
    let (stored, state) = file::read(&settings_path(app)?)?;
    let damaged = state.is_damaged();
    if damaged || migrate(stored).dhcp.hotspot_password == KNOWN_HOTSPOT_PASSWORD {
        let written = update(app, own_hotspot_password);
        // Lukt alleen het eigen wachtwoord niet, dan geen melding over een kapot bestand: de
        // hotspot vraagt dan zelf om een eigen wachtwoord.
        if damaged {
            written?;
        }
    }
    file::tidy(&settings_path(app)?);
    Ok(damaged)
}

/// Staat er het wachtwoord uit de handleiding, dan krijgt deze pc er een eigen. Gebeurt bij de
/// start, dus ook een nieuwe installatie kan de hotspot meteen aanzetten; het venster toont het.
/// Een zelfgekozen wachtwoord blijft staan.
fn own_hotspot_password(s: &mut Settings) {
    if s.dhcp.hotspot_password == KNOWN_HOTSPOT_PASSWORD {
        if let Some(password) = random_hotspot_password() {
            s.dhcp.hotspot_password = password;
        }
    }
}

/// 60 bits uit de toevalsbron van Windows, als drie groepjes van vier, bijvoorbeeld
/// `k7mp-2wqa-x9fd`. Zonder tekens die op elkaar lijken (geen l, o, 0 en 1), want het wordt
/// overgetypt op een telefoon. `None` als Windows geen toeval geeft.
fn random_hotspot_password() -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    // Precies 32 tekens, dus elke byte modulo 32 geeft elk teken even vaak.
    const SIGNS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0u8; 12];
    // SAFETY: de buffer is van ons en leeft tot na de aanroep; geen algoritme-handle nodig.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().ok()?;
    let signs: Vec<char> = bytes.iter().map(|b| char::from(SIGNS[usize::from(b % 32)])).collect();
    Some(signs.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join("-"))
}

/// Opgeslagen standaardwaarden uit een eerdere versie naar de huidige standaard. Alleen
/// een waarde die precies de oude standaard is, want die was nooit de keuze van de
/// gebruiker; een zelfgekozen waarde blijft staan.
fn migrate(mut s: Settings) -> Settings {
    // 0.4.x leverde "turn8-lan" als hotspot-wachtwoord, 0.5.0 maakte dat "T8online".
    if s.dhcp.hotspot_password == "turn8-lan" {
        s.dhcp.hotspot_password = KNOWN_HOTSPOT_PASSWORD.to_string();
    }
    s
}

/// Lezen, wijzigen en schrijven als één stap. Het venster, het systeemvak en een lopende
/// wissel schrijven allemaal; zonder slot overschrijft de een de wijziging van de ander.
pub fn update(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    let settings = file::update(&settings_path(app)?, |s| {
        *s = migrate(s.clone());
        change(s);
    })?;
    crate::text::follow(&settings.language);
    Ok(settings)
}

/// Alleen de velden die het venster wijzigt. Het venster stuurt nooit zijn hele kopie terug:
/// die kan ouder zijn dan wat een wissel of het systeemvak intussen heeft bewaard.
pub type Changes = serde_json::Map<String, serde_json::Value>;

/// Voer `changes` door in de bewaarde instellingen en geef het geheel terug. `None` als een van die
/// velden niet meer is zoals in `was`: dan bewaarde een wissel er intussen iets in, en moet het
/// venster zijn wijziging opnieuw maken.
pub fn change(app: &AppHandle, changes: Changes, was: &Changes) -> Result<Option<Settings>, String> {
    let mut outcome = Ok(true);
    let settings = update(app, |s| {
        outcome = still(s, was);
        if outcome == Ok(true) {
            match merged(s, changes) {
                Ok(new) => *s = new,
                Err(e) => outcome = Err(e),
            }
        }
    })?;
    outcome.map(|done| done.then_some(settings))
}

/// Staat elk veld uit `was` nog zo in `current`? Vergelijkt als JSON, zoals het venster ze stuurt.
pub(crate) fn still(current: &Settings, was: &Changes) -> Result<bool, String> {
    let all = serde_json::to_value(current).map_err(crate::text::unexpected)?;
    Ok(was.iter().all(|(key, value)| all.get(key) == Some(value)))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Een half DHCP-blok krijgt voor de rest dezelfde standaarden als een nieuw bestand.
    #[test]
    fn missing_dhcp_fields_get_the_defaults() {
        let dhcp: DhcpSettings = serde_json::from_str(r#"{"pool_size": 20}"#).unwrap();
        let mut want = serde_json::to_value(DhcpSettings::default()).unwrap();
        want["pool_size"] = 20.into();
        assert_eq!(serde_json::to_value(dhcp).unwrap(), want);
        let none: Settings = serde_json::from_str(r#"{"version": 1}"#).unwrap();
        assert_eq!(serde_json::to_value(none.dhcp).unwrap(), serde_json::to_value(DhcpSettings::default()).unwrap());
    }

    /// Tot 0.6.3 stond er een pingdoel in dat niemand las; een bestand van toen leest nog gewoon.
    #[test]
    fn a_file_with_the_old_ping_target_still_loads() {
        let old: Settings = serde_json::from_str(r#"{"version": 1, "ping": {"target": "1.1.1.1"}}"#).unwrap();
        assert!(!serde_json::to_value(old).unwrap().as_object().unwrap().contains_key("ping"));
    }

    #[test]
    fn old_default_password_migrates_but_own_choice_stays() {
        let mut s = Settings::default();
        s.dhcp.hotspot_password = "turn8-lan".into();
        assert_eq!(migrate(s).dhcp.hotspot_password, "T8online");

        let mut s = Settings::default();
        s.dhcp.hotspot_password = "eigen-keuze".into();
        assert_eq!(migrate(s).dhcp.hotspot_password, "eigen-keuze");
    }

    #[test]
    fn the_password_from_the_manual_becomes_one_of_this_pc() {
        let mut s = Settings::default();
        own_hotspot_password(&mut s);
        let own = s.dhcp.hotspot_password.clone();
        assert_ne!(own, KNOWN_HOTSPOT_PASSWORD);
        assert!(crate::network::hotspot::check("T8-Lan", &own).is_ok(), "{own}");
        // Een tweede keer verandert niets meer, en een eigen keuze blijft staan.
        own_hotspot_password(&mut s);
        assert_eq!(s.dhcp.hotspot_password, own);
    }

    #[test]
    fn a_new_password_is_random_and_easy_to_type() {
        let a = random_hotspot_password().unwrap();
        let b = random_hotspot_password().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 14);
        let groups: Vec<&str> = a.split('-').collect();
        assert_eq!(groups.len(), 3, "{a}");
        assert!(groups.iter().all(|g| g.len() == 4 && g.chars().all(|c| c.is_ascii_alphanumeric() && !"lo01".contains(c))), "{a}");
    }

    fn changes(raw: &str) -> Changes {
        serde_json::from_str(raw).unwrap()
    }

    #[test]
    fn a_change_leaves_every_other_setting_alone() {
        let s = Settings { update_snooze_remaining: 7, subnet: "255.255.0.0".into(), ..Default::default() };
        let new = merged(&s, changes(r#"{"autostart": false}"#)).unwrap();
        assert!(!new.autostart);
        assert_eq!(new.update_snooze_remaining, 7);
        assert_eq!(new.subnet, "255.255.0.0");
    }

    /// Het venster las, een wissel zette er een adres bij, en dan pas bewaart het venster.
    #[test]
    fn a_change_based_on_something_old_is_noticed() {
        let seen = Settings::default();
        let field = |s: &Settings| {
            let all = serde_json::to_value(s).unwrap();
            Changes::from_iter([("recent_ips_by_adapter".to_string(), all["recent_ips_by_adapter"].clone())])
        };
        let mut now = seen.clone();
        assert_eq!(still(&now, &field(&seen)), Ok(true));
        now.autostart = false;
        assert_eq!(still(&now, &field(&seen)), Ok(true), "een ander veld telt niet");
        let recent = RecentIp { ip: "10.0.0.5".into(), label: None, last_used: Some(1) };
        now.recent_ips_by_adapter.insert("Ethernet".into(), vec![recent]);
        assert_eq!(still(&now, &field(&seen)), Ok(false));
        assert_eq!(still(&now, &field(&now)), Ok(true));
    }

    #[test]
    fn unknown_or_wrong_changes_are_refused() {
        let s = Settings::default();
        for raw in [r#"{"bestaat_niet": 1}"#, r#"{"window": null}"#, r#"{"autostart": "ja"}"#] {
            assert!(merged(&s, changes(raw)).is_err(), "{raw}");
        }
    }
}
