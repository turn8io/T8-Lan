//! Het echte Windows achter [`System`].

use super::card::{Card, Config, Fixed, Kind};
use super::hosted::Hosted;
use super::work::{Failed, System};
use super::command;
use crate::network::registry::{addresses, card_key, number, texts};
use crate::network::{adapter, dns, nat, netsh};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use windows::core::GUID;
use windows::Win32::Foundation::NO_ERROR;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfEntry2, GetIfTable2, IpRenewAddress, IP_ADAPTER_INDEX_MAP, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::Win32::System::Registry::{RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ};

const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_WIFI: u32 = 71;
const IF_OPER_STATUS_UP: i32 = 1;
/// Eerste bit van `InterfaceAndOperStatusFlags`: er zit echte hardware achter.
const HARDWARE: u8 = 1;
/// Zonder DHCP-server wacht Windows minuten; een server die er is antwoordt binnen seconden.
const RENEW_TIMEOUT: Duration = Duration::from_secs(12);

const NETWORK: &str = r"SYSTEM\CurrentControlSet\Control\Network\{4D36E972-E325-11CE-BFC1-08002BE10318}";

/// Het beleid "Internetverbinding delen verbieden" en de instelling "WiFi/AllowInternetSharing"
/// van beheer op afstand. Windows koppelt die twee zelf aan elkaar, en 0 is steeds "verboden".
const SHARING_POLICIES: [(&str, &str); 2] = [
    (r"SOFTWARE\Policies\Microsoft\Windows\Network Connections", "NC_ShowSharedAccessUI"),
    (r"SOFTWARE\Microsoft\PolicyManager\current\device\WiFi", "AllowInternetSharing"),
];

#[derive(Default)]
pub struct Windows {
    hotspot: Mutex<Option<Hosted>>,
}

impl System for Windows {
    fn card(&self, luid: u64) -> Option<Card> {
        let mut row = MIB_IF_ROW2 { InterfaceLuid: NET_LUID_LH { Value: luid }, ..Default::default() };
        // SAFETY: `row` is een geldige plek en noemt de kaart waar het om gaat.
        if unsafe { GetIfEntry2(&mut row) } != NO_ERROR {
            return None;
        }
        let hardware = row.InterfaceAndOperStatusFlags._bitfield & HARDWARE != 0;
        let kind = match row.Type {
            IF_TYPE_ETHERNET | IF_TYPE_WIFI if hardware => Kind::Real,
            IF_TYPE_WIFI if is_hotspot_driver(&driver(&row.InterfaceGuid)) => Kind::Hotspot,
            IF_TYPE_ETHERNET | IF_TYPE_WIFI => Kind::Virtual,
            _ => Kind::Other,
        };
        Some(Card {
            luid,
            id: row.InterfaceGuid.to_u128(),
            index: row.InterfaceIndex,
            kind,
            is_up: row.OperStatus.0 == IF_OPER_STATUS_UP,
        })
    }

    fn cards(&self) -> Vec<Card> {
        let known = adapter::list_adapters().unwrap_or_default();
        known.iter().filter_map(|a| self.card(a.luid)).collect()
    }

    /// Uit het register en niet uit de lijst met adressen: zonder kabel staat een vast adres
    /// daar niet in, en die lijst zegt niet of de DNS-servers zelf ingevuld zijn.
    fn config(&self, card: &Card) -> Option<Config> {
        let key = card_key(card.id);
        let dhcp = number(&key, "EnableDHCP")?;
        let all = |value: &str| texts(&key, value, RRF_RT_REG_MULTI_SZ).map(|t| addresses(&t));
        let (ips, masks, gateways) = (all("IPAddress")?, all("SubnetMask")?, all("DefaultGateway")?);
        // Zonder DHCP en zonder adres is een kaart die nog nooit is ingesteld, zoals een nieuwe
        // hotspotkaart. Die gaat terug naar automatisch.
        let first = ips.first().zip(masks.first()).filter(|_| dhcp == 0);
        let fixed = first.map(|(ip, mask)| Fixed {
            ip: *ip,
            mask: *mask,
            gateway: gateways.first().copied(),
            more: ips.len() > 1 || gateways.len() > 1,
        });
        Some(Config { fixed, dns: addresses(&texts(&key, "NameServer", RRF_RT_REG_SZ)?) })
    }

    fn name_clash(&self, card: &Card) -> bool {
        // Windows zoekt een naam ook aan zijn begin ("6" geeft "6to4 Adapter") en geeft er dan een
        // van terug; netsh zoekt precies. Daarom alle kaarten zelf langs.
        all_names().is_none_or(|names| clashes(card, &names)) // niet na te gaan: liever niet aan de kaart komen
    }

    fn apply(&self, card: &Card, config: &Config) -> bool {
        command::for_card(card.index, config, dns::registration(card.luid))
            .iter()
            .all(|words| netsh::run(&words.iter().map(String::as_str).collect::<Vec<_>>()).is_ok())
    }

    fn renew(&self, card: &Card) -> bool {
        // Windows laat zich hier niet afbreken. Loopt de vorige nog, dan geen tweede ernaast.
        static BUSY: AtomicBool = AtomicBool::new(false);
        if BUSY.swap(true, Ordering::SeqCst) {
            return false;
        }
        let mut map = IP_ADAPTER_INDEX_MAP { Index: card.index, ..Default::default() };
        let name = format!(r"\DEVICE\TCPIP_{}", braced(&GUID::from_u128(card.id)));
        for (to, from) in map.Name.iter_mut().zip(name.encode_utf16()) {
            *to = from;
        }
        let (tell, wait) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: `map` is van deze draad en blijft geldig tot de aanroep terug is.
            let code = unsafe { IpRenewAddress(&map) };
            BUSY.store(false, Ordering::SeqCst);
            let _ = tell.send(code == NO_ERROR.0);
        });
        wait.recv_timeout(RENEW_TIMEOUT).unwrap_or(false)
    }

    fn sharing_forbidden(&self) -> bool {
        SHARING_POLICIES.iter().any(|(key, value)| number(key, value) == Some(0))
    }

    fn hotspot_on(&self, ssid: &str, passphrase: &str) -> Result<(), Failed> {
        let mut hotspot = self.hotspot.lock().unwrap_or_else(|e| e.into_inner());
        // Eerst de oude weg: die zet bij het opruimen de hotspot van Windows uit.
        *hotspot = None;
        *hotspot = Some(Hosted::start(ssid, passphrase)?);
        Ok(())
    }

    fn hotspot_off(&self) -> bool {
        *self.hotspot.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Hosted::is_off()
    }

    // Met PowerShell (zie nat.rs), met een vast script en alleen getallen erin.
    fn share_on(&self, server: Ipv4Addr, mask: Ipv4Addr) -> bool {
        nat::enable(server, mask).is_ok()
    }

    fn share_off(&self) -> bool {
        nat::disable();
        nat::is_off()
    }
}

fn braced(guid: &GUID) -> String {
    format!("{{{guid:?}}}")
}

/// Het stuurprogramma waar een kaart van is, zoals `{...}\vwifimp_wfd\9&2a4b...`.
fn driver(card: &GUID) -> String {
    let key = format!(r"{NETWORK}\{}\Connection", braced(card));
    texts(&key, "PnPInstanceId", RRF_RT_REG_SZ).unwrap_or_default().concat()
}

/// De twee stuurprogramma's waarmee Windows zelf een hotspotkaart maakt.
fn is_hotspot_driver(pnp: &str) -> bool {
    let part = pnp.split('\\').nth(1).unwrap_or_default();
    ["vwifimp_wfd", "vwifimp_sap"].iter().any(|own| part.eq_ignore_ascii_case(own))
}

/// LUID en naam van elke kaart die Windows kent, ook verborgen en losgekoppelde.
fn all_names() -> Option<Vec<(u64, String)>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: Windows vult `table` met een eigen blok; dat geven we hieronder met FreeMibTable terug.
    if unsafe { GetIfTable2(&mut table) } != NO_ERROR || table.is_null() {
        return None;
    }
    // SAFETY: het blok bevat `NumEntries` rijen achter elkaar en blijft geldig tot FreeMibTable;
    // `Value` is het hele getal, elke inhoud is geldig.
    let names = unsafe {
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        rows.iter().map(|row| (row.InterfaceLuid.Value, text_of(&row.Alias))).collect()
    };
    // SAFETY: `table` komt van GetIfTable2 en gaat maar een keer terug.
    unsafe { FreeMibTable(table as *const _) };
    Some(names)
}

fn text_of(wide: &[u16]) -> String {
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..len])
}

/// Heet een andere kaart precies zoals het nummer van deze? Hoofdletters tellen niet, net als bij netsh.
fn clashes(card: &Card, names: &[(u64, String)]) -> bool {
    let number = card.index.to_string();
    names.iter().any(|(luid, name)| *luid != card.luid && name.eq_ignore_ascii_case(&number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotspot_cards_are_known_by_their_driver() {
        assert!(is_hotspot_driver(r"{5d624f94-8850-40c3-a3fa-a4fd2080baf3}\vwifimp_wfd\9&2a4bb6a4&0&12"));
        assert!(is_hotspot_driver(r"{5d624f94-8850-40c3-a3fa-a4fd2080baf3}\VWIFIMP_SAP\9&2a4bb6a4&0&11"));
        for other in ["", r"PCI\VEN_17CB&DEV_1107\8&15d32ccc", r"ROOT\VMS_VSMP\0001", r"ROOT\NET\vwifimp_wfd"] {
            assert!(!is_hotspot_driver(other), "{other}");
        }
    }

    /// Alleen een andere kaart die precies zo heet als het nummer, botst; ook als Windows zelf een andere vindt.
    #[test]
    fn only_a_card_with_exactly_that_name_clashes() {
        let card = Card { luid: 1, id: 1, index: 6, kind: Kind::Real, is_up: false };
        let names = |list: &[(u64, &str)]| list.iter().map(|(l, n)| (*l, n.to_string())).collect::<Vec<_>>();
        assert!(!clashes(&card, &names(&[(1, "Wi-Fi 3"), (2, "6to4 Adapter"), (3, "16"), (4, "60")])));
        assert!(!clashes(&card, &names(&[(1, "6")])), "de kaart zelf");
        assert!(clashes(&card, &names(&[(1, "Wi-Fi 3"), (2, "6to4 Adapter"), (5, "6")])), "een echte \"6\" naast de 6to4 Adapter");
    }

    /// Leest alleen: de kaarten van deze pc, en of de stand klopt met wat Windows ervan vindt.
    #[test]
    fn the_cards_of_this_pc_are_readable() {
        let windows = Windows::default();
        for a in adapter::list_adapters().unwrap() {
            let card = windows.card(a.luid).unwrap();
            assert!(!windows.name_clash(&card), "{}", a.description);
            let Some(config) = windows.config(&card) else { continue };
            if a.is_dhcp {
                assert_eq!(config.fixed, None, "{}", a.description);
            } else if let (Some(fixed), true) = (config.fixed, card.is_up) {
                assert_eq!(a.current_ip, Some(fixed.ip.to_string()), "{}", a.description);
            }
        }
        assert_eq!(windows.card(0), None);
    }
}
