//! Een netwerkkaart zoals het hulpdeel hem ziet, en welke kaarten het mag wijzigen.

use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

/// Kenmerken die alleen een beheerder kan veranderen. De naam van een kaart hoort daar bewust
/// niet bij: de virtuele hotspotkaart van een Qualcomm heet precies zoals de echte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub luid: u64,
    /// Vaste herkenning van Windows (de GUID als getal), voor als een LUID opnieuw wordt gebruikt.
    pub id: u128,
    /// Hiermee noemen we de kaart in een opdracht aan Windows.
    pub index: u32,
    pub kind: Kind,
    pub is_up: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Een echte ethernet- of wifi-kaart, ook via usb.
    Real,
    /// De virtuele wifi-kaart die Windows zelf voor een hotspot maakt.
    Hotspot,
    /// Een andere virtuele ethernet- of wifi-kaart, zoals van Hyper-V.
    Virtual,
    /// VPN, tunnel, mobiel netwerk en al het andere.
    Other,
}

/// Hoe lang een instelling blijft staan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Door de gebruiker gekozen: blijft, ook na afsluiten.
    Lasting,
    /// Voor de DHCP-server of de hotspot: gaat terug zodra het venster weg is.
    Temporary,
}

/// Hoe de vraag binnenkwam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Via de dienst, zonder dat de gebruiker iets ziet.
    Service,
    /// De gebruiker heeft net de beheerdersvraag van Windows met ja beantwoord.
    Asked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotAllowed {
    Never,
    /// Mag wel als de gebruiker het per keer aan Windows bevestigt.
    AskFirst,
}

impl Card {
    pub fn check(&self, purpose: Purpose, way: Way) -> Result<(), NotAllowed> {
        match (self.kind, purpose) {
            (Kind::Real, _) => Ok(()),
            // Het venster maakt deze kaart zelf, dus het hulpdeel kan niet nagaan of het de
            // hotspot van T8-Lan is. Een blijvende instelling heeft hier niemand nodig.
            (Kind::Hotspot, Purpose::Temporary) => Ok(()),
            (Kind::Virtual, Purpose::Lasting) if way == Way::Asked => Ok(()),
            (Kind::Virtual, Purpose::Lasting) => Err(NotAllowed::AskFirst),
            _ => Err(NotAllowed::Never),
        }
    }
}

/// Hoe een kaart is ingesteld; niet wat hij op dit moment van het netwerk kreeg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// `None`: adres van de DHCP-server op het netwerk.
    pub fixed: Option<Fixed>,
    /// Zelf ingevulde DNS-servers; leeg als die van het netwerk komen.
    pub dns: Vec<Ipv4Addr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixed {
    pub ip: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub gateway: Option<Ipv4Addr>,
    /// Er staan nog meer adressen of gateways op de kaart. Die gaan bij het wijzigen verloren,
    /// dus zo'n kaart laten we met rust.
    pub more: bool,
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn card(luid: u64, kind: Kind) -> Card {
        Card { luid, id: luid.into(), index: luid as u32 + 10, kind, is_up: true }
    }

    #[test]
    fn who_may_change_what() {
        use {Kind::*, NotAllowed::*, Purpose::*, Way::*};
        for (kind, purpose, service, asked) in [
            (Real, Lasting, Ok(()), Ok(())),
            (Real, Temporary, Ok(()), Ok(())),
            (Hotspot, Lasting, Err(Never), Err(Never)),
            (Hotspot, Temporary, Ok(()), Ok(())),
            (Virtual, Lasting, Err(AskFirst), Ok(())),
            (Virtual, Temporary, Err(Never), Err(Never)),
            (Other, Lasting, Err(Never), Err(Never)),
            (Other, Temporary, Err(Never), Err(Never)),
        ] {
            let c = card(1, kind);
            assert_eq!(c.check(purpose, Service), service, "{kind:?} {purpose:?}");
            assert_eq!(c.check(purpose, Asked), asked, "{kind:?} {purpose:?} na de vraag");
        }
    }
}
