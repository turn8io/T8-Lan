//! Het DHCP-pakket zelf: lezen, antwoord opbouwen en waar dat heen moet.

use super::pool::Pool;
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

pub const SERVER_PORT: u16 = 67;
pub const CLIENT_PORT: u16 = 68;
const MAGIC_COOKIE: [u8; 4] = [99, 130, 83, 99];
/// Minimale BOOTP-pakketlengte; oudere clients negeren kortere antwoorden.
pub const MIN_PACKET: usize = 300;

pub const DHCPDISCOVER: u8 = 1;
pub const DHCPOFFER: u8 = 2;
pub const DHCPREQUEST: u8 = 3;
pub const DHCPDECLINE: u8 = 4;
pub const DHCPACK: u8 = 5;
pub const DHCPNAK: u8 = 6;
pub const DHCPRELEASE: u8 = 7;
pub const DHCPINFORM: u8 = 8;

pub const OPT_SUBNET_MASK: u8 = 1;
pub const OPT_ROUTER: u8 = 3;
pub const OPT_DNS: u8 = 6;
pub const OPT_HOSTNAME: u8 = 12;
pub const OPT_BROADCAST: u8 = 28;
pub const OPT_REQUESTED_IP: u8 = 50;
pub const OPT_LEASE_TIME: u8 = 51;
pub const OPT_MSG_TYPE: u8 = 53;
pub const OPT_SERVER_ID: u8 = 54;
pub const OPT_RENEWAL_T1: u8 = 58;
pub const OPT_REBINDING_T2: u8 = 59;
pub const OPT_VENDOR_CLASS: u8 = 60;
pub const OPT_END: u8 = 255;
pub const OPT_PAD: u8 = 0;

/// Een DHCP-pakket: een verzoek van een client, of het antwoord van een server.
pub struct Packet<'a> {
    htype: u8,
    hlen: u8,
    /// Het volgnummer: een antwoord draagt dat van de vraag.
    pub xid: [u8; 4],
    flags: [u8; 2],
    pub ciaddr: Ipv4Addr,
    giaddr: Ipv4Addr,
    chaddr: [u8; 16],
    pub msg_type: Option<u8>,
    options: HashMap<u8, &'a [u8]>,
}

impl<'a> Packet<'a> {
    /// Lees een verzoek van een client.
    pub fn parse(buf: &'a [u8]) -> Option<Self> {
        Self::read(buf, 1)
    }

    /// Lees het antwoord van een server.
    pub fn parse_reply(buf: &'a [u8]) -> Option<Self> {
        Self::read(buf, 2)
    }

    fn read(buf: &'a [u8], op: u8) -> Option<Self> {
        if buf.len() < 240 || buf[0] != op || buf[236..240] != MAGIC_COOKIE {
            return None;
        }
        let mut options = HashMap::new();
        let mut i = 240;
        while i < buf.len() {
            let code = buf[i];
            if code == OPT_END {
                break;
            }
            if code == OPT_PAD {
                i += 1;
                continue;
            }
            let len = *buf.get(i + 1)? as usize;
            let data = buf.get(i + 2..i + 2 + len)?;
            // Eerste voorkomen wint (RFC 3396-concatenatie is hier niet nodig).
            options.entry(code).or_insert(data);
            i += 2 + len;
        }
        let msg_type = options.get(&OPT_MSG_TYPE).and_then(|v| v.first().copied());
        let mut chaddr = [0u8; 16];
        chaddr.copy_from_slice(&buf[28..44]);
        Some(Self {
            htype: buf[1],
            hlen: buf[2],
            xid: [buf[4], buf[5], buf[6], buf[7]],
            flags: [buf[10], buf[11]],
            ciaddr: Ipv4Addr::new(buf[12], buf[13], buf[14], buf[15]),
            giaddr: Ipv4Addr::new(buf[24], buf[25], buf[26], buf[27]),
            chaddr,
            msg_type,
            options,
        })
    }

    pub fn mac(&self) -> String {
        let len = (self.hlen as usize).clamp(1, 16);
        crate::util::mac_text(&self.chaddr[..len])
    }

    pub fn opt_ipv4(&self, code: u8) -> Option<Ipv4Addr> {
        self.options
            .get(&code)
            .filter(|v| v.len() == 4)
            .map(|v| Ipv4Addr::new(v[0], v[1], v[2], v[3]))
    }

    /// De DHCP-server waar dit pakket over gaat: wie antwoordt, of wie de client koos.
    pub fn server(&self) -> Option<Ipv4Addr> {
        self.opt_ipv4(OPT_SERVER_ID)
    }

    pub fn opt_string(&self, code: u8) -> Option<String> {
        self.options.get(&code).and_then(|v| {
            let s = String::from_utf8_lossy(v).trim_matches(char::from(0)).trim().to_string();
            (!s.is_empty()).then_some(s)
        })
    }
}

/// Bouw een client-pakket met gegeven berichttype en opties.
pub fn client_packet(msg_type: u8, mac: [u8; 6], ciaddr: Ipv4Addr, opts: &[(u8, &[u8])]) -> Vec<u8> {
    let mut p = vec![0u8; 240];
    p[0] = 1;
    p[1] = 1;
    p[2] = 6;
    p[4..8].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    p[12..16].copy_from_slice(&ciaddr.octets());
    p[28..34].copy_from_slice(&mac);
    p[236..240].copy_from_slice(&MAGIC_COOKIE);
    push_opt(&mut p, OPT_MSG_TYPE, &[msg_type]);
    for (code, data) in opts {
        push_opt(&mut p, *code, data);
    }
    p.push(OPT_END);
    p
}

/// Het antwoord op `req`; `yiaddr` is het adres dat de client krijgt.
pub fn build_reply(req: &Packet, pool: &Pool, msg_type: u8, yiaddr: Option<Ipv4Addr>) -> Vec<u8> {
    let mut p = Vec::with_capacity(MIN_PACKET + 64);
    p.push(2); // BOOTREPLY
    p.push(req.htype);
    p.push(req.hlen);
    p.push(0); // hops
    p.extend_from_slice(&req.xid);
    p.extend_from_slice(&[0, 0]); // secs
    p.extend_from_slice(&req.flags);
    // ciaddr: alleen terugzetten bij een INFORM/renew-ACK (client heeft dan al een IP).
    let ciaddr = if msg_type == DHCPACK && yiaddr.is_none() || msg_type == DHCPACK && !req.ciaddr.is_unspecified() {
        req.ciaddr
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    p.extend_from_slice(&ciaddr.octets());
    p.extend_from_slice(&yiaddr.unwrap_or(Ipv4Addr::UNSPECIFIED).octets());
    p.extend_from_slice(&pool.server.octets()); // siaddr
    p.extend_from_slice(&req.giaddr.octets());
    p.extend_from_slice(&req.chaddr);
    p.extend_from_slice(&[0u8; 64]); // sname
    p.extend_from_slice(&[0u8; 128]); // file
    p.extend_from_slice(&MAGIC_COOKIE);

    push_opt(&mut p, OPT_MSG_TYPE, &[msg_type]);
    push_opt(&mut p, OPT_SERVER_ID, &pool.server.octets());
    if msg_type != DHCPNAK {
        if yiaddr.is_some() {
            let lease = pool.lease_secs;
            push_opt(&mut p, OPT_LEASE_TIME, &lease.to_be_bytes());
            push_opt(&mut p, OPT_RENEWAL_T1, &(lease / 2).to_be_bytes());
            push_opt(&mut p, OPT_REBINDING_T2, &(lease / 8 * 7).to_be_bytes());
        }
        push_opt(&mut p, OPT_SUBNET_MASK, &pool.mask.octets());
        push_opt(&mut p, OPT_ROUTER, &pool.server.octets());
        let server = pool.server.octets();
        let dns: Vec<u8> = pool.dns.iter().flatten().flat_map(|d| d.octets()).collect();
        push_opt(&mut p, OPT_DNS, if dns.is_empty() { &server[..] } else { &dns[..] });
        push_opt(&mut p, OPT_BROADCAST, &pool.broadcast().octets());
    }
    p.push(OPT_END);
    if p.len() < MIN_PACKET {
        p.resize(MIN_PACKET, 0);
    }
    p
}

fn push_opt(p: &mut Vec<u8>, code: u8, data: &[u8]) {
    p.push(code);
    p.push(data.len() as u8);
    p.extend_from_slice(data);
}

/// Bestemming van een antwoord (RFC 2131 §4.1): via relay → giaddr:67; NAK altijd
/// broadcast; client met bekend IP (renew) → unicast; anders broadcast op :68.
pub fn reply_dest(req: &Packet, msg_type: u8, from: SocketAddr) -> SocketAddr {
    if !req.giaddr.is_unspecified() {
        return SocketAddrV4::new(req.giaddr, SERVER_PORT).into();
    }
    if msg_type == DHCPNAK {
        return SocketAddrV4::new(Ipv4Addr::BROADCAST, CLIENT_PORT).into();
    }
    if !req.ciaddr.is_unspecified() {
        return SocketAddrV4::new(req.ciaddr, CLIENT_PORT).into();
    }
    // Een INFORM komt unicast van een client die al een IP heeft: antwoord daarheen.
    if req.msg_type == Some(DHCPINFORM) {
        if let SocketAddr::V4(v4) = from {
            if !v4.ip().is_unspecified() {
                return SocketAddrV4::new(*v4.ip(), CLIENT_PORT).into();
            }
        }
    }
    SocketAddrV4::new(Ipv4Addr::BROADCAST, CLIENT_PORT).into()
}

/// Pakketten maken en nakijken, voor de proeven.
#[cfg(test)]
pub mod testing {
    use super::*;

    pub fn opt_of(reply: &[u8], code: u8) -> Option<Vec<u8>> {
        let pk = Packet::parse_reply(reply)?;
        pk.options.get(&code).map(|v| v.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::super::pool::example;
    use super::testing::*;
    use super::*;

    /// Zonder DNS-voorkeur is de DNS het server-IP; met voorkeur de echte servers, want de
    /// pc draait zelf geen DNS en internet-delen moet ook voor al verbonden clients werken.
    #[test]
    fn dns_option_is_server_or_shared_servers() {
        let buf = client_packet(DHCPDISCOVER, [1, 2, 3, 4, 5, 6], Ipv4Addr::UNSPECIFIED, &[]);
        let req = Packet::parse(&buf).unwrap();
        let mut pool = Pool::parse(&example()).unwrap();
        let ip = Some(Ipv4Addr::new(192, 168, 8, 100));
        let offer = build_reply(&req, &pool, DHCPOFFER, ip);
        assert_eq!(opt_of(&offer, OPT_DNS).unwrap(), vec![192, 168, 8, 8]);
        pool.dns = [Some(Ipv4Addr::new(1, 1, 1, 1)), Some(Ipv4Addr::new(1, 0, 0, 1))];
        let offer = build_reply(&req, &pool, DHCPOFFER, ip);
        assert_eq!(opt_of(&offer, OPT_DNS).unwrap(), vec![1, 1, 1, 1, 1, 0, 0, 1]);
    }

    #[test]
    fn reply_destinations_follow_rfc() {
        let any: SocketAddr = "0.0.0.0:68".parse().unwrap();
        let d = client_packet(DHCPDISCOVER, [1; 6], Ipv4Addr::UNSPECIFIED, &[]);
        let req = Packet::parse(&d).unwrap();
        assert_eq!(reply_dest(&req, DHCPOFFER, any), "255.255.255.255:68".parse().unwrap());
        let r = client_packet(DHCPREQUEST, [1; 6], Ipv4Addr::new(192, 168, 8, 100), &[]);
        let req = Packet::parse(&r).unwrap();
        assert_eq!(reply_dest(&req, DHCPACK, any), "192.168.8.100:68".parse().unwrap());
        assert_eq!(reply_dest(&req, DHCPNAK, any), "255.255.255.255:68".parse().unwrap());
    }

    #[test]
    fn ignores_garbage_and_bootreply() {
        assert!(Packet::parse(&[0u8; 100]).is_none());
        let mut p = client_packet(DHCPDISCOVER, [1; 6], Ipv4Addr::UNSPECIFIED, &[]);
        p[0] = 2;
        assert!(Packet::parse(&p).is_none());
        p[0] = 1;
        p[236] = 0;
        assert!(Packet::parse(&p).is_none());
    }
}
