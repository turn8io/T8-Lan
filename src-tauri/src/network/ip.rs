//! Het IPv4-adres van een kaart instellen zonder de dienst (netsh), met de meldingen in gewone taal
//! voor tekst uit het venster, en een ARP-vraag wie een adres al heeft.

use super::address::{self, Fault};
use super::netsh;
use std::net::Ipv4Addr;

pub use super::address::{host_bits, mask_of};

/// Als [`address::check_static`], voor tekst uit het venster en met een melding in gewone taal.
pub fn check_static(ip: &str, mask: &str) -> Result<(), String> {
    let addr: Ipv4Addr = ip.parse().map_err(|_| bad_ip(ip))?;
    let mask_addr: Ipv4Addr = mask.parse().map_err(|_| bad_mask(mask))?;
    address::check_static(addr, mask_addr).map_err(|fault| match fault {
        Fault::Address => bad_ip(ip),
        Fault::Mask => bad_mask(mask),
        Fault::Edge => say!(
            "{ip} is het eerste of laatste adres van het subnet. Kies een adres daartussen.",
            "{ip} is the first or last address of the subnet. Choose an address in between."
        ),
    })
}

pub fn bad_ip(ip: &str) -> String {
    say!(
        "{ip} is geen bruikbaar IP-adres. Vul een adres in zoals 192.168.1.10.",
        "{ip} is not a usable IP address. Enter an address such as 192.168.1.10."
    )
}

pub fn bad_mask(mask: &str) -> String {
    say!(
        "Het subnetmasker '{mask}' klopt niet. Gebruik bijvoorbeeld 255.255.255.0.",
        "Subnet mask '{mask}' is not valid. Use 255.255.255.0, for example."
    )
}

/// Stel met netsh het adres van een kaart in.
fn set_address(args: &[&str]) -> Result<(), String> {
    netsh::run(args).map_err(|e| say!(
        "De netwerkkaart instellen lukte niet. Controleer of de kaart nog aan staat. ({e})",
        "Could not set up the network card. Check that the card is still switched on. ({e})"
    ))
}

pub fn set_static(adapter: &str, ip: &str, subnet: &str, gateway: &str) -> Result<(), String> {
    let name = format!("name={adapter}");
    let addr = format!("addr={ip}");
    let mask = format!("mask={subnet}");
    let gw = format!("gateway={gateway}");
    set_address(&[
        "interface", "ipv4", "set", "address",
        &name, "source=static", &addr, &mask, &gw,
    ])
}

/// Statisch IP zónder default gateway. Gebruikt door de DHCP-server: de adapter hangt
/// dan aan een los netwerk of een directe kabel, en mag de internetroute van de pc (via
/// WiFi of een tweede kaart) niet kapen.
pub fn set_static_no_gateway(adapter: &str, ip: &str, subnet: &str) -> Result<(), String> {
    set_static(adapter, ip, subnet, "none")
}

pub fn set_dhcp(adapter: &str) -> Result<(), String> {
    let name = format!("name={adapter}");
    set_address(&["interface", "ipv4", "set", "address", &name, "source=dhcp"])
}

/// Zonder DHCP-server blijft `ipconfig /renew` ruim drie minuten hangen (gemeten: 219 s).
/// Een server die er is antwoordt binnen enkele seconden.
const RENEW_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(12);

/// Vraag opnieuw een DHCP-lease aan (`ipconfig /renew`) voor een kaart die op een
/// 169.254-noodadres staat. Windows probeert zelf pas na minuten opnieuw; de monteur die
/// net een kabel heeft ingestoken wil dat nu.
pub fn renew_dhcp(adapter: &str) -> Result<(), String> {
    match netsh::run_with_timeout("ipconfig.exe", &["/renew", adapter], RENEW_TIMEOUT)? {
        true => Ok(()),
        false => Err(say!(
            "Geen adres gekregen. Controleer de kabel en de DHCP-server, of stel een statisch IP in.",
            "No address received. Check the cable and the DHCP server, or set a static IP."
        )),
    }
}

/// Zet `ip` statisch op `adapter`, maar maak het adres eerst vrij als een slapende adapter
/// het nog vasthoudt. Windows bewaart de IP-configuratie van een virtuele hotspot-adapter
/// ook nadat die verdwenen is; na een crash of hard afsluiten staat het server-IP dan nog
/// op de oude adapter en weigert `set address` met "het object bestaat al". Een adapter
/// die UP is en het adres heeft is wel een echte botsing: dan een duidelijke fout.
pub fn claim_static_no_gateway(adapter: &str, ip: &str, subnet: &str) -> Result<(), String> {
    let holders = super::adapter::list_adapters()?
        .into_iter()
        .filter(|a| a.friendly_name != adapter && a.current_ip.as_deref() == Some(ip));
    for other in holders {
        if other.is_up {
            let card = &other.friendly_name;
            return Err(say!(
                "{ip} staat al op de netwerkkaart '{card}'. Kies een ander adres of zet die kaart uit.",
                "{ip} is already set on network card '{card}'. Choose another address or switch that card off."
            ));
        }
        set_dhcp(&other.friendly_name)?;
    }
    set_static_no_gateway(adapter, ip, subnet)
}

/// Vraag via ARP het MAC-adres bij `ip` op; `None` als niemand antwoordt. Met `src` (het
/// IP van een adapter) gaat de ARP via die adapter; zonder `src` kiest Windows er zelf een,
/// en dat is op een pc met meerdere kaarten niet altijd de gekozen kaart.
pub fn check_ip_conflict(ip: &str, src: Option<Ipv4Addr>) -> Result<Option<String>, String> {
    use windows::Win32::NetworkManagement::IpHelper::SendARP;

    let parsed: Ipv4Addr = ip.parse().map_err(|_| bad_ip(ip))?;
    let dest_ip: u32 = u32::from_le_bytes(parsed.octets());

    let mut mac_buf = [0u8; 8];
    let mut mac_len: u32 = 6;

    // SAFETY: Windows schrijft hooguit `mac_len` bytes, en `mac_buf` is groter.
    let result = unsafe {
        SendARP(
            dest_ip,
            src.map_or(0, |a| u32::from_le_bytes(a.octets())),
            mac_buf.as_mut_ptr() as *mut _,
            &mut mac_len,
        )
    };

    if result == 0 && mac_len >= 6 {
        Ok(Some(crate::util::mac_text(&mac_buf[..6])))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_address_and_mask_must_make_sense() {
        for (ip, mask) in [
            ("192.168.1.10", "255.255.255.0"),
            ("10.0.1.0", "255.255.0.0"),
            ("10.0.0.1", "255.255.255.252"),
        ] {
            assert!(check_static(ip, mask).is_ok(), "{ip} {mask}");
        }
        for (ip, mask) in [
            ("192.168.1.10", "255.255.0.255"),
            ("192.168.1.10", "0.0.0.0"),
            ("192.168.1.10", "255.255.255.254"),
            ("192.168.1.10", "255.255.255.255"),
            ("192.168.1.0", "255.255.255.0"),
            ("192.168.1.255", "255.255.255.0"),
            ("0.0.0.0", "255.255.255.0"),
            ("127.0.0.1", "255.0.0.0"),
            ("239.1.1.1", "255.255.255.0"),
            ("192.168.1", "255.255.255.0"),
            ("", "255.255.255.0"),
        ] {
            assert!(check_static(ip, mask).is_err(), "{ip} {mask}");
        }
    }
}
