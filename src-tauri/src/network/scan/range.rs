//! Welke adressen een scan langsgaat.

use crate::network::ip::mask_of;
use std::net::Ipv4Addr;

/// Grootste bereik dat in één scan past: /22 = 1022 adressen.
const MIN_PREFIX: u32 = 22;

/// Wat een scan gaat doen: via welke adapter, welke adressen, en of die adressen direct
/// bereikbaar zijn (ARP en multicast) of achter een router liggen.
#[derive(Debug, PartialEq)]
pub struct ScanPlan {
    pub iface: Ipv4Addr,
    pub hosts: Vec<Ipv4Addr>,
    pub on_link: bool,
}

/// Bepaal het scanbereik. Zonder `target` het eigen subnet van de adapter (uit IP en
/// masker; bij een masker ruimer dan /22 het /24 rond het adapter-IP). Met `target` een
/// bereik ("192.168.101.1-254") of een subnet ("192.168.101.0/24", "192.168.101.0" of
/// "192.168.101", alle drie /24).
pub fn plan(iface_ip: &str, mask: Option<&str>, target: Option<&str>) -> Result<ScanPlan, String> {
    let iface: Ipv4Addr = iface_ip
        .parse()
        .map_err(|_| crate::text::unexpected(iface_ip))?;
    let own_prefix = mask
        .and_then(|m| m.parse::<Ipv4Addr>().ok())
        .map(|m| u32::from(m).leading_ones())
        .unwrap_or(24);

    let hosts = match target.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) if t.contains('-') => parse_range(t)?,
        Some(t) => {
            let (net, prefix) = parse_target(t)?;
            if prefix < MIN_PREFIX {
                return Err(say!(
                    "Dit bereik is te groot. Scan het in stukken, bijvoorbeeld 192.168.101.1-254.",
                    "This range is too large. Scan it in parts, such as 192.168.101.1-254."
                ));
            }
            hosts_of(net, prefix)
        }
        None => {
            let prefix = if (MIN_PREFIX..=30).contains(&own_prefix) { own_prefix } else { 24 };
            hosts_of(network_of(iface, prefix), prefix)
        }
    };
    // Direct bereikbaar als het hele bereik binnen het eigen subnet van de adapter valt.
    let own_net = network_of(iface, own_prefix);
    let on_link = hosts.iter().all(|h| network_of(*h, own_prefix) == own_net);

    Ok(ScanPlan { iface, hosts, on_link })
}

/// "192.168.101.1-254" → de adressen .1 t/m .254 (grenzen inbegrepen).
fn parse_range(target: &str) -> Result<Vec<Ipv4Addr>, String> {
    let invalid = || say!(
        "Het bereik '{target}' klopt niet. Schrijf het als 192.168.101.1-254.",
        "Range '{target}' is not valid. Write it as 192.168.101.1-254."
    );
    let (first, last) = target.split_once('-').ok_or_else(invalid)?;
    let first: Ipv4Addr = first.trim().parse().map_err(|_| invalid())?;
    let last: u8 = last.trim().parse().map_err(|_| invalid())?;
    let [a, b, c, start] = first.octets();
    if last < start {
        return Err(invalid());
    }
    Ok((start..=last).map(|h| Ipv4Addr::new(a, b, c, h)).collect())
}

fn network_of(ip: Ipv4Addr, prefix: u32) -> u32 {
    u32::from(ip) & u32::from(mask_of(prefix))
}

/// "a.b.c.d/nn", "a.b.c.d" of "a.b.c" → (netwerkadres, prefix). Zonder prefix /24.
fn parse_target(target: &str) -> Result<(u32, u32), String> {
    let invalid = || say!(
        "Het subnet '{target}' klopt niet. Schrijf het als 192.168.101.0/24.",
        "Subnet '{target}' is not valid. Write it as 192.168.101.0/24."
    );
    let (addr, prefix) = match target.split_once('/') {
        Some((a, p)) => (a.trim(), p.trim().parse::<u32>().map_err(|_| invalid())?),
        None => (target, 24),
    };
    if prefix > 32 {
        return Err(invalid());
    }
    // Drie octetten ("192.168.101") zijn een /24 in monteurstaal.
    let full = if addr.matches('.').count() == 2 { format!("{addr}.0") } else { addr.to_string() };
    let ip: Ipv4Addr = full.parse().map_err(|_| invalid())?;
    Ok((network_of(ip, prefix), prefix))
}

/// Alle hostadressen van een netwerk, zonder netwerk- en broadcastadres (behalve bij /31
/// en /32, waar die niet bestaan).
fn hosts_of(net: u32, prefix: u32) -> Vec<Ipv4Addr> {
    let size = 1u32 << (32 - prefix);
    let range = if size <= 2 { 0..size } else { 1..size - 1 };
    range.map(|h| Ipv4Addr::from(net + h)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn default_range_follows_the_adapter_mask() {
        let p = plan("192.168.1.225", Some("255.255.255.0"), None).unwrap();
        assert_eq!(p.hosts.len(), 254);
        assert_eq!((p.hosts[0], p.hosts[253]), (ip("192.168.1.1"), ip("192.168.1.254")));
        assert!(p.on_link);

        let p = plan("10.0.5.20", Some("255.255.254.0"), None).unwrap();
        assert_eq!(p.hosts.len(), 510);
        assert_eq!((p.hosts[0], p.hosts[509]), (ip("10.0.4.1"), ip("10.0.5.254")));
    }

    #[test]
    fn wide_adapter_mask_falls_back_to_the_slash_24_around_the_ip() {
        let p = plan("10.20.30.40", Some("255.0.0.0"), None).unwrap();
        assert_eq!(p.hosts.len(), 254);
        assert_eq!(p.hosts[0], ip("10.20.30.1"));
        assert!(p.on_link);
    }

    #[test]
    fn other_subnet_is_routed_and_accepts_short_notations() {
        for target in ["192.168.101.0/24", "192.168.101.0", "192.168.101", " 192.168.101.77 "] {
            let p = plan("192.168.21.5", Some("255.255.255.0"), Some(target)).unwrap();
            assert_eq!(p.hosts.len(), 254, "{target}");
            assert_eq!(p.hosts[0], ip("192.168.101.1"));
            assert!(!p.on_link);
        }
    }

    #[test]
    fn target_inside_a_wide_own_subnet_stays_on_link() {
        let p = plan("10.20.30.40", Some("255.255.0.0"), Some("10.20.99.0/24")).unwrap();
        assert!(p.on_link);
        // Groter dan het eigen subnet: een deel ligt achter de router.
        let p = plan("192.168.4.10", Some("255.255.255.0"), Some("192.168.4.0/22")).unwrap();
        assert_eq!(p.hosts.len(), 1022);
        assert!(!p.on_link);
    }

    #[test]
    fn rejects_too_large_and_malformed_targets() {
        assert!(plan("10.0.0.5", None, Some("10.0.0.0/16")).is_err());
        assert!(plan("10.0.0.5", None, Some("camera's")).is_err());
        assert!(plan("10.0.0.5", None, Some("10.0.0.0/40")).is_err());
        assert_eq!(plan("10.0.0.5", None, Some("10.0.0.9/32")).unwrap().hosts, vec![ip("10.0.0.9")]);
    }

    #[test]
    fn range_notation_gives_exactly_those_hosts() {
        let p = plan("192.168.21.5", Some("255.255.255.0"), Some("192.168.101.1-254")).unwrap();
        assert_eq!(p.hosts.len(), 254);
        assert_eq!((p.hosts[0], p.hosts[253]), (ip("192.168.101.1"), ip("192.168.101.254")));
        assert!(!p.on_link);

        let p = plan("192.168.21.5", Some("255.255.255.0"), Some("192.168.21.100 - 120")).unwrap();
        assert_eq!(p.hosts.len(), 21);
        assert!(p.on_link);

        assert!(plan("10.0.0.5", None, Some("10.0.0.50-20")).is_err());
        assert!(plan("10.0.0.5", None, Some("10.0.0-20")).is_err());
    }
}
