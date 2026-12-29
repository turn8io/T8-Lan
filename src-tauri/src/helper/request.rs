//! Een vraag van het venster aan het hulpdeel: een blok van vaste lengte met vaste plekken.
//!
//! Geen JSON en geen vrije tekst: elk programma van de gebruiker kan hier iets naartoe sturen, en
//! het hulpdeel draait als beheerder. Er valt dus niets te ontleden, een vraag kan nooit een
//! programma, bestand of opdrachtregel noemen, en een kaart is een nummer (LUID), geen naam.

use super::work::Action;
use crate::network::address;
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

/// Venster en hulpdeel worden samen bijgewerkt; een ander nummer hoort niet bij elkaar.
pub const VERSION: u8 = 1;
/// Lengte van elke vraag, ook als de opdracht minder nodig heeft.
pub const LEN: usize = 128;

const SSID_MAX: usize = 32;
const PASSPHRASE_MAX: usize = 63;

/// De DNS-servers die op de kaart horen; allebei leeg is: van de DHCP-server.
pub type Servers = [Option<Ipv4Addr>; 2];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Adres van de DHCP-server op het netwerk. `dns`: `None` laat de servers zoals ze zijn.
    CardDhcp { luid: u64, dns: Option<Servers> },
    CardStatic(CardStatic),
    /// Terug naar hoe het hulpdeel de kaart zelf vond; het venster stuurt geen oude stand mee.
    CardRestore { luid: u64 },
    RenewAddress { luid: u64 },
    HotspotOn { ssid: String, passphrase: String },
    HotspotOff,
    /// Internet delen met het netwerk van dit adres.
    ShareOn { server: Ipv4Addr, mask: Ipv4Addr },
    ShareOff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardStatic {
    pub luid: u64,
    pub ip: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub gateway: Option<Ipv4Addr>,
    /// `None`: laten zoals ze zijn.
    pub dns: Option<Servers>,
    /// Voor de DHCP-server en de hotspot: terug zodra het venster weg is. Een adres dat de
    /// gebruiker zelf koos blijft staan.
    pub until_window_closes: bool,
}

/// Waarom het hulpdeel een vraag weigert. Alleen een reden, geen tekst: het venster vertaalt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refused {
    /// Verkeerde lengte, onbekende opdracht, of iets ingevuld op een plek die niet meedoet.
    Malformed,
    OtherVersion,
    Card,
    Address(address::Fault),
    Gateway,
    Dns,
    Hotspot,
}

/// De twee vinkjes in het blok.
const UNTIL_WINDOW_CLOSES: u8 = 1;
const DNS_GIVEN: u8 = 2;

impl Request {
    /// Wat voor vraag dit is, en welke kaart hij raakt; zo komt hij in de lijst.
    pub fn action(&self) -> (Action, Option<u64>) {
        match self {
            Self::CardDhcp { luid, .. } => (Action::CardDhcp, Some(*luid)),
            Self::CardStatic(c) => (Action::CardStatic, Some(c.luid)),
            Self::CardRestore { luid } => (Action::CardRestore, Some(*luid)),
            Self::RenewAddress { luid } => (Action::RenewAddress, Some(*luid)),
            Self::HotspotOn { .. } => (Action::HotspotOn, None),
            Self::HotspotOff => (Action::HotspotOff, None),
            Self::ShareOn { .. } => (Action::ShareOn, None),
            Self::ShareOff => (Action::ShareOff, None),
        }
    }

    pub fn encode(&self) -> [u8; LEN] {
        let mut m = Slots { version: VERSION, ..Slots::default() };
        match self {
            Self::CardDhcp { luid, dns } => {
                (m.command, m.luid) = (1, *luid);
                m.put_dns(*dns);
            }
            Self::CardStatic(c) => {
                (m.command, m.luid, m.ip, m.mask) = (2, c.luid, c.ip, c.mask);
                m.gateway = or_zero(c.gateway);
                m.flags = if c.until_window_closes { UNTIL_WINDOW_CLOSES } else { 0 };
                m.put_dns(c.dns);
            }
            Self::CardRestore { luid } => (m.command, m.luid) = (3, *luid),
            Self::RenewAddress { luid } => (m.command, m.luid) = (4, *luid),
            Self::HotspotOn { ssid, passphrase } => {
                (m.command, m.ssid, m.passphrase) = (5, ssid.as_bytes(), passphrase.as_bytes());
            }
            Self::HotspotOff => m.command = 6,
            Self::ShareOn { server, mask } => (m.command, m.ip, m.mask) = (7, *server, *mask),
            Self::ShareOff => m.command = 8,
        }
        m.write()
    }

    /// Lees en controleer een vraag. Alles wat hier doorheen komt mag het hulpdeel uitvoeren,
    /// op een kaart na die het zelf nog moet opzoeken en goedkeuren.
    pub fn decode(raw: &[u8]) -> Result<Self, Refused> {
        let raw: &[u8; LEN] = raw.try_into().map_err(|_| Refused::Malformed)?;
        let m = Slots::read(raw)?;
        if m.version != VERSION {
            return Err(Refused::OtherVersion);
        }
        let request = match m.command {
            1 => Self::CardDhcp { luid: card(m.luid)?, dns: m.take_dns()? },
            2 => Self::CardStatic(CardStatic {
                luid: card(m.luid)?,
                ip: checked(m.ip, m.mask)?,
                mask: m.mask,
                gateway: device(m.gateway, Refused::Gateway)?,
                dns: m.take_dns()?,
                until_window_closes: m.flags & UNTIL_WINDOW_CLOSES != 0,
            }),
            3 => Self::CardRestore { luid: card(m.luid)? },
            4 => Self::RenewAddress { luid: card(m.luid)? },
            5 => hotspot(m.ssid, m.passphrase)?,
            6 => Self::HotspotOff,
            7 => Self::ShareOn { server: checked(m.ip, m.mask)?, mask: m.mask },
            8 => Self::ShareOff,
            _ => return Err(Refused::Malformed),
        };
        // Een plek die bij deze opdracht niet meedoet hoort leeg te zijn. Zo is er per vraag maar
        // een geldig blok, en kan er niets meeliften dat niemand bekijkt.
        if request.encode() == *raw { Ok(request) } else { Err(Refused::Malformed) }
    }
}

fn card(luid: u64) -> Result<u64, Refused> {
    if luid == 0 { Err(Refused::Card) } else { Ok(luid) }
}

fn checked(ip: Ipv4Addr, mask: Ipv4Addr) -> Result<Ipv4Addr, Refused> {
    address::check_static(ip, mask).map(|()| ip).map_err(Refused::Address)
}

/// 0.0.0.0 is "niet ingevuld".
fn device(addr: Ipv4Addr, reason: Refused) -> Result<Option<Ipv4Addr>, Refused> {
    match addr {
        Ipv4Addr::UNSPECIFIED => Ok(None),
        a if address::is_device(a) => Ok(Some(a)),
        _ => Err(reason),
    }
}

fn or_zero(addr: Option<Ipv4Addr>) -> Ipv4Addr {
    addr.unwrap_or(Ipv4Addr::UNSPECIFIED)
}

/// Dezelfde grenzen als het venster. Stuurtekens horen in geen van beide thuis, en het wachtwoord
/// uit de openbare handleiding ook niet: dat kent iedereen.
fn hotspot(ssid: &[u8], passphrase: &[u8]) -> Result<Request, Refused> {
    let text = |bytes: &[u8]| {
        let text = std::str::from_utf8(bytes).ok().filter(|t| !t.chars().any(char::is_control));
        text.map(str::to_string).ok_or(Refused::Hotspot)
    };
    if ssid.is_empty() || passphrase.len() < 8 || !passphrase.is_ascii() || passphrase == crate::settings::KNOWN_HOTSPOT_PASSWORD.as_bytes() {
        return Err(Refused::Hotspot);
    }
    Ok(Request::HotspotOn { ssid: text(ssid)?, passphrase: text(passphrase)? })
}

/// De plekken in het blok, nog zonder betekenis.
struct Slots<'a> {
    version: u8,
    command: u8,
    flags: u8,
    luid: u64,
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Ipv4Addr,
    dns: [Ipv4Addr; 2],
    ssid: &'a [u8],
    passphrase: &'a [u8],
}

// Waar elk veld in het blok begint: drie bytes kop, de luid (8), vijf adressen (4 elk), dan de teksten.
const LUID_AT: usize = 3;
const IP_AT: usize = LUID_AT + 8;
const MASK_AT: usize = IP_AT + 4;
const GATEWAY_AT: usize = MASK_AT + 4;
const DNS_AT: [usize; 2] = [GATEWAY_AT + 4, GATEWAY_AT + 8];
const SSID_AT: usize = DNS_AT[1] + 4;
const _: () = assert!(SSID_AT == 31, "de indeling van het blok mag niet verschuiven");
const PASSPHRASE_AT: usize = SSID_AT + 1 + SSID_MAX;
const _: () = assert!(PASSPHRASE_AT + 1 + PASSPHRASE_MAX == LEN);

impl Default for Slots<'_> {
    fn default() -> Self {
        let none = Ipv4Addr::UNSPECIFIED;
        Self {
            version: 0, command: 0, flags: 0, luid: 0,
            ip: none, mask: none, gateway: none, dns: [none; 2], ssid: &[], passphrase: &[],
        }
    }
}

impl<'a> Slots<'a> {
    fn put_dns(&mut self, dns: Option<Servers>) {
        if let Some(servers) = dns {
            self.flags |= DNS_GIVEN;
            self.dns = servers.map(or_zero);
        }
    }

    fn take_dns(&self) -> Result<Option<Servers>, Refused> {
        if self.flags & DNS_GIVEN == 0 {
            return Ok(None);
        }
        Ok(Some([device(self.dns[0], Refused::Dns)?, device(self.dns[1], Refused::Dns)?]))
    }

    fn read(raw: &'a [u8; LEN]) -> Result<Self, Refused> {
        let addr = |at: usize| Ipv4Addr::new(raw[at], raw[at + 1], raw[at + 2], raw[at + 3]);
        // Een lengte en dan de tekst; `get` weigert een lengte die buiten het blok wijst.
        let text = |at: usize, max: usize| {
            let len = usize::from(raw[at]);
            raw.get(at + 1..at + 1 + len).filter(|_| len <= max).ok_or(Refused::Malformed)
        };
        let mut luid = [0; 8];
        luid.copy_from_slice(&raw[LUID_AT..IP_AT]);
        Ok(Self {
            version: raw[0],
            command: raw[1],
            flags: raw[2],
            luid: u64::from_le_bytes(luid),
            ip: addr(IP_AT),
            mask: addr(MASK_AT),
            gateway: addr(GATEWAY_AT),
            dns: DNS_AT.map(addr),
            ssid: text(SSID_AT, SSID_MAX)?,
            passphrase: text(PASSPHRASE_AT, PASSPHRASE_MAX)?,
        })
    }

    fn write(&self) -> [u8; LEN] {
        let mut raw = [0; LEN];
        raw[..3].copy_from_slice(&[self.version, self.command, self.flags]);
        raw[LUID_AT..IP_AT].copy_from_slice(&self.luid.to_le_bytes());
        for (at, addr) in [(IP_AT, self.ip), (MASK_AT, self.mask), (GATEWAY_AT, self.gateway), (DNS_AT[0], self.dns[0]), (DNS_AT[1], self.dns[1])] {
            raw[at..at + 4].copy_from_slice(&addr.octets());
        }
        // Een te lange tekst wordt een onmogelijke lengte, zodat de ontvanger hem weigert.
        for (at, max, text) in [(SSID_AT, SSID_MAX, self.ssid), (PASSPHRASE_AT, PASSPHRASE_MAX, self.passphrase)] {
            raw[at] = u8::try_from(text.len()).unwrap_or(u8::MAX);
            if text.len() <= max {
                raw[at + 1..at + 1 + text.len()].copy_from_slice(text);
            }
        }
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use address::{mask_of, Fault};

    const LUID: u64 = 0x0006_0080_0100_0000;

    fn fixed() -> CardStatic {
        CardStatic {
            luid: LUID,
            ip: Ipv4Addr::new(192, 168, 1, 10),
            mask: mask_of(24),
            gateway: Some(Ipv4Addr::new(192, 168, 1, 1)),
            dns: Some([Some(Ipv4Addr::new(9, 9, 9, 9)), None]),
            until_window_closes: false,
        }
    }

    fn hotspot_on(ssid: &str, passphrase: &str) -> Request {
        Request::HotspotOn { ssid: ssid.into(), passphrase: passphrase.into() }
    }

    fn every_request() -> Vec<Request> {
        vec![
            Request::CardDhcp { luid: LUID, dns: None },
            Request::CardDhcp { luid: LUID, dns: Some([None; 2]) },
            Request::CardDhcp { luid: LUID, dns: Some([Some(Ipv4Addr::new(9, 9, 9, 9)), Some(Ipv4Addr::new(1, 1, 1, 1))]) },
            Request::CardStatic(fixed()),
            Request::CardStatic(CardStatic { gateway: None, dns: None, until_window_closes: true, ..fixed() }),
            Request::CardRestore { luid: LUID },
            Request::RenewAddress { luid: LUID },
            hotspot_on("Café boven", "Eigen-wachtwoord"),
            hotspot_on(&"s".repeat(SSID_MAX), &"w".repeat(PASSPHRASE_MAX)),
            Request::HotspotOff,
            Request::ShareOn { server: Ipv4Addr::new(192, 168, 8, 8), mask: mask_of(24) },
            Request::ShareOff,
        ]
    }

    #[test]
    fn every_request_arrives_as_it_was_sent() {
        for request in every_request() {
            assert_eq!(Request::decode(&request.encode()), Ok(request));
        }
    }

    /// Elke byte van elke vraag, met elke waarde: het hulpdeel stopt er niet op, en wat het
    /// aanneemt is precies wat er staat. Een plek die niemand bekijkt bestaat dus niet.
    #[test]
    fn a_changed_byte_is_refused_or_means_exactly_what_it_says() {
        for request in every_request() {
            for at in 0..LEN {
                for value in 0..=u8::MAX {
                    let mut raw = request.encode();
                    raw[at] = value;
                    if let Ok(read) = Request::decode(&raw) {
                        assert_eq!(read.encode(), raw, "{request:?} byte {at} = {value}");
                    }
                }
            }
        }
    }

    #[test]
    fn anything_that_is_not_a_request_is_refused() {
        let good = Request::HotspotOff.encode();
        assert_eq!(Request::decode(&[]), Err(Refused::Malformed));
        assert_eq!(Request::decode(&good[1..]), Err(Refused::Malformed));
        assert_eq!(Request::decode(&[&good[..], &[0]].concat()), Err(Refused::Malformed));
        for command in [0, 9, 255] {
            let mut raw = good;
            raw[1] = command;
            assert_eq!(Request::decode(&raw), Err(Refused::Malformed));
        }
        let mut other_version = good;
        other_version[0] = VERSION + 1;
        assert_eq!(Request::decode(&other_version), Err(Refused::OtherVersion));
        // Een kaart meesturen met een opdracht die er geen heeft.
        let mut extra = good;
        extra[3] = 1;
        assert_eq!(Request::decode(&extra), Err(Refused::Malformed));
    }

    /// Het venster controleert dit ook, maar een ander programma niet.
    #[test]
    fn the_helper_checks_the_values_itself() {
        let card = |change: fn(&mut CardStatic)| {
            let mut c = fixed();
            change(&mut c);
            Request::decode(&Request::CardStatic(c).encode()).unwrap_err()
        };
        assert_eq!(card(|c| c.luid = 0), Refused::Card);
        assert_eq!(card(|c| c.ip = Ipv4Addr::LOCALHOST), Refused::Address(Fault::Address));
        assert_eq!(card(|c| c.ip = Ipv4Addr::new(192, 168, 1, 255)), Refused::Address(Fault::Edge));
        assert_eq!(card(|c| c.mask = Ipv4Addr::new(255, 0, 255, 0)), Refused::Address(Fault::Mask));
        assert_eq!(card(|c| c.gateway = Some(Ipv4Addr::BROADCAST)), Refused::Gateway);
        assert_eq!(card(|c| c.dns = Some([None, Some(Ipv4Addr::new(239, 1, 1, 1))])), Refused::Dns);
        for (ssid, passphrase) in [
            ("", "Eigen-wachtwoord"),
            ("T8-Lan", crate::settings::KNOWN_HOTSPOT_PASSWORD),
            ("T8-Lan", "kort"),
            ("T8-Lan", "wachtwoordé"),
            ("T8\nLan", "Eigen-wachtwoord"),
            ("T8-Lan", "Eigen-wachtwoord\0"),
        ] {
            assert_eq!(Request::decode(&hotspot_on(ssid, passphrase).encode()), Err(Refused::Hotspot), "{ssid:?}");
        }
        // Te lang past niet in het blok.
        for too_long in [hotspot_on(&"s".repeat(33), "Eigen-wachtwoord"), hotspot_on("T8-Lan", &"w".repeat(300))] {
            assert_eq!(Request::decode(&too_long.encode()), Err(Refused::Malformed));
        }
        let share = Request::ShareOn { server: Ipv4Addr::new(192, 168, 8, 8), mask: Ipv4Addr::UNSPECIFIED };
        assert_eq!(Request::decode(&share.encode()), Err(Refused::Address(Fault::Mask)));
    }
}
