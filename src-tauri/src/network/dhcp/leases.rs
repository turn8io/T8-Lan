//! Wie welk adres heeft, en wat een verzoek daaraan verandert.

use super::packet::*;
use super::pool::Pool;
use serde::Serialize;
use std::collections::HashMap;
use std::net::Ipv4Addr;

/// Hoe lang een OFFER gereserveerd blijft als de client nooit een REQUEST stuurt.
const OFFER_HOLD_MS: i64 = 60_000;
/// Eerste leasetijd voor een apparaat dat een adres claimt zonder dat wij het aanboden.
const UNKNOWN_LEASE_SECS: u32 = 120;
/// Hoe lang een door een client geweigerd (DECLINE) adres buiten gebruik blijft.
const DECLINE_HOLD_MS: i64 = 10 * 60_000;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LeaseState {
    Offered,
    Bound,
}

#[derive(Debug, Clone, Serialize)]
pub struct Lease {
    pub ip: String,
    pub mac: String,
    pub hostname: Option<String>,
    pub vendor: Option<String>,
    pub state: LeaseState,
    pub since_ms: i64,
    pub expires_ms: i64,
}

/// Door de serverthread en de IPC-laag gedeelde toestand.
#[derive(Default)]
pub struct Shared {
    pub leases: Vec<Lease>,
    /// Door clients geweigerde adressen (DECLINE) → tot wanneer ze buiten gebruik blijven.
    pub declined: HashMap<u32, i64>,
    pub listening: bool,
    pub error: Option<String>,
}

/// Verwerk één verzoek. Geeft `(berichttype, bytes)` van het antwoord, of `None` als we
/// niets sturen. Werkt op de gedeelde leasetabel.
pub fn handle(req: &Packet, pool: &Pool, s: &mut Shared, now: i64) -> Option<(u8, Vec<u8>)> {
    expire(s, now);
    let mac = req.mac();
    match req.msg_type? {
        DHCPDISCOVER => {
            let ip = choose_ip(s, pool, &mac, req.opt_ipv4(OPT_REQUESTED_IP), now)?;
            upsert_lease(s, &mac, ip, LeaseState::Offered, now + OFFER_HOLD_MS, req, now);
            Some((DHCPOFFER, build_reply(req, pool, DHCPOFFER, Some(ip))))
        }
        DHCPREQUEST => {
            // Client kiest een andere server: onze offer intrekken, niets sturen.
            if let Some(sid) = req.server() {
                if sid != pool.server {
                    s.leases
                        .retain(|l| !(l.mac == mac && l.state == LeaseState::Offered));
                    return None;
                }
            }
            let requested = req
                .opt_ipv4(OPT_REQUESTED_IP)
                .or_else(|| (!req.ciaddr.is_unspecified()).then_some(req.ciaddr))?;
            let free_for_mac = pool.contains(requested)
                && !s.declined.contains_key(&u32::from(requested))
                && !s
                    .leases
                    .iter()
                    .any(|l| l.ip == requested.to_string() && l.mac != mac);
            if !free_for_mac {
                s.leases.retain(|l| l.mac != mac);
                return Some((DHCPNAK, build_reply(req, pool, DHCPNAK, None)));
            }
            // Een onbekend apparaat dat meteen een adres claimt (het had dat van vóór een herstart,
            // of het verzint er een) krijgt het kort. Wie echt is, verlengt en krijgt de volle tijd.
            let mut terms = *pool;
            if !s.leases.iter().any(|l| l.mac == mac) {
                terms.lease_secs = terms.lease_secs.min(UNKNOWN_LEASE_SECS);
            }
            let expires = now + i64::from(terms.lease_secs) * 1000;
            upsert_lease(s, &mac, requested, LeaseState::Bound, expires, req, now);
            Some((DHCPACK, build_reply(req, &terms, DHCPACK, Some(requested))))
        }
        DHCPRELEASE => {
            s.leases.retain(|l| l.mac != mac);
            None
        }
        DHCPDECLINE => {
            // Een apparaat weigert alleen het adres dat het zelf van ons kreeg; anders legt één
            // apparaat de hele pool plat.
            let own = |ip: &Ipv4Addr| s.leases.iter().any(|l| l.mac == mac && l.ip == ip.to_string());
            if let Some(ip) = req.opt_ipv4(OPT_REQUESTED_IP).filter(own) {
                s.declined.insert(u32::from(ip), now + DECLINE_HOLD_MS);
            }
            s.leases.retain(|l| l.mac != mac);
            None
        }
        DHCPINFORM => Some((DHCPACK, build_reply(req, pool, DHCPACK, None))),
        _ => None,
    }
}

fn expire(s: &mut Shared, now: i64) {
    s.leases.retain(|l| l.expires_ms > now);
    s.declined.retain(|_, until| *until > now);
}

/// Kies een adres: eerst een bestaande lease van dit MAC, dan het gevraagde adres als
/// dat vrij is, anders het eerste vrije adres in de pool.
fn choose_ip(
    s: &Shared,
    pool: &Pool,
    mac: &str,
    requested: Option<Ipv4Addr>,
    now: i64,
) -> Option<Ipv4Addr> {
    if let Some(l) = s.leases.iter().find(|l| l.mac == mac) {
        if let Ok(ip) = l.ip.parse::<Ipv4Addr>() {
            if pool.contains(ip) {
                return Some(ip);
            }
        }
    }
    let is_free = |ip: Ipv4Addr| {
        pool.contains(ip)
            && !s.declined.get(&u32::from(ip)).is_some_and(|until| *until > now)
            && !s.leases.iter().any(|l| l.ip == ip.to_string())
    };
    if let Some(r) = requested.filter(|r| is_free(*r)) {
        return Some(r);
    }
    (pool.first..=pool.last)
        .map(Ipv4Addr::from)
        .find(|ip| is_free(*ip))
}

fn upsert_lease(
    s: &mut Shared,
    mac: &str,
    ip: Ipv4Addr,
    state: LeaseState,
    expires_ms: i64,
    req: &Packet,
    now: i64,
) {
    let hostname = req.opt_string(OPT_HOSTNAME);
    let vendor = req.opt_string(OPT_VENDOR_CLASS);
    // Eén lease per MAC; en het adres mag niet ook bij een ander MAC hangen.
    s.leases.retain(|l| l.mac != mac && l.ip != ip.to_string());
    s.leases.push(Lease {
        ip: ip.to_string(),
        mac: mac.to_string(),
        hostname,
        vendor,
        state,
        since_ms: now,
        expires_ms,
    });
    s.leases.sort_by_key(|l| l.ip.parse::<Ipv4Addr>().map(u32::from).unwrap_or(0));
}

#[cfg(test)]
mod tests {
    use super::super::pool::example;
    use super::super::packet::testing::*;
    use super::*;
    use std::net::SocketAddr;

    /// Kapotte pakketten mogen de server nooit stoppen, en een vreemd adres weigeren mag
    /// de lijst niet laten groeien.
    #[test]
    fn broken_packets_never_stop_the_server() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        for kind in 0..=9 {
            let opts: &[(u8, &[u8])] = &[(OPT_REQUESTED_IP, &[10, 0, 0, 9]), (OPT_HOSTNAME, b"cam\xff")];
            let packet = client_packet(kind, [1, 2, 3, 4, 5, 6], Ipv4Addr::UNSPECIFIED, opts);
            for broken in crate::util::mangled(&packet) {
                if let Some(req) = Packet::parse(&broken) {
                    let _ = handle(&req, &pool, &mut s, 0);
                }
            }
        }
        assert!(s.declined.keys().all(|ip| pool.contains(Ipv4Addr::from(*ip))));
    }

    #[test]
    fn discover_then_request_binds_first_pool_address() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        let mac = [0x44, 0x19, 0xB6, 0x01, 0x02, 0x03];

        let disc = client_packet(DHCPDISCOVER, mac, Ipv4Addr::UNSPECIFIED, &[(OPT_HOSTNAME, b"cam-1")]);
        let req = Packet::parse(&disc).unwrap();
        let (t, offer) = handle(&req, &pool, &mut s, 1_000).unwrap();
        assert_eq!(t, DHCPOFFER);
        assert_eq!(&offer[16..20], &[192, 168, 8, 100], "yiaddr");
        assert_eq!(opt_of(&offer, OPT_SERVER_ID).unwrap(), vec![192, 168, 8, 8]);
        assert_eq!(opt_of(&offer, OPT_SUBNET_MASK).unwrap(), vec![255, 255, 255, 0]);
        assert_eq!(opt_of(&offer, OPT_LEASE_TIME).unwrap(), 3600u32.to_be_bytes().to_vec());
        assert!(offer.len() >= MIN_PACKET);
        assert_eq!(s.leases.len(), 1);
        assert_eq!(s.leases[0].state, LeaseState::Offered);
        assert_eq!(s.leases[0].hostname.as_deref(), Some("cam-1"));

        let rq = client_packet(
            DHCPREQUEST,
            mac,
            Ipv4Addr::UNSPECIFIED,
            &[(OPT_REQUESTED_IP, &[192, 168, 8, 100]), (OPT_SERVER_ID, &[192, 168, 8, 8])],
        );
        let req = Packet::parse(&rq).unwrap();
        let (t, ack) = handle(&req, &pool, &mut s, 2_000).unwrap();
        assert_eq!(t, DHCPACK);
        assert_eq!(&ack[16..20], &[192, 168, 8, 100]);
        assert_eq!(s.leases[0].state, LeaseState::Bound);
        assert_eq!(s.leases[0].expires_ms, 2_000 + 3_600_000);
        assert_eq!(s.leases[0].mac, "44:19:B6:01:02:03");
    }

    #[test]
    fn second_client_gets_next_address_and_same_mac_keeps_its_lease() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        let a = [1, 1, 1, 1, 1, 1];
        let b = [2, 2, 2, 2, 2, 2];
        let d = |mac| client_packet(DHCPDISCOVER, mac, Ipv4Addr::UNSPECIFIED, &[]);
        let pa = d(a);
        let pb = d(b);
        let (_, offer_a) = handle(&Packet::parse(&pa).unwrap(), &pool, &mut s, 0).unwrap();
        let (_, offer_b) = handle(&Packet::parse(&pb).unwrap(), &pool, &mut s, 0).unwrap();
        assert_eq!(&offer_a[16..20], &[192, 168, 8, 100]);
        assert_eq!(&offer_b[16..20], &[192, 168, 8, 101]);
        // A vraagt opnieuw: zelfde adres.
        let (_, again) = handle(&Packet::parse(&pa).unwrap(), &pool, &mut s, 10).unwrap();
        assert_eq!(&again[16..20], &[192, 168, 8, 100]);
        assert_eq!(s.leases.len(), 2);
    }

    #[test]
    fn request_for_foreign_or_taken_address_is_nak() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        // Apparaat met oude lease uit een ander netwerk (renew via broadcast).
        let rq = client_packet(DHCPREQUEST, [9; 6], Ipv4Addr::new(10, 0, 0, 5), &[]);
        let (t, nak) = handle(&Packet::parse(&rq).unwrap(), &pool, &mut s, 0).unwrap();
        assert_eq!(t, DHCPNAK);
        assert_eq!(opt_of(&nak, OPT_MSG_TYPE).unwrap(), vec![DHCPNAK]);
        assert!(opt_of(&nak, OPT_LEASE_TIME).is_none());

        // Adres bezet door een ander MAC → NAK.
        let d = client_packet(DHCPDISCOVER, [1; 6], Ipv4Addr::UNSPECIFIED, &[]);
        handle(&Packet::parse(&d).unwrap(), &pool, &mut s, 0).unwrap();
        let rq2 = client_packet(
            DHCPREQUEST,
            [2; 6],
            Ipv4Addr::UNSPECIFIED,
            &[(OPT_REQUESTED_IP, &[192, 168, 8, 100])],
        );
        let (t, _) = handle(&Packet::parse(&rq2).unwrap(), &pool, &mut s, 0).unwrap();
        assert_eq!(t, DHCPNAK);
    }

    #[test]
    fn request_to_other_server_withdraws_offer_silently() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        let d = client_packet(DHCPDISCOVER, [1; 6], Ipv4Addr::UNSPECIFIED, &[]);
        handle(&Packet::parse(&d).unwrap(), &pool, &mut s, 0).unwrap();
        let rq = client_packet(
            DHCPREQUEST,
            [1; 6],
            Ipv4Addr::UNSPECIFIED,
            &[(OPT_REQUESTED_IP, &[192, 168, 1, 50]), (OPT_SERVER_ID, &[192, 168, 1, 1])],
        );
        assert!(handle(&Packet::parse(&rq).unwrap(), &pool, &mut s, 0).is_none());
        assert!(s.leases.is_empty());
    }

    #[test]
    fn release_decline_and_expiry_free_addresses() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        let d = client_packet(DHCPDISCOVER, [1; 6], Ipv4Addr::UNSPECIFIED, &[]);
        handle(&Packet::parse(&d).unwrap(), &pool, &mut s, 0).unwrap();
        let rel = client_packet(DHCPRELEASE, [1; 6], Ipv4Addr::new(192, 168, 8, 100), &[]);
        assert!(handle(&Packet::parse(&rel).unwrap(), &pool, &mut s, 1).is_none());
        assert!(s.leases.is_empty());

        // DECLINE blokkeert het adres, maar alleen van wie het kreeg: een vreemde verandert niets.
        let foreign = client_packet(DHCPDECLINE, [7; 6], Ipv4Addr::UNSPECIFIED, &[(OPT_REQUESTED_IP, &[192, 168, 8, 100])]);
        handle(&Packet::parse(&foreign).unwrap(), &pool, &mut s, 1);
        assert!(s.declined.is_empty());
        let (_, offer) = handle(&Packet::parse(&d).unwrap(), &pool, &mut s, 1).unwrap();
        assert_eq!(&offer[16..20], &[192, 168, 8, 100]);
        // Daarna krijgt de volgende DISCOVER .101.
        let dec = client_packet(
            DHCPDECLINE,
            [1; 6],
            Ipv4Addr::UNSPECIFIED,
            &[(OPT_REQUESTED_IP, &[192, 168, 8, 100])],
        );
        handle(&Packet::parse(&dec).unwrap(), &pool, &mut s, 2);
        let d2 = client_packet(DHCPDISCOVER, [3; 6], Ipv4Addr::UNSPECIFIED, &[]);
        let (_, offer) = handle(&Packet::parse(&d2).unwrap(), &pool, &mut s, 3).unwrap();
        assert_eq!(&offer[16..20], &[192, 168, 8, 101]);

        // Een verlopen offer verdwijnt.
        assert_eq!(s.leases.len(), 1);
        expire(&mut s, 3 + OFFER_HOLD_MS + 1);
        assert!(s.leases.is_empty());
    }

    /// Wie een adres claimt zonder aanbod krijgt het kort; verlengt hij, dan de volle tijd.
    #[test]
    fn claim_without_offer_is_short_until_renewed() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        let claim = client_packet(DHCPREQUEST, [1; 6], Ipv4Addr::new(192, 168, 8, 100), &[]);
        let req = Packet::parse(&claim).unwrap();
        let mut lease = || {
            let (kind, ack) = handle(&req, &pool, &mut s, 0).unwrap();
            assert_eq!(kind, DHCPACK);
            opt_of(&ack, OPT_LEASE_TIME).unwrap()
        };
        assert_eq!(lease(), UNKNOWN_LEASE_SECS.to_be_bytes());
        assert_eq!(lease(), 3600u32.to_be_bytes());
    }

    #[test]
    fn inform_gets_ack_without_address() {
        let pool = Pool::parse(&example()).unwrap();
        let mut s = Shared::default();
        let inf = client_packet(DHCPINFORM, [5; 6], Ipv4Addr::new(192, 168, 8, 77), &[]);
        let req = Packet::parse(&inf).unwrap();
        let (t, ack) = handle(&req, &pool, &mut s, 0).unwrap();
        assert_eq!(t, DHCPACK);
        assert_eq!(&ack[16..20], &[0, 0, 0, 0], "geen yiaddr");
        assert_eq!(&ack[12..16], &[192, 168, 8, 77], "ciaddr terug");
        assert!(opt_of(&ack, OPT_LEASE_TIME).is_none());
        assert!(opt_of(&ack, OPT_ROUTER).is_some());
        assert!(s.leases.is_empty());
        let from: SocketAddr = "192.168.8.77:68".parse().unwrap();
        assert_eq!(reply_dest(&req, DHCPACK, from), from);
    }
}
