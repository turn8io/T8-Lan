//! Elke wijziging aan Windows gaat hierlangs, op een van twee manieren.
//!
//! - **Zelf**, als T8-Lan als beheerder draait. Zo werkt het zonder de dienst, en zo werkte het altijd.
//! - **Via het hulpdeel** (`helper/`), als de dienst er staat. Dan draait T8-Lan als gewone gebruiker.
//!
//! De keuze valt een keer, bij de start. Kijken (kaarten, status, scannen) kan altijd zelf.

use crate::helper::Client;
use crate::network::{dns, ip, nat};
use crate::switching::{self, PreviousConfig};
use std::net::Ipv4Addr;
use std::sync::OnceLock;

static HELPER: OnceLock<Client> = OnceLock::new();

/// Hoe T8-Lan nu verder moet.
#[derive(Debug, PartialEq, Eq)]
pub enum Way {
    Direct,
    Helper,
    /// Geen beheerder en geen dienst: opnieuw starten, met de beheerdersvraag van Windows.
    AskAdmin,
}

/// Een beheerder heeft het hulpdeel niet nodig: zo blijft er altijd een weg als dat niet werkt.
pub fn way(is_admin: bool, helper_available: bool) -> Way {
    match (is_admin, helper_available) {
        (true, _) => Way::Direct,
        (false, true) => Way::Helper,
        (false, false) => Way::AskAdmin,
    }
}

/// Laat vanaf nu alles door het hulpdeel doen.
pub fn use_helper() {
    HELPER.get_or_init(Client::of_service);
}

/// Het hulpdeel, of `None` als T8-Lan het zelf doet.
pub fn helper() -> Option<&'static Client> {
    HELPER.get()
}

/// Adres en DNS-servers van het netwerk.
pub fn to_dhcp(card: &str) -> Result<(), String> {
    if let Some(helper) = helper() {
        return helper.to_dhcp(card, Some(&[]));
    }
    ip::set_dhcp(card)?;
    let _ = dns::set(card, &[]);
    Ok(())
}

/// Een vast adres. Zonder `dns` blijven de DNS-servers zoals ze zijn.
pub fn to_static(card: &str, addr: &str, mask: &str, gateway: &str, dns: &[Ipv4Addr]) -> Result<(), String> {
    if let Some(helper) = helper() {
        let (addr, mask) = parsed(addr, mask)?;
        let gateway = gateway.parse().map_err(|_| ip::bad_ip(gateway))?;
        return helper.to_static(card, addr, mask, Some(gateway), Some(dns).filter(|d| !d.is_empty()));
    }
    ip::set_static(card, addr, mask, gateway)?;
    if !dns.is_empty() {
        let _ = dns::set(card, dns);
    }
    Ok(())
}

/// Zet het adres van `cfg` terug; via het hulpdeel gaan de DNS-servers in dezelfde vraag mee.
pub fn restore_address(cfg: &PreviousConfig) -> Result<(), String> {
    let Some(helper) = helper() else { return switching::restore_address(cfg) };
    let (card, dns) = (&cfg.adapter_name, cfg.dns.as_deref());
    if cfg.was_dhcp {
        return helper.to_dhcp(card, dns);
    }
    let (Some(addr), Some(mask)) = (&cfg.ip, &cfg.subnet) else { return Err(switching::incomplete()) };
    let (addr, mask) = parsed(addr, mask)?;
    let gateway = cfg.gateway.as_ref().map(|g| g.parse().map_err(|_| ip::bad_ip(g))).transpose()?;
    helper.to_static(card, addr, mask, gateway, dns)
}

pub fn renew(card: &str) -> Result<(), String> {
    helper().map_or_else(|| ip::renew_dhcp(card), |helper| helper.renew(card))
}

/// Leen een kaart voor de DHCP-server of hotspot: een vast adres zonder gateway.
pub fn borrow(card: &str, addr: Ipv4Addr, mask: Ipv4Addr) -> Result<(), String> {
    helper().map_or_else(
        || ip::claim_static_no_gateway(card, &addr.to_string(), &mask.to_string()),
        |helper| helper.borrow(card, addr, mask),
    )
}

/// Zet een kaart van de DHCP-server terug. Het hulpdeel weet zelf hoe hij stond.
pub fn give_back(before: &PreviousConfig) -> Result<(), String> {
    helper().map_or_else(|| switching::restore(before), |helper| helper.give_back(&before.adapter_name))
}

/// Maak de kaart van de hotspot weer vrij.
pub fn free(card: &str) {
    let _ = helper().map_or_else(|| ip::set_dhcp(card), |helper| helper.give_back(card));
}

/// Deel internet met het netwerk van dit adres.
pub fn share(server: Ipv4Addr, mask: Ipv4Addr) -> Result<(), String> {
    helper().map_or_else(|| nat::enable(server, mask), |helper| helper.share(server, mask))
}

/// Zet internet delen uit. `false`: Windows zegt dat de regel er nog is. Het hulpdeel leest zelf terug
/// en blijft het proberen.
#[must_use]
pub fn unshare() -> bool {
    let Some(helper) = helper() else {
        nat::disable();
        return nat::is_off();
    };
    helper.unshare();
    true
}

fn parsed(addr: &str, mask: &str) -> Result<(Ipv4Addr, Ipv4Addr), String> {
    Ok((addr.parse().map_err(|_| ip::bad_ip(addr))?, mask.parse().map_err(|_| ip::bad_mask(mask))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zonder dienst blijft T8-Lan werken zoals het deed: zelf, na de beheerdersvraag.
    #[test]
    fn without_the_service_everything_stays_as_it_was() {
        assert_eq!(way(false, false), Way::AskAdmin);
        assert_eq!(way(true, false), Way::Direct);
        assert_eq!(way(false, true), Way::Helper);
        assert_eq!(way(true, true), Way::Direct);
        assert!(helper().is_none(), "zonder keuze doet T8-Lan het zelf");
    }
}
