//! Een vraag rondsturen via UDP en naar de antwoorden luisteren: het gedeelde deel van
//! SADP, ONVIF en Devantech.

use super::{DeviceInfo, MAX_FOUND};
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

/// Een UDP-socket op `addr`. `shared`: de poort mag ook al door een ander programma open staan.
/// `read_timeout` bepaalt hoe vaak de luisterlus kijkt of de vraag opnieuw de deur uit moet.
pub fn bind(addr: SocketAddrV4, shared: bool, read_timeout: Duration) -> std::io::Result<Socket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(shared)?;
    socket.bind(&SocketAddr::from(addr).into())?;
    let _ = socket.set_read_timeout(Some(read_timeout));
    Ok(socket)
}

/// Luister `listen` lang naar antwoorden. `ask` stuurt de vraag en zegt hoe lang het duurt tot
/// de volgende. `read` maakt van een antwoord een ontdubbelsleutel en een apparaat; elk
/// apparaat antwoordt op elke vraag, maar wordt maar een keer gemeld.
pub fn ask_and_listen(
    socket: &UdpSocket,
    listen: Duration,
    mut ask: impl FnMut() -> Duration,
    read: impl Fn(&[u8], Ipv4Addr) -> Option<(String, DeviceInfo)>,
    on_device: impl Fn(DeviceInfo),
) {
    let start = Instant::now();
    let deadline = start + listen;
    let mut next_question = start;
    let mut seen: Vec<String> = Vec::new();
    // Ruim genoeg voor de grootste antwoorden: SADP v3.1 en ONVIF (tot 3,4 kB gemeten).
    let mut buf = [0u8; 8192];

    while Instant::now() < deadline {
        let now = Instant::now();
        if now >= next_question {
            next_question = now + ask();
        }
        // Een fout is een read-timeout of de ICMP-melding van een adres dat niet luistert.
        let Ok((n, SocketAddr::V4(from))) = socket.recv_from(&mut buf) else {
            continue;
        };
        if let Some((key, device)) = read(&buf[..n], *from.ip()) {
            if seen.len() < MAX_FOUND && !seen.contains(&key) {
                seen.push(key);
                on_device(device);
            }
        }
    }
}
