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

use super::{listen, probe, rank, DeviceInfo};
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Duration;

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
    let (connect, read) = (Duration::from_millis(400), Duration::from_millis(1000));
    let mut stream = probe::ask(src, ip, TCP_PORT, connect, read, &[GET_MODULE_INFO])?;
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
    (model, say!("Relaiskaart, hardware {hw}, firmware {fw}", "Relay board, hardware {hw}, firmware {fw}"))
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
    let ask = || {
        let _ = socket.send_to(DISCOVERY_MSG, SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT));
        DISCOVERY_REPEAT
    };
    let read = |data: &[u8], from: Ipv4Addr| {
        let name = parse_discovery(data).filter(|_| from != iface)?;
        Some((from.to_string(), discovered(from, name, in_range(from))))
    };
    listen::ask_and_listen(&socket, listen, ask, read, on_device);
}

/// Bind op `iface:30303`: Devantech antwoordt op de poort waar de vraag vandaan kwam, en
/// via het adapter-IP gaat de broadcast over de gekozen netwerkkaart.
fn bind_socket(iface: Ipv4Addr) -> std::io::Result<UdpSocket> {
    let addr = SocketAddrV4::new(iface, DISCOVERY_PORT);
    let socket = listen::bind(addr, true, Duration::from_millis(300))?;
    socket.set_broadcast(true)?;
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
        say!("Relaiskaart \"{name}\"", "Relay board \"{name}\"")
    } else {
        say!(
            "Relaiskaart \"{name}\", ander subnet: zet de pc in hetzelfde subnet om het bord te openen",
            "Relay board \"{name}\", other subnet: put the PC in the same subnet to open the board"
        )
    };
    DeviceInfo {
        ip: ip.to_string(),
        brand: Some(BRAND.to_string()),
        model: None,
        rank: rank::ANSWERED,
        is_camera: false,
        detail: Some(detail),
        web_url: in_range.then(|| format!("http://{ip}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::in_language;
    use std::io::Write;

    #[test]
    fn module_id_18_is_an_eth002() {
        for (lang, detail) in [
            ("nl", "Relaiskaart, hardware 2, firmware 5"),
            ("en", "Relay board, hardware 2, firmware 5"),
        ] {
            let found = in_language(lang, || describe([18, 2, 5]));
            assert_eq!(found, ("ETH002".to_string(), detail.to_string()));
        }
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

    /// Wat een apparaat ook stuurt, het programma mag er nooit op stoppen.
    #[test]
    fn broken_answers_never_stop_the_program() {
        for broken in crate::util::mangled(b"ETH002 Kast\r\n\x04Kast-relais\r\n\x05\xc0\xa8\x00\xc8\n") {
            let _ = parse_discovery(&broken);
            let _ = parse_discovery(broken.get(13..).unwrap_or_default());
        }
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
        for (lang, reason) in [("nl", "ander subnet"), ("en", "other subnet")] {
            let board = || discovered(Ipv4Addr::new(192, 168, 0, 200), "ETH002".into(), false);
            let dev = in_language(lang, board);
            assert!(dev.web_url.is_none());
            assert!(dev.detail.unwrap().contains(reason));
        }
    }

    /// Live: `T8_SCAN_IP=192.168.1.225 T8_ETH_IP=192.168.1.50 cargo test --lib devantech_live -- --ignored --nocapture`.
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
