//! Opruimen na een harde stop (crash, stroomuitval, of de installer die T8-Lan afsluit).
//!
//! De DHCP-server en de hotspot veranderen Windows zelf: een vast IP op de adapter, een
//! hosted network, een NAT-regel. Bij netjes stoppen zetten ze dat terug, maar na een harde
//! stop bleef het staan. Daarom schrijven we vooraf op wat er terug moet, en kijkt de
//! volgende start of dat nog openstaat.
//!
//! Dat staat in HKLM en niet bij de instellingen: T8-Lan voert het als beheerder uit, dus alleen
//! een beheerder mag het kunnen schrijven. Bij HKLM\SOFTWARE regelt Windows dat zelf. Een map in
//! %ProgramData% kan elke gebruiker vooraf aanmaken, met zijn eigen rechten.

use crate::network::hotspot::{self, HotspotInfo};
use crate::switching::{self, PreviousConfig};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::sync::Mutex;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegFlushKey, RegGetValueW, RegSetKeyValueW, HKEY,
    HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};

/// Waar het staat. In de proeven een andere plek, zodat ze de echte niet raken.
#[derive(Clone, Copy)]
struct Place {
    root: HKEY,
    key: PCWSTR,
}

const PLACE: Place = Place { root: HKEY_LOCAL_MACHINE, key: w!("SOFTWARE\\T8-Lan-Recovery") };
const VALUE: PCWSTR = w!("Leftovers");

/// Lezen, wijzigen en schrijven hoort bij elkaar.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, Serialize, Deserialize)]
struct Leftovers {
    dhcp: Option<DhcpLeftover>,
    hotspot: Option<HotspotInfo>,
}

#[derive(Debug, Serialize, Deserialize)]
struct DhcpLeftover {
    /// Het vaste IP dat de server op de adapter zette.
    server_ip: String,
    /// Wat er daarvoor stond.
    restore: PreviousConfig,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Restore,
    /// Nu niet te zien (kaart los of kabel eruit): bij de volgende start weer kijken.
    Later,
    /// De adapter is intussen anders ingesteld; daar blijven we vanaf.
    Forget,
}

fn action_for(now: Option<&PreviousConfig>, server_ip: &str) -> Action {
    match now {
        Some(c) if c.was_dhcp => Action::Forget,
        Some(PreviousConfig { ip: Some(ip), .. }) if ip == server_ip => Action::Restore,
        Some(PreviousConfig { ip: Some(_), .. }) => Action::Forget,
        _ => Action::Later,
    }
}

pub fn remember_dhcp(server_ip: String, restore: PreviousConfig) {
    update(|l| l.dhcp = Some(DhcpLeftover { server_ip, restore }));
}

pub fn forget_dhcp() {
    update(|l| l.dhcp = None);
}

pub fn remember_hotspot(info: HotspotInfo) {
    update(|l| l.hotspot = Some(info));
}

pub fn forget_hotspot() {
    update(|l| l.hotspot = None);
}

/// Zet terug wat een vorige keer bleef staan. Bij de start, voordat er iets nieuws kan draaien,
/// en bij het verwijderen van T8-Lan (`--restore`), want daarna komt er geen start meer.
pub fn clean_up() {
    let left = read(PLACE).checked();
    if let Some(info) = left.hotspot {
        let now = switching::capture_current(&info.adapter);
        let holds_ip = action_for(now.as_ref(), &info.server_ip) == Action::Restore;
        hotspot::clean_up_leftover(&info, holds_ip);
        forget_hotspot();
    }
    if let Some(d) = left.dhcp {
        let now = switching::capture_current(&d.restore.adapter_name);
        let done = match action_for(now.as_ref(), &d.server_ip) {
            Action::Restore => switching::restore(&d.restore).is_ok(),
            Action::Later => false,
            Action::Forget => true,
        };
        if done {
            forget_dhcp();
        }
    }
}

impl Leftovers {
    /// Alleen wat er als echte netwerkinstelling uitziet; de rest vergeten we.
    fn checked(self) -> Self {
        let is_ip = |s: &str| s.parse::<Ipv4Addr>().is_ok();
        Self {
            dhcp: self.dhcp.filter(|d| is_ip(&d.server_ip)).and_then(|d| {
                Some(DhcpLeftover { restore: checked_config(d.restore)?, ..d })
            }),
            hotspot: self.hotspot.filter(|h| is_ip(&h.server_ip)),
        }
    }
}

fn checked_config(mut cfg: PreviousConfig) -> Option<PreviousConfig> {
    if cfg.was_dhcp {
        return Some(cfg);
    }
    let number = |s: &Option<String>| s.as_ref()?.parse::<Ipv4Addr>().ok().map(u32::from);
    let (ip, mask) = (number(&cfg.ip)?, number(&cfg.subnet)?);
    // Een gateway buiten het eigen net zetten we niet terug; het adres zelf nog wel, anders
    // blijft de kaart op het adres van de DHCP-server staan.
    if !number(&cfg.gateway).is_some_and(|g| g & mask == ip & mask) {
        cfg.gateway = None;
    }
    Some(cfg)
}

/// Niets of iets onleesbaars betekent: niets op te ruimen.
fn read(place: Place) -> Leftovers {
    let mut raw = [0u16; 2048];
    let mut bytes = size_of_val(&raw) as u32;
    let found = unsafe {
        RegGetValueW(place.root, place.key, VALUE, RRF_RT_REG_SZ, None, Some(raw.as_mut_ptr().cast()), Some(&mut bytes))
    };
    if found.is_err() {
        return Leftovers::default();
    }
    let text = String::from_utf16_lossy(&raw[..bytes as usize / 2]);
    serde_json::from_str(text.trim_end_matches('\0')).unwrap_or_default()
}

fn write(place: Place, left: &Leftovers) -> Result<(), String> {
    if left.dhcp.is_none() && left.hotspot.is_none() {
        let gone = unsafe { RegDeleteKeyW(place.root, place.key) };
        return if gone == ERROR_FILE_NOT_FOUND { Ok(()) } else { checked_code(gone) };
    }
    let text = HSTRING::from(serde_json::to_string(left).map_err(|e| e.to_string())?);
    let mut key = HKEY::default();
    unsafe {
        checked_code(RegCreateKeyExW(
            place.root, place.key, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None,
        ))?;
        // Met de afsluitende nul erbij; die staat achter elke HSTRING.
        let size = (text.len() as u32 + 1) * 2;
        let stored = RegSetKeyValueW(key, PCWSTR::null(), VALUE, REG_SZ.0, Some(text.as_ptr().cast()), size);
        // Meteen naar schijf, want dit is er juist voor als de stroom uitvalt.
        let _ = RegFlushKey(key);
        let _ = RegCloseKey(key);
        checked_code(stored)
    }
}

fn checked_code(code: WIN32_ERROR) -> Result<(), String> {
    code.ok().map_err(|e| e.message())
}

/// Mislukt het schrijven, dan gaat de server of hotspot gewoon door; alleen het vangnet ontbreekt.
fn update(change: impl FnOnce(&mut Leftovers)) {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut left = read(PLACE);
    change(&mut left);
    if let Err(e) = write(PLACE, &left) {
        eprintln!("herstelgegevens: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    fn adapter(was_dhcp: bool, ip: Option<&str>) -> PreviousConfig {
        PreviousConfig {
            adapter_name: "Ethernet".into(),
            was_dhcp,
            ip: ip.map(str::to_string),
            subnet: None,
            gateway: None,
        }
    }

    #[test]
    fn restores_only_what_still_has_the_server_ip() {
        let ip = "192.168.8.8";
        assert_eq!(action_for(Some(&adapter(false, Some(ip))), ip), Action::Restore);
        assert_eq!(action_for(Some(&adapter(false, Some("10.0.0.5"))), ip), Action::Forget);
        assert_eq!(action_for(Some(&adapter(true, Some(ip))), ip), Action::Forget);
        assert_eq!(action_for(Some(&adapter(false, None)), ip), Action::Later);
        assert_eq!(action_for(None, ip), Action::Later);
    }

    fn dhcp_leftover(restore: PreviousConfig) -> Leftovers {
        Leftovers { dhcp: Some(DhcpLeftover { server_ip: "192.168.8.8".into(), restore }), hotspot: None }
    }

    #[test]
    fn survives_a_round_trip_and_leaves_nothing_behind() {
        let key = HSTRING::from(format!("Software\\T8-Lan-proef-{}", crate::util::pseudo_uuid()));
        let place = Place { root: HKEY_CURRENT_USER, key: PCWSTR(key.as_ptr()) };
        assert!(read(place).dhcp.is_none());
        write(place, &dhcp_leftover(adapter(false, Some("10.0.0.5")))).unwrap();
        let back = read(place).dhcp.expect("dhcp-deel");
        assert_eq!(back.server_ip, "192.168.8.8");
        assert_eq!(back.restore.ip.as_deref(), Some("10.0.0.5"));
        write(place, &Leftovers::default()).unwrap();
        assert!(read(place).dhcp.is_none());
        write(place, &Leftovers::default()).unwrap();
    }

    /// Een gewoon programma mag hier niets kunnen klaarzetten. Zegt alleen iets zonder
    /// beheerdersrechten; draait de shell als beheerder, start de proef dan via
    /// `runas /trustlevel:0x20000`.
    #[test]
    fn an_ordinary_program_cannot_write_it() {
        if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
            eprintln!("overgeslagen: deze proef draait als beheerder");
            return;
        }
        let refused = write(PLACE, &dhcp_leftover(adapter(true, None))).is_err();
        if !refused {
            let _ = write(PLACE, &Leftovers::default());
        }
        assert!(refused);
    }

    #[test]
    fn restores_only_real_network_settings() {
        let config = |ip: &str, mask: &str, gateway: &str| PreviousConfig {
            subnet: Some(mask.into()),
            gateway: Some(gateway.into()),
            ..adapter(false, Some(ip))
        };
        let restored = |cfg| dhcp_leftover(cfg).checked().dhcp.map(|d| d.restore.gateway);
        let gateway = Some("10.0.0.1".to_string());
        assert_eq!(restored(config("10.0.0.5", "255.255.255.0", "10.0.0.1")), Some(gateway));
        assert_eq!(restored(config("10.0.0.5", "255.255.255.0", "10.6.6.6")), Some(None));
        assert_eq!(restored(config("10.0.0.5", "255.255.255.0", "x")), Some(None));
        assert_eq!(restored(config("10.0.0.5 x=y", "255.255.255.0", "10.0.0.1")), None);
        assert_eq!(restored(config("10.0.0.5", "", "10.0.0.1")), None);
        assert_eq!(restored(adapter(true, None)), Some(None));

        let mut left = dhcp_leftover(adapter(true, None));
        left.dhcp.as_mut().unwrap().server_ip = "niets".into();
        assert!(left.checked().dhcp.is_none());
    }
}
