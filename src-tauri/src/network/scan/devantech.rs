//! Devantech (Robot Electronics) ethernet-relaiskaarten, zoals de ETH002 en ETH002-B.
//!
//! Twee routes, beide uit de handleiding en de voorbeeldcode van Devantech:
//!
//! - **TCP 17494, commando 0x10 "Get Module Info":** het bord geeft drie bytes terug,
//!   module-ID (18 = ETH002), hardware- en firmwareversie. Een pure leesopdracht: het
//!   TCP-wachtwoord van het bord beschermt alleen het schakelen van de relais. Werkt ook
//!   door een router heen.
//! - **UDP-broadcast op 30303** met de tekst "Discovery: Who is out there?". Het bord
//!   antwoordt ook als het in een ander subnet staat, zoals op het noodadres 192.168.0.200
//!   dat het neemt zonder DHCP-server. Zo'n bord vindt de ARP-sweep nooit.

use super::{probe, rank, DeviceInfo};
use socket2::{Domain, Protocol, Socket, Type};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

pub const BRAND: &str = "Devantech";
/// Standaardpoort voor de TCP-commando's (op het bord aan te passen).
const TCP_PORT: u16 = 17494;
const GET_MODULE_INFO: u8 = 0x10;
const DISCOVERY_PORT: u16 = 30303;
const DISCOVERY_MSG: &[u8] = b"Discovery: Who is out there?";
/// De broadcast gaat drie keer, een UDP-pakket kan zoekraken.
const DISCOVERY_REPEAT: Duration = Duration::from_millis(800);

/// Lees module-info via TCP. Geeft `(type, detail)`, bv. `("ETH002", "Relaiskaart,
/// hardware 2, firmware 5")`, of `None` als er geen Devantech-bord op 17494 zit.
pub fn fingerprint(src: Ipv4Addr, ip: &str) -> Option<(String, String)> {
    let mut stream = probe::connect(src, ip, TCP_PORT, Duration::from_millis(400))?;
    stream.set_read_timeout(Some(Duration::from_millis(1000))).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(500))).ok()?;
    stream.write_all(&[GET_MODULE_INFO]).ok()?;
    let mut buf = [0u8; 3];
    stream.read_exact(&mut buf).ok()?;
    Some(describe(buf))
}

/// Module-ID naar typenaam. Alleen de ID's die in een handleiding staan; een onbekend
/// ID tonen we als nummer, zodat het bord toch als Devantech herkenbaar is.
fn describe([id, hw, fw]: [u8; 3]) -> (String, String) {
    let model = match id {
        18 => "ETH002".to_string(),
        _ => format!("module {id}"),
    };
    (model, format!("Relaiskaart, hardware {hw}, firmware {fw}"))
}

/// Stuur de discovery-broadcast via adapter `iface` en meld elk bord dat antwoordt.
/// `in_range` zegt of een adres in het scanbereik valt; een bord daarbuiten krijgt een
/// regel dat de pc eerst in hetzelfde subnet moet. Een bezette poort 30303 slaan we
/// stil over: de TCP-route vindt het bord in het scanbereik dan alsnog.
pub fn discover<F, R>(iface: Ipv4Addr, listen: Duration, in_range: R, on_device: F)
where
    F: Fn(DeviceInfo),
    R: Fn(Ipv4Addr) -> bool,
{
    let Ok(socket) = bind_socket(iface) else {
        return;
    };
    let dest: SocketAddr = SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT).into();
    let _ = socket.set_read_timeout(Some(Duration::from_millis(300)));
    let deadline = Instant::now() + listen;
    let mut next_send = Instant::now();
    let mut seen: Vec<Ipv4Addr> = Vec::new();
    let mut buf = [0u8; 1024];

    while Instant::now() < deadline {
        if Instant::now() >= next_send {
            let _ = socket.send_to(DISCOVERY_MSG, dest);
            next_send += DISCOVERY_REPEAT;
        }
        let Ok((n, SocketAddr::V4(from))) = socket.recv_from(&mut buf) else {
            continue;
        };
        let ip = *from.ip();
        if ip == iface || seen.contains(&ip) {
            continue;
        }
        if let Some(name) = parse_discovery(&buf[..n]) {
            seen.push(ip);
            on_device(discovered(ip, name, in_range(ip)));
        }
    }
}

/// Bind op `iface:30303`: Devantech antwoordt op de poort waar de vraag vandaan kwam, en
/// via het adapter-IP gaat de broadcast over de gekozen netwerkkaart.
fn bind_socket(iface: Ipv4Addr) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_broadcast(true)?;
    socket.bind(&SocketAddr::from(SocketAddrV4::new(iface, DISCOVERY_PORT)).into())?;
    Ok(socket.into())
}

/// Herken een Devantech-antwoord en geef de naam die het bord meestuurt. Twee vormen,
/// zoals de voorbeeldcode van Devantech ze leest:
/// - tekst die met de typenaam begint ("ETH002 ...", regels gescheiden door CR LF);
/// - regels met een typebyte vooraan: 4 = hostnaam, 5 = IP-adres (4 bytes).
///
/// Onze eigen vraag (die we via de broadcast terugkrijgen) en antwoorden van andere
/// apparaten die op 30303 luisteren, vallen af.
fn parse_discovery(data: &[u8]) -> Option<String> {
    if data == DISCOVERY_MSG {
        return None;
    }
    let lines = data.split(|&b| b == b'\n');
    if data.starts_with(b"ETH") || data.starts_with(b"WIFI") {
        let first = lines.into_iter().next()?;
        return Some(String::from_utf8_lossy(first).trim().to_string());
    }
    lines
        .filter(|l| l.first() == Some(&4))
        .map(|l| String::from_utf8_lossy(&l[1..]).trim().to_string())
        .find(|name| !name.is_empty())
}

fn discovered(ip: Ipv4Addr, name: String, in_range: bool) -> DeviceInfo {
    let detail = if in_range {
        format!("Relaiskaart \"{name}\"")
    } else {
        format!("Relaiskaart \"{name}\", ander subnet: zet de pc in hetzelfde subnet om het bord te openen")
    };
    DeviceInfo {
        ip: ip.to_string(),
        brand: Some(BRAND.to_string()),
        model: None,
        rank: rank::SADP,
        is_camera: false,
        detail: Some(detail),
        web_url: in_range.then(|| format!("http://{ip}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_id_18_is_an_eth002() {
        assert_eq!(
            describe([18, 2, 5]),
            ("ETH002".to_string(), "Relaiskaart, hardware 2, firmware 5".to_string())
        );
        assert_eq!(describe([99, 1, 1]).0, "module 99");
    }

    /// Een nagebootst bord op localhost: leest het commando en antwoordt zoals een ETH002.
    #[test]
    fn reads_module_info_over_tcp() {
        let lo = Ipv4Addr::LOCALHOST;
        let Ok(listener) = std::net::TcpListener::bind((lo, TCP_PORT)) else {
            return; // poort bezet op deze pc: niets te testen
        };
        let board = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut cmd = [0u8; 1];
            s.read_exact(&mut cmd).unwrap();
            assert_eq!(cmd[0], GET_MODULE_INFO);
            s.write_all(&[18, 2, 5]).unwrap();
        });
        let found = fingerprint(lo, "127.0.0.1");
        board.join().unwrap();
        assert_eq!(found.map(|f| f.0).as_deref(), Some("ETH002"));
    }

    #[test]
    fn ignores_our_own_discovery_echo() {
        assert_eq!(parse_discovery(DISCOVERY_MSG), None);
        assert_eq!(parse_discovery(b"MCHPBOARD\r\n00-04-A3-01-02-03\r\n"), None);
    }

    #[test]
    fn reads_both_reply_forms() {
        assert_eq!(parse_discovery(b"ETH002\r\n00-04-A3-01-02-03\r\n").as_deref(), Some("ETH002"));
        let tagged = [&[4u8][..], b"Kast-relais   \r\n", &[5, 192, 168, 0, 200, b'\n']].concat();
        assert_eq!(parse_discovery(&tagged).as_deref(), Some("Kast-relais"));
    }

    #[test]
    fn board_outside_the_range_has_no_link() {
        let dev = discovered(Ipv4Addr::new(192, 168, 0, 200), "ETH002".into(), false);
        assert!(dev.web_url.is_none());
        assert!(dev.detail.unwrap().contains("ander subnet"));
    }

    /// Live: `T8_SCAN_IP=192.168.62.225 T8_ETH_IP=192.168.62.50 cargo test --lib devantech_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn devantech_live() {
        let iface: Ipv4Addr = std::env::var("T8_SCAN_IP").expect("T8_SCAN_IP").parse().unwrap();
        if let Ok(ip) = std::env::var("T8_ETH_IP") {
            println!("TCP: {:?}", fingerprint(iface, &ip));
        }
        discover(iface, Duration::from_secs(3), |_| true, |d| println!("UDP: {d:?}"));
    }
}
