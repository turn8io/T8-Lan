//! Deelt er op deze kaart al iemand anders adressen uit?
//!
//! Twee DHCP-servers op een netwerk leggen het plat. Daarom vragen we zelf om een adres, zoals
//! elk apparaat doet: voor het starten en zolang de server draait. Wie antwoordt, is een
//! andere server, meestal de router. We nemen het aangeboden adres nooit aan.

use super::packet::{client_packet, Packet, CLIENT_PORT, DHCPDISCOVER, SERVER_PORT};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::hash_map::RandomState;
use std::collections::VecDeque;
use std::hash::{BuildHasher, Hasher};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

const ASK_EVERY: Duration = Duration::from_secs(2);
/// Na de eerste minuut rustiger, zodat bewaking op een klantnetwerk er niet op aanslaat.
const ASK_LATER: Duration = Duration::from_secs(10);
const SETTLED: Duration = Duration::from_secs(60);
/// Zoveel vragen terug telt een antwoord nog mee; een trage router antwoordt op een eerdere.
const OPEN_QUESTIONS: usize = 4;
/// Veel routers proberen een adres eerst drie seconden uit voor ze het aanbieden.
const LOOK: Duration = Duration::from_secs(5);
/// Een eigen, nergens uitgegeven MAC-adres, zodat de router geen echt apparaat verwart.
const MAC: [u8; 6] = [0x02, 0x54, 0x38, 0x4C, 0x41, 0x4E];

pub struct Watch {
    socket: UdpSocket,
    servers: SocketAddrV4,
    /// Het adres van onze eigen server, als die al draait.
    own: Option<Ipv4Addr>,
    since: Instant,
    next_question: Instant,
    /// De volgnummers van de laatste vragen. Een antwoord zonder zo'n nummer telt niet.
    asked: VecDeque<[u8; 4]>,
}

impl Watch {
    /// Luister op de kaart met adres `card`. `None`: de kaart heeft (nog) geen verbinding, dus
    /// er is ook niemand om te vragen.
    pub fn open(card: Ipv4Addr, own: Option<Ipv4Addr>) -> Result<Option<Self>, String> {
        let servers = SocketAddrV4::new(Ipv4Addr::BROADCAST, SERVER_PORT);
        match Self::open_at(SocketAddrV4::new(card, CLIENT_PORT), servers, own) {
            Ok(watch) => Ok(Some(watch)),
            Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable => Ok(None),
            Err(e) => Err(say!(
                "T8-Lan kan niet nagaan of er al een DHCP-server is en start daarom niet. Sluit andere netwerkprogramma's en probeer het opnieuw. ({e})",
                "T8-Lan cannot check whether there already is a DHCP server, so it does not start. Close other network programs and try again. ({e})"
            )),
        }
    }

    fn open_at(card: SocketAddrV4, servers: SocketAddrV4, own: Option<Ipv4Addr>) -> std::io::Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        // Windows luistert zelf ook op deze poort, voor zijn eigen adres.
        socket.set_reuse_address(true)?;
        socket.set_broadcast(true)?;
        socket.bind(&SocketAddr::from(card).into())?;
        socket.set_nonblocking(true)?;
        let now = Instant::now();
        Ok(Self { socket: socket.into(), servers, own, since: now, next_question: now, asked: VecDeque::new() })
    }

    /// Vraag als het weer tijd is en lees wat er binnenkwam. Wacht nergens op.
    pub fn check(&mut self) -> Option<Ipv4Addr> {
        let now = Instant::now();
        if now >= self.next_question {
            self.next_question = now + pause(now - self.since);
            let number = (RandomState::new().build_hasher().finish() as u32).to_be_bytes();
            if self.asked.len() == OPEN_QUESTIONS {
                self.asked.pop_front();
            }
            self.asked.push_back(number);
            let _ = self.socket.send_to(&question(number), self.servers);
        }
        let mut buf = [0u8; 1500];
        // Hooguit een handvol per keer, zodat een stortvloed de server niet ophoudt.
        for _ in 0..32 {
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) => {
                    let reply = Packet::parse_reply(&buf[..n]).filter(|p| self.asked.contains(&p.xid));
                    if let Some(ip) = reply.and_then(|p| p.server()).filter(|ip| self.is_other(*ip)) {
                        return Some(seen_at(from).unwrap_or(ip));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                // De melding van een adres dat niet luistert; er kan nog meer liggen.
                Err(_) => {}
            }
        }
        None
    }

    /// Kijk zo lang als een trage router nodig heeft, of tot `stop`.
    pub fn look(&mut self, stop: impl Fn() -> bool) -> Option<Ipv4Addr> {
        let deadline = Instant::now() + LOOK;
        while Instant::now() < deadline && !stop() {
            if let Some(ip) = self.check() {
                return Some(ip);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    pub fn is_other(&self, ip: Ipv4Addr) -> bool {
        self.own != Some(ip)
    }
}

/// Waar het antwoord echt vandaan kwam; wat het pakket zelf zegt, kan verzonnen zijn. Een
/// adres buiten ons eigen netwerk telt ook: draaien wij op 192.168.8.8, dan zit een router die
/// erbij komt meestal in een ander netwerk.
fn seen_at(from: SocketAddr) -> Option<Ipv4Addr> {
    match from.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn pause(watching: Duration) -> Duration {
    if watching < SETTLED { ASK_EVERY } else { ASK_LATER }
}

/// "Wie heeft er een adres voor mij?", met het verzoek om aan iedereen te antwoorden.
fn question(number: [u8; 4]) -> Vec<u8> {
    let mut packet = client_packet(DHCPDISCOVER, MAC, Ipv4Addr::UNSPECIFIED, &[]);
    packet[4..8].copy_from_slice(&number);
    packet[10] = 0x80;
    packet.resize(super::packet::MIN_PACKET, 0);
    packet
}

#[cfg(test)]
mod tests {
    use super::super::packet::{build_reply, DHCPNAK, DHCPOFFER};
    use super::super::pool::{example, Pool};
    use super::*;

    const ROUTER: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
    /// Hier komt elk antwoord echt vandaan, wat het pakket ook zegt.
    const SENDER: Ipv4Addr = Ipv4Addr::LOCALHOST;
    const OWN: Ipv4Addr = Ipv4Addr::new(192, 168, 8, 8);

    /// Een nagebootst netwerk op 127.0.0.1: `answers` zegt per vraag wie er na hoeveel tijd
    /// antwoordt. Er gaat niets naar een echte kaart.
    fn network(own: Option<Ipv4Addr>, answers: &'static [(Ipv4Addr, u64)], kind: u8) -> Watch {
        let router = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(at) = router.local_addr().unwrap() else { unreachable!() };
        std::thread::spawn(move || {
            let mut buf = [0u8; 1500];
            router.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            while let Ok((n, from)) = router.recv_from(&mut buf) {
                let ask = Packet::parse(&buf[..n]).unwrap();
                let _ = router.send_to(b"rommel", from);
                let _ = router.send_to(&buf[..n], from);
                // Een antwoord dat niet bij onze vraag hoort, telt niet.
                let mut stray = build_reply(&ask, &Pool::parse(&example()).unwrap(), kind, None);
                stray[4] ^= 0xFF;
                stray[245..249].copy_from_slice(&[10, 0, 0, 66]);
                let _ = router.send_to(&stray, from);
                for (server, after) in answers {
                    std::thread::sleep(Duration::from_millis(*after));
                    let mut pool = Pool::parse(&example()).unwrap();
                    pool.server = *server;
                    let _ = router.send_to(&build_reply(&ask, &pool, kind, None), from);
                }
            }
        });
        Watch::open_at("127.0.0.1:0".parse().unwrap(), at, own).unwrap()
    }

    fn look(mut watch: Watch) -> Option<Ipv4Addr> {
        watch.look(|| false)
    }

    #[test]
    fn a_router_is_found_also_when_it_refuses_or_is_slow() {
        assert_eq!(look(network(None, &[(ROUTER, 0)], DHCPOFFER)), Some(SENDER));
        assert_eq!(look(network(None, &[(ROUTER, 0)], DHCPNAK)), Some(SENDER));
        assert_eq!(look(network(None, &[(ROUTER, 3200)], DHCPOFFER)), Some(SENDER));
    }

    #[test]
    fn an_empty_network_is_free() {
        assert_eq!(look(network(None, &[], DHCPOFFER)), None);
    }

    #[test]
    fn our_own_server_is_no_other() {
        assert_eq!(look(network(Some(OWN), &[(OWN, 0)], DHCPOFFER)), None);
        assert_eq!(look(network(Some(OWN), &[(OWN, 0), (ROUTER, 0)], DHCPOFFER)), Some(SENDER));
    }

    #[test]
    fn it_asks_less_often_after_a_minute() {
        assert_eq!(pause(Duration::from_secs(59)), ASK_EVERY);
        assert_eq!(pause(SETTLED), ASK_LATER);
    }

    #[test]
    fn a_stop_does_not_wait_for_the_whole_look() {
        let start = Instant::now();
        assert_eq!(network(None, &[], DHCPOFFER).look(|| true), None);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_card_without_connection_is_not_an_error() {
        // TEST-NET: dit adres staat op geen enkele kaart.
        assert!(Watch::open(Ipv4Addr::new(192, 0, 2, 1), None).unwrap().is_none());
    }
}
