//! De serverdraad: luisteren op poort 67 en antwoorden.

use super::leases::{handle, Shared};
use super::packet::{reply_dest, Packet, DHCPREQUEST, SERVER_PORT};
use super::pool::Pool;
use super::rival::Watch;
use super::{running_status, DhcpStatus};
use crate::network::hotspot::HotspotInfo;
use crate::util::now_ms;
use socket2::{Domain, Protocol, Socket, Type};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Read-timeout van de socket: bepaalt hoe snel een stop-verzoek doorkomt.
const RECV_TIMEOUT: Duration = Duration::from_millis(300);
/// Wachttijd tussen bind-pogingen zolang de adapter nog geen link/IP heeft.
const REBIND_WAIT: Duration = Duration::from_millis(1000);

/// Alles wat de serverdraad nodig heeft.
pub struct Worker {
    /// Krijgt de stand bij elke verandering.
    pub tell: Box<dyn Fn(DhcpStatus) + Send>,
    /// De kaart waarop de server draait; staat in elke status voor het venster.
    pub adapter: String,
    pub pool: Pool,
    pub shared: Arc<Mutex<Shared>>,
    pub stop: Arc<AtomicBool>,
    pub hotspot: Option<HotspotInfo>,
    /// De gebruiker wil naast een andere DHCP-server draaien: daar niet meer naar kijken.
    pub beside_rival: bool,
    /// Voor de start is al gekeken of er een andere server is.
    pub checked: bool,
}

impl Worker {
    /// Draait tot `stop`, of tot er een andere DHCP-server is; dan komt het adres daarvan terug.
    /// Zolang de adapter geen link heeft lukt binden niet; dan elke seconde opnieuw.
    pub fn run(self) -> Option<Ipv4Addr> {
        let mut last_error: Option<String> = None;
        let mut checked = self.checked;
        while !self.stopping() {
            match self.open() {
                Ok((socket, mut watch)) => {
                    last_error = None;
                    // Na elke nieuwe verbinding kan er een ander netwerk aan de kabel hangen.
                    let rival = self.look(&mut watch, std::mem::take(&mut checked)).or_else(|| {
                        self.set_state(true, None);
                        self.serve(&socket, &mut watch)
                    });
                    if let Some(ip) = rival {
                        self.set_state(false, None);
                        return Some(ip);
                    }
                }
                Err(e) => {
                    if last_error.as_ref() != Some(&e) {
                        last_error = Some(e.clone());
                        self.set_state(false, Some(e));
                    }
                    self.wait_before_rebind();
                }
            }
        }
        if let Ok(mut s) = self.shared.lock() {
            s.listening = false;
        }
        None
    }

    /// De serverpoort, en de wacht die naar andere DHCP-servers kijkt. Geen wacht als de
    /// gebruiker dat goedvond, en op de eigen hotspot: dat netwerk is van ons alleen.
    fn open(&self) -> Result<(UdpSocket, Option<Watch>), String> {
        let socket = bind(self.pool.server)?;
        if self.beside_rival || self.hotspot.is_some() {
            return Ok((socket, None));
        }
        let watch = Watch::open(self.pool.server, Some(self.pool.server))?.ok_or_else(no_connection)?;
        Ok((socket, Some(watch)))
    }

    /// Kijk voor het eerste antwoord of er al een andere server is.
    fn look(&self, watch: &mut Option<Watch>, checked: bool) -> Option<Ipv4Addr> {
        let watch = watch.as_mut().filter(|_| !checked)?;
        self.set_state(false, None);
        watch.look(|| self.stopping())
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn set_state(&self, listening: bool, error: Option<String>) {
        if let Ok(mut s) = self.shared.lock() {
            s.listening = listening;
            s.error = error;
        }
        self.emit();
    }

    fn emit(&self) {
        (self.tell)(running_status(&self.pool, &self.shared, &self.adapter, self.hotspot.clone()));
    }

    /// In kleine stapjes, zodat een stop snel doorkomt.
    fn wait_before_rebind(&self) {
        let waited = Instant::now();
        while waited.elapsed() < REBIND_WAIT && !self.stopping() {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Beantwoord verzoeken tot `stop`, of tot de socket niet meer bruikbaar is (adapter weg,
    /// ander IP) en er opnieuw gebonden moet worden. Geeft het adres van een andere
    /// DHCP-server zodra die zich laat zien.
    fn serve(&self, socket: &UdpSocket, watch: &mut Option<Watch>) -> Option<Ipv4Addr> {
        let mut buf = [0u8; 1500];
        while !self.stopping() {
            if let Some(ip) = watch.as_mut().and_then(Watch::check) {
                return Some(ip);
            }
            match socket.recv_from(&mut buf) {
                // Onze eigen vraag of er een andere server is, komt hier ook langs.
                Ok((_, from)) if from.ip() == self.pool.server => {}
                Ok((n, from)) => {
                    let Some(req) = Packet::parse(&buf[..n]) else {
                        continue;
                    };
                    let chosen = req.server().filter(|_| req.msg_type == Some(DHCPREQUEST));
                    if let Some(ip) = chosen.filter(|ip| watch.as_ref().is_some_and(|w| w.is_other(*ip))) {
                        return Some(ip);
                    }
                    self.answer(socket, &req, from);
                }
                // Windows meldt een eerder ICMP "port unreachable" als ConnectionReset
                // op een UDP-socket; onschuldig, gewoon doorgaan.
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset) => {}
                Err(_) => return None,
            }
        }
        None
    }

    fn answer(&self, socket: &UdpSocket, req: &Packet, from: SocketAddr) {
        let reply = {
            let Ok(mut s) = self.shared.lock() else { return };
            handle(req, &self.pool, &mut s, now_ms())
        };
        if let Some((msg_type, bytes)) = reply {
            let _ = socket.send_to(&bytes, reply_dest(req, msg_type, from));
        }
        self.emit();
    }
}

fn no_connection() -> String {
    say!(
        "De netwerkkaart heeft nog geen verbinding. Controleer de kabel of WiFi; de server begint daarna vanzelf.",
        "The network card has no connection yet. Check the cable or WiFi; the server then starts by itself."
    )
}

fn bind(server: Ipv4Addr) -> Result<UdpSocket, String> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(crate::text::unexpected)?;
    socket
        .set_broadcast(true)
        .map_err(crate::text::unexpected)?;
    let addr: SocketAddr = SocketAddrV4::new(server, SERVER_PORT).into();
    // Bewust géén SO_REUSEADDR: als poort 67 bezet is (Hyper-V, ICS, andere DHCP-server)
    // willen we dat weten, niet er stil naast gaan zitten.
    socket.bind(&addr.into()).map_err(|e| match e.raw_os_error() {
        Some(10048) => say!(
            "Een ander programma op deze pc deelt al adressen uit, vaak de mobiele hotspot van Windows of Hyper-V. Zet dat uit; de server begint daarna vanzelf. (poort 67)",
            "Another program on this PC already gives out addresses, often the Windows mobile hotspot or Hyper-V. Switch it off; the server then starts by itself. (port 67)"
        ),
        Some(10049) => no_connection(),
        _ => crate::text::unexpected(e),
    })?;
    socket
        .set_read_timeout(Some(RECV_TIMEOUT))
        .map_err(crate::text::unexpected)?;
    Ok(socket.into())
}

/// De echte serverdraad met echte pakketten over poort 67 en 68, tussen adressen 127.0.0.x van
/// deze pc. Er gaat niets naar een netwerkkaart.
#[cfg(test)]
mod tests {
    use super::super::leases::LeaseState;
    use super::super::packet::testing::opt_of;
    use super::super::packet::*;
    use super::super::pool::DhcpConfig;
    use super::*;

    const SERVER: Ipv4Addr = Ipv4Addr::LOCALHOST;
    const FIRST: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
    const SECOND: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 3);

    /// Een apparaat dat luistert op het adres dat het straks krijgt.
    struct Device {
        socket: UdpSocket,
        mac: [u8; 6],
    }

    impl Device {
        fn plug_in(at: Ipv4Addr, nr: u8) -> Self {
            let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).unwrap();
            socket.set_reuse_address(true).unwrap();
            socket.set_broadcast(true).unwrap();
            socket.bind(&SocketAddr::from((at, CLIENT_PORT)).into()).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            Self { socket: socket.into(), mac: [0x44, 0x19, 0xB6, 1, 2, nr] }
        }

        fn send(&self, kind: u8, own: Ipv4Addr, options: &[(u8, &[u8])], to: Ipv4Addr) {
            let packet = client_packet(kind, self.mac, own, options);
            self.socket.send_to(&packet, (to, SERVER_PORT)).unwrap();
        }

        /// Het antwoord voor dit apparaat: soort, adres en leasetijd. `None` als het stil blijft.
        fn answer(&self) -> Option<(u8, Ipv4Addr, Option<Vec<u8>>)> {
            let mut buf = [0u8; 1500];
            loop {
                let (n, _) = self.socket.recv_from(&mut buf).ok()?;
                // Een rondroep voor een ander apparaat komt hier ook langs.
                let Some(reply) = Packet::parse_reply(&buf[..n]).filter(|_| buf[28..34] == self.mac) else {
                    continue;
                };
                let ip = Ipv4Addr::new(buf[16], buf[17], buf[18], buf[19]);
                return Some((reply.msg_type?, ip, opt_of(&buf[..n], OPT_LEASE_TIME)));
            }
        }

        /// Vraag een adres en neem het aan, zoals een camera die net stroom krijgt.
        fn get_address(&self) -> Ipv4Addr {
            self.send(DHCPDISCOVER, Ipv4Addr::UNSPECIFIED, &[], Ipv4Addr::BROADCAST);
            let (kind, ip, _) = self.answer().expect("geen aanbod");
            assert_eq!(kind, DHCPOFFER);
            let chosen: &[(u8, &[u8])] = &[(OPT_REQUESTED_IP, &ip.octets()), (OPT_SERVER_ID, &SERVER.octets())];
            self.send(DHCPREQUEST, Ipv4Addr::UNSPECIFIED, chosen, Ipv4Addr::BROADCAST);
            assert_eq!(self.answer(), Some((DHCPACK, ip, hour())));
            ip
        }
    }

    fn hour() -> Option<Vec<u8>> {
        Some(3600u32.to_be_bytes().to_vec())
    }

    fn wait_for(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_device_gets_renews_and_returns_its_address() {
        let pool = Pool::parse(&DhcpConfig {
            server_ip: SERVER.to_string(),
            subnet: "255.255.255.0".into(),
            pool_start: FIRST.to_string(),
            pool_size: 2,
            lease_secs: 3600,
        })
        .unwrap();
        let (shared, stop) = (Arc::new(Mutex::new(Shared::default())), Arc::new(AtomicBool::new(false)));
        let worker = Worker {
            tell: Box::new(|_| {}),
            adapter: "proef".into(),
            pool,
            shared: Arc::clone(&shared),
            stop: Arc::clone(&stop),
            hotspot: None,
            beside_rival: true,
            checked: true,
        };
        let server = std::thread::spawn(move || worker.run());
        wait_for("de server luistert niet; is poort 67 bezet?", || shared.lock().unwrap().listening);

        let (camera, recorder) = (Device::plug_in(FIRST, 1), Device::plug_in(SECOND, 2));
        assert_eq!(camera.get_address(), FIRST);
        assert_eq!(recorder.get_address(), SECOND);

        // Verlengen gaat rechtstreeks naar de server, vanaf het gekregen adres.
        let expires = || shared.lock().unwrap().leases.iter().find(|l| l.ip == FIRST.to_string()).unwrap().expires_ms;
        let before = expires();
        std::thread::sleep(Duration::from_millis(50));
        camera.send(DHCPREQUEST, FIRST, &[], SERVER);
        assert_eq!(camera.answer(), Some((DHCPACK, FIRST, hour())));
        assert!(expires() > before);

        // Teruggeven: het adres gaat naar het volgende apparaat.
        recorder.send(DHCPRELEASE, SECOND, &[(OPT_SERVER_ID, &SERVER.octets())], SERVER);
        wait_for("het adres kwam niet vrij", || shared.lock().unwrap().leases.len() == 1);
        drop(recorder);
        let newcomer = Device::plug_in(SECOND, 3);
        assert_eq!(newcomer.get_address(), SECOND);
        assert!(shared.lock().unwrap().leases.iter().all(|l| l.state == LeaseState::Bound));

        // Na het stoppen krijgt niemand meer antwoord en is de poort weer vrij.
        stop.store(true, Ordering::SeqCst);
        assert_eq!(server.join().unwrap(), None);
        camera.send(DHCPREQUEST, FIRST, &[], SERVER);
        assert_eq!(camera.answer(), None);
        assert!(bind(SERVER).is_ok());
    }
}
