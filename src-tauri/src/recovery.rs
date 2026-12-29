//! Opruimen na een harde stop (crash, stroomuitval, of de installer die T8-Lan afsluit).
//!
//! De DHCP-server en de hotspot veranderen Windows zelf: een vast IP op de adapter, een
//! hosted network, een NAT-regel. Bij netjes stoppen zetten ze dat terug, maar na een harde
//! stop bleef het staan. Daarom schrijven we vooraf op wat er terug moet, en kijkt de
//! volgende start of dat nog openstaat.
//!
//! Dat staat in HKLM en niet bij de instellingen: T8-Lan voert het als beheerder uit, dus alleen
//! een beheerder mag het kunnen schrijven. We zetten die rechten zelf en kijken ze bij het lezen na
//! ([`rights`]). Een map in %ProgramData% kan elke gebruiker vooraf aanmaken, met zijn eigen rechten.

mod owner;
pub mod rights;
pub mod store;

// De uitgave heeft geen console (`windows_subsystem`), dus een mislukt vangnet gaat naar het logboek. Dat
// lukt ook zonder hulpdienst: Windows toont de tekst dan zonder opmaak.
use crate::helper::eventlog::trouble;
use crate::changes;
use crate::network::hotspot::{self, HotspotInfo};
use crate::network::nat;
use crate::switching::{self, PreviousConfig};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::sync::Mutex;
use store::Place;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const PLACE: Place =
    Place { root: HKEY_LOCAL_MACHINE, key: w!("SOFTWARE\\T8-Lan-Recovery"), rights: rights::ADMINS_ONLY };
const VALUE: PCWSTR = w!("Leftovers");

/// Lezen, wijzigen en schrijven hoort bij elkaar.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, Serialize, Deserialize)]
struct Leftovers {
    dhcp: Option<DhcpLeftover>,
    #[serde(default, deserialize_with = "hotspot_or_nothing")]
    hotspot: Option<HotspotInfo>,
    /// Kaarten van een vorige keer die er toen niet waren. Ze wachten hier, zodat de DHCP-server op
    /// een andere kaart hun gegevens niet overschrijft.
    #[serde(default)]
    waiting: Vec<DhcpLeftover>,
}

/// Een onleesbare hotspot vergeten we; de kaarten ernaast moeten nog wel terug.
fn hotspot_or_nothing<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<HotspotInfo>, D::Error> {
    serde_json::Value::deserialize(from).map(|v| serde_json::from_value(v).ok())
}

/// Meer kaarten dan dit heeft niemand; zo blijft de lijst klein.
const WAITING_MAX: usize = 8;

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

/// `false`: er is geen vangnet. De server mag dan wel draaien, maar de gebruiker moet het weten.
#[must_use]
pub fn remember_dhcp(server_ip: String, restore: PreviousConfig) -> bool {
    update(|l| l.remember(DhcpLeftover { server_ip, restore }))
}

pub fn forget_dhcp() {
    forget(|l| l.dhcp = None);
}

/// `false`: er is geen vangnet, zie [`remember_dhcp`].
#[must_use]
pub fn remember_hotspot(info: HotspotInfo) -> bool {
    update(|l| l.hotspot = Some(info))
}

pub fn forget_hotspot() {
    forget(|l| l.hotspot = None);
}

/// Draait er niets meer, dan mag een ander T8-Lan erbij. Hadden wij geen vangnet, dan zijn de gegevens
/// van een ander en blijven we eraf, ook als die intussen gestopt is.
fn forget(change: impl FnOnce(&mut Leftovers)) {
    if !owner::is_ours() {
        return;
    }
    update(change);
    // Opnieuw lezen onder het slot, en niet in `update`: loslaten mag alleen terwijl niemand schrijft.
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let left = read(PLACE);
    if left.dhcp.is_none() && left.hotspot.is_none() {
        owner::release();
    }
}

pub fn no_safety_net() -> String {
    say!(
        "T8-Lan kon niet opslaan hoe je netwerkkaart stond. Valt de stroom uit terwijl de DHCP-server of hotspot draait, dan moet je de kaart zelf terugzetten.",
        "T8-Lan could not save how your network card was set. If the power fails while the DHCP server or hotspot is running, you have to restore the card yourself."
    )
}

/// Zet terug wat een vorige keer bleef staan. Bij de start, voordat er iets nieuws kan draaien,
/// en bij het verwijderen van T8-Lan (`--restore`), want daarna komt er geen start meer.
///
/// Gebruikt het T8-Lan van een andere gebruiker de gegevens nu, dan blijven we eraf: dat is dan geen
/// overblijfsel, en hij ruimt het zelf op.
///
/// `false`: internet delen van een vorige keer ging niet uit ([`crate::network::nat::left_on`]). De
/// volgende start probeert het weer.
pub fn clean_up() -> bool {
    match owner::claim() {
        Ok(()) => (),
        Err(owner::Refused::InUse) => return true,
        // Zonder slot kan er ook niets nieuws bij komen. Terugzetten is dan beter dan niets doen.
        Err(owner::Refused::Failed(e)) => trouble(&format!("herstelgegevens: {e}")),
    }
    let left = trusted(PLACE).checked();
    let mut sharing_off = true;
    if let Some(info) = left.hotspot {
        let now = switching::capture_current(&info.adapter);
        let holds_ip = action_for(now.as_ref(), &info.server_ip.to_string()) == Action::Restore;
        sharing_off = hotspot::clean_up_leftover(&info, holds_ip);
        if sharing_off {
            update(|l| l.hotspot = None);
        } else {
            trouble(&nat::left_on());
        }
    }
    let cards: Vec<_> = left.dhcp.into_iter().chain(left.waiting).collect();
    if !cards.is_empty() {
        let keep = cards.into_iter().filter(|d| !is_done(d)).collect();
        update(|l| (l.dhcp, l.waiting) = (None, keep));
    }
    // Pas nu: tot hier zetten we nog kaarten terug.
    owner::release();
    sharing_off
}

/// Staat er na [`clean_up`] nog iets, bijvoorbeeld van een kaart die nu los is?
pub fn anything_open() -> bool {
    !trusted(PLACE).is_empty()
}

/// Zet een kaart terug als dat nu kan. `false`: de volgende start weer kijken.
fn is_done(d: &DhcpLeftover) -> bool {
    let now = switching::capture_current(&d.restore.adapter_name);
    match action_for(now.as_ref(), &d.server_ip) {
        Action::Restore => switching::restore(&d.restore).is_ok(),
        Action::Later => false,
        Action::Forget => true,
    }
}

/// Wat er openstaat en nu terug kan, in een paar woorden; `None` als er niets is. Zo'n rest komt van
/// een T8-Lan dat als beheerder draaide, dus alleen een beheerder kan hem opruimen ([`clean_up`]).
/// Een kaart die er nu niet is telt niet mee: anders stelt Windows die vraag bij elke start. Draait
/// dat andere T8-Lan nog, dan is het geen rest.
pub fn waiting() -> Option<String> {
    if owner::in_use() {
        return None;
    }
    trusted(PLACE).checked().ready(switching::capture_current)
}

impl Leftovers {
    /// Een andere kaart gaat op de wachtlijst. Stond deze kaart er zelf nog, dan houden we de oudste
    /// instelling: wat er nu op staat is dan nog het adres van de vorige DHCP-server.
    fn remember(&mut self, mut new: DhcpLeftover) {
        self.waiting.extend(self.dhcp.take());
        let same = |d: &DhcpLeftover| d.restore.adapter_name == new.restore.adapter_name;
        if let Some(at) = self.waiting.iter().position(same) {
            new.restore = self.waiting.remove(at).restore;
        }
        let too_many = self.waiting.len().saturating_sub(WAITING_MAX);
        self.waiting.drain(..too_many);
        self.dhcp = Some(new);
    }

    fn is_empty(&self) -> bool {
        self.dhcp.is_none() && self.hotspot.is_none() && self.waiting.is_empty()
    }

    /// Alles wat nu terug kan, ook van de wachtlijst. `now` zegt hoe een kaart er nu bij staat.
    fn ready(&self, now: impl Fn(&str) -> Option<PreviousConfig>) -> Option<String> {
        let cards = self.dhcp.iter().chain(&self.waiting);
        let cards = cards.filter(|d| action_for(now(&d.restore.adapter_name).as_ref(), &d.server_ip) == Action::Restore);
        let cards = cards.map(|d| format!("{} {}", d.restore.adapter_name, d.server_ip));
        let hotspot = self.hotspot.iter().map(|h| format!("{} {}", h.adapter, h.server_ip));
        let all: Vec<_> = cards.chain(hotspot).collect();
        (!all.is_empty()).then(|| all.join(", "))
    }

    /// Alleen wat er als echte netwerkinstelling uitziet; de rest vergeten we.
    fn checked(self) -> Self {
        let is_ip = |s: &str| s.parse::<Ipv4Addr>().is_ok();
        let card = |d: DhcpLeftover| {
            let restore = checked_config(d.restore)?;
            Some(DhcpLeftover { restore, ..d }).filter(|d| is_ip(&d.server_ip))
        };
        Self {
            dhcp: self.dhcp.and_then(card),
            waiting: self.waiting.into_iter().filter_map(card).collect(),
            hotspot: self.hotspot,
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

/// Wat er staat, maar alleen als een gewoon programma het niet kon schrijven. Anders gooien we het
/// weg; de volgende keer ontstaat de sleutel met de goede rechten.
fn trusted(place: Place) -> Leftovers {
    if rights::admins_only(place.root, place.key) {
        return read(place);
    }
    let _ = write(place, &Leftovers::default());
    Leftovers::default()
}

/// Niets of iets onleesbaars betekent: niets op te ruimen.
fn read(place: Place) -> Leftovers {
    place.read(VALUE).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn write(place: Place, left: &Leftovers) -> Result<(), String> {
    if left.is_empty() {
        return place.remove();
    }
    place.write(VALUE, &serde_json::to_string(left).map_err(|e| e.to_string())?)
}

/// `false` als het niet opgeslagen is. Doet het hulpdeel het werk, dan houdt dat zelf bij wat er
/// terug moet; dat is dan het vangnet.
fn update(change: impl FnOnce(&mut Leftovers)) -> bool {
    if changes::helper().is_some() {
        return true;
    }
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = owner::claim() {
        // De gegevens van een ander overschrijven is erger dan zelf zonder vangnet werken.
        trouble(&format!("herstelgegevens: {e:?}"));
        return false;
    }
    let mut left = read(PLACE);
    change(&mut left);
    write(PLACE, &left).inspect_err(|e| trouble(&format!("herstelgegevens: {e}"))).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    fn adapter(was_dhcp: bool, ip: Option<&str>) -> PreviousConfig {
        PreviousConfig {
            adapter_name: "Ethernet".into(),
            was_dhcp,
            ip: ip.map(str::to_string),
            subnet: None,
            gateway: None,
            dns: Some(vec![Ipv4Addr::new(9, 9, 9, 9), Ipv4Addr::new(1, 1, 1, 1)]),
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
        Leftovers { dhcp: Some(DhcpLeftover { server_ip: "192.168.8.8".into(), restore }), ..Default::default() }
    }

    fn test_key() -> HSTRING {
        HSTRING::from(format!("Software\\T8-Lan-proef-{}", crate::util::pseudo_uuid()))
    }

    /// Een plek van de gebruiker zelf, waar gewone programma's (BU) dus bij mogen.
    fn test_place(key: &HSTRING) -> Place {
        let rights = w!("D:P(A;;KA;;;SY)(A;;KA;;;BA)(A;;KA;;;BU)");
        Place { root: HKEY_CURRENT_USER, key: PCWSTR(key.as_ptr()), rights }
    }

    #[test]
    fn what_an_ordinary_program_can_write_is_thrown_away() {
        let key = test_key();
        let place = test_place(&key);
        write(place, &dhcp_leftover(adapter(true, None))).unwrap();
        let given = rights::text(place.root, place.key).unwrap();
        let found = trusted(place).dhcp;
        let left = read(place).dhcp;
        // Eerst opruimen, dan pas oordelen: een gezakte proef laat niets achter.
        let _ = write(place, &Leftovers::default());
        assert!(given.contains("(A;;KA;;;SY)(A;;KA;;;BA)(A;;KA;;;BU)"), "{given}");
        assert!(found.is_none() && left.is_none());
    }

    #[test]
    fn survives_a_round_trip_and_leaves_nothing_behind() {
        let key = test_key();
        let place = test_place(&key);
        assert!(read(place).dhcp.is_none());
        write(place, &dhcp_leftover(adapter(false, Some("10.0.0.5")))).unwrap();
        let back = read(place).dhcp.expect("dhcp-deel");
        assert_eq!(back.server_ip, "192.168.8.8");
        assert_eq!(back.restore.ip.as_deref(), Some("10.0.0.5"));
        assert_eq!(back.restore.dns, adapter(false, None).dns);
        write(place, &Leftovers::default()).unwrap();
        assert!(read(place).dhcp.is_none());
        write(place, &Leftovers::default()).unwrap();
    }

    /// Harde stop, usb-kaart eruit, en dan de DHCP-server op een andere kaart.
    #[test]
    fn a_card_that_is_away_keeps_its_old_setting() {
        let card = |name: &str, ip: &str| DhcpLeftover {
            server_ip: "192.168.8.8".into(),
            restore: PreviousConfig {
                adapter_name: name.into(),
                subnet: Some("255.255.255.0".into()),
                ..adapter(false, Some(ip))
            },
        };
        let mut left = Leftovers::default();
        left.remember(card("usb", "10.0.0.5"));
        left.remember(card("vast", "10.0.0.6"));
        left.dhcp = None; // De server op de vaste kaart stopte netjes.
        assert!(!left.is_empty());

        let (key, text) = (test_key(), serde_json::to_string(&left).unwrap());
        let place = test_place(&key);
        write(place, &left).unwrap();
        let back = read(place).checked();
        let _ = write(place, &Leftovers::default());
        assert_eq!(serde_json::to_string(&back).unwrap(), text);

        // Terug, en meteen weer gebruikt: de kaart staat nog op het adres van de vorige keer.
        left.remember(card("usb", "192.168.8.8"));
        assert!(left.waiting.is_empty());
        assert_eq!(left.dhcp.unwrap().restore.ip.as_deref(), Some("10.0.0.5"));
        let mut left = Leftovers::default();
        (0..20).for_each(|i| left.remember(card(&format!("kaart {i}"), "10.0.0.5")));
        assert_eq!(left.waiting.len(), WAITING_MAX);
    }

    /// Een kaart op de wachtlijst die weer terug is, telt net zo goed mee als de laatste.
    #[test]
    fn a_waiting_card_that_is_back_is_reported() {
        let card = |name: &str| DhcpLeftover {
            server_ip: "192.168.8.8".into(),
            restore: PreviousConfig { adapter_name: name.into(), ..adapter(true, None) },
        };
        let mut left = Leftovers::default();
        assert_eq!(left.ready(|_| None), None);
        left.remember(card("usb"));
        left.remember(card("vast"));
        let on_server = || Some(adapter(false, Some("192.168.8.8")));
        assert_eq!(left.ready(|_| None), None, "een kaart die er niet is");
        assert_eq!(left.ready(|name| on_server().filter(|_| name == "usb")).as_deref(), Some("usb 192.168.8.8"));
        assert_eq!(left.ready(|_| on_server()).as_deref(), Some("vast 192.168.8.8, usb 192.168.8.8"));
    }

    /// Bijwerken na een harde stop: de vorige versie schreef de DNS-servers er nog niet bij.
    #[test]
    fn reads_what_an_older_version_left() {
        let text = r#"{"dhcp":{"server_ip":"192.168.8.8","restore":{"adapter_name":"Ethernet","was_dhcp":true,"ip":null,"subnet":null,"gateway":null}},"hotspot":null}"#;
        let left: Leftovers = serde_json::from_str(text).unwrap();
        let restore = left.checked().dhcp.expect("dhcp-deel").restore;
        assert!(restore.was_dhcp && restore.dns.is_none());
    }

    #[test]
    fn an_unreadable_hotspot_does_not_cost_the_card() {
        let text = r#"{"dhcp":{"server_ip":"192.168.8.8","restore":{"adapter_name":"Ethernet","was_dhcp":true,"ip":null,"subnet":null,"gateway":null}},
            "hotspot":{"ssid":"T8","adapter":"Wi-Fi 2","method":"wifi-direct","server_ip":"niets","subnet":"255.255.255.0","internet":true}}"#;
        let left = serde_json::from_str::<Leftovers>(text).unwrap().checked();
        assert!(left.dhcp.is_some() && left.hotspot.is_none());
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
