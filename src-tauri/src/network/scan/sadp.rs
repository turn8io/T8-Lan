//! Hikvision SADP (Search Active Devices Protocol) discovery over UDP-multicast.
//!
//! Eén lichte multicast-inquiry naar `239.255.255.250:37020`; Hikvision-apparaten (en
//! OEM-rebrands die SADP spreken) antwoorden met een XML-blob met o.a. model, IPv4 en
//! HTTP-poort. Zo herkennen we het *exacte type* (bv. "Hikvision DS-2CD2143G0-I"), ook
//! als de OUI onbekend is — veel waardevoller dan enkel "Hikvision".
//!
//! Bewust "rustig": geen sweep, geen poort-bruteforce — één broadcast + luisteren.

use super::xml::text_of;
use super::{listen, rank, DeviceInfo};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Duration;

const SADP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SADP_PORT: u16 = 37020;
/// UDP is onbetrouwbaar: de inquiry gaat als burst van 3 met 200 ms ertussen (bewezen
/// tegen v3.0- én v3.1-firmware, zie Hik-SADP-discovery.md), daarna nog elke seconde.
const BURST_COUNT: usize = 3;
const BURST_GAP: Duration = Duration::from_millis(200);
const PROBE_INTERVAL: Duration = Duration::from_secs(1);

/// De inquiry waar Hikvision-apparaten op reageren. Nieuwere firmware controleert het
/// `Uuid`-veld strenger: het moet een echte (hex) UUID zijn, anders wordt de inquiry
/// genegeerd. Daarom per scan een verse, geldig gevormde UUID.
fn inquiry() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<Probe><Uuid>{}</Uuid><Types>inquiry</Types></Probe>",
        crate::util::pseudo_uuid()
    )
}

/// Voer een SADP-discovery uit op de adapter met IP `iface` en roep `on_device` aan voor
/// elk gevonden Hikvision-apparaat. Luistert `listen` lang naar antwoorden.
///
/// Geeft een fout terug als poort 37020 bezet is of de multicast-join mislukt; de
/// aanroeper meldt dat aan de monteur, de rest van de scan loopt gewoon door.
pub fn discover<F, R>(iface: Ipv4Addr, listen: Duration, in_range: R, on_device: F) -> std::io::Result<()>
where
    F: Fn(DeviceInfo),
    R: Fn(Ipv4Addr) -> bool,
{
    let socket = bind_socket(iface)?;
    let inquiry = inquiry();
    let mut sent = 0usize;
    let ask = || {
        let _ = socket.send_to(inquiry.as_bytes(), SocketAddrV4::new(SADP_GROUP, SADP_PORT));
        sent += 1;
        if sent < BURST_COUNT { BURST_GAP } else { PROBE_INTERVAL }
    };
    let read = |data: &[u8], from: Ipv4Addr| {
        // Een apparaat spreekt voor zichzelf, of voor een adres in het bereik dat we scannen.
        parse_probe_match(&String::from_utf8_lossy(data), |ip| ip == from || in_range(ip))
    };
    listen::ask_and_listen(&socket, listen, ask, read, on_device);
    Ok(())
}

/// Bind op het adres van de scan-adapter, poort 37020, join de SADP-groep op die kaart en
/// stuur ook via die kaart. Windows levert multicast af op een socket met een eigen adres,
/// zolang de groep op die kaart gejoind is. Zo luistert T8-Lan niet op de andere kaarten
/// van de pc, en komt een Hikvision uit een ander netwerk niet in de lijst.
fn bind_socket(iface: Ipv4Addr) -> std::io::Result<UdpSocket> {
    let addr = SocketAddrV4::new(iface, SADP_PORT);
    let socket = listen::bind(addr, true, Duration::from_millis(400))?;
    socket.join_multicast_v4(&SADP_GROUP, &iface)?;
    let _ = socket.set_multicast_if_v4(&iface);
    let _ = socket.set_multicast_loop_v4(false);
    Ok(socket.into())
}

/// Parse een SADP-`ProbeMatch` naar `(ontdubbelsleutel, DeviceInfo)`. `None` voor alles
/// wat geen ProbeMatch met IPv4 is (onze eigen `Probe`-echo, een ander SADP-type, junk).
/// De sleutel is de MAC (kleine letters, dubbele punten), of het IP als die ontbreekt.
fn parse_probe_match(xml: &str, believable: impl Fn(Ipv4Addr) -> bool) -> Option<(String, DeviceInfo)> {
    if !xml.contains("<ProbeMatch") {
        return None;
    }
    let ip = text_of(xml, "IPv4Address")?.parse().ok().filter(|ip| believable(*ip))?.to_string();
    let mac = text_of(xml, "MAC")
        .map(|m| m.to_lowercase().replace('-', ":"))
        .filter(|m| !m.is_empty());
    let key = mac.clone().unwrap_or_else(|| ip.clone());

    // Derde regel: firmware, generatie (v3.1 herken je aan Encrypt=true of SADPVersion
    // die met 3 begint) en of het apparaat nog geactiveerd moet worden. Precies wat een
    // monteur wil weten voordat hij de webinterface opent.
    let is_v31 = text_of(xml, "Encrypt").is_some_and(|e| e.eq_ignore_ascii_case("true"))
        || text_of(xml, "SADPVersion").is_some_and(|v| v.trim_start().starts_with('3'));
    let mut parts: Vec<String> = Vec::new();
    if let Some(fw) = text_of(xml, "SoftwareVersion").filter(|s| !s.is_empty()) {
        // "V5.9.23build 240401" → "V5.9.23"
        parts.push(fw.split("build").next().unwrap_or(&fw).trim().to_string());
    }
    parts.push(if is_v31 { "SADP v3.1".into() } else { "SADP v3.0".into() });
    if text_of(xml, "Activated").is_some_and(|a| a.eq_ignore_ascii_case("false")) {
        parts.push(say!("niet geactiveerd", "not activated"));
    }
    let detail = Some(parts.join(" · "));

    // SADP meldt de HTTP-poort zelf — daarmee bouwen we direct een klikbare link.
    let web_url = text_of(xml, "HttpPort")
        .and_then(|p| p.parse::<u16>().ok())
        .map(|port| {
            if port == 80 {
                format!("http://{ip}")
            } else {
                format!("http://{ip}:{port}")
            }
        });

    Some((
        key,
        DeviceInfo {
            ip,
            brand: Some("Hikvision".to_string()),
            model: model_from(xml),
            rank: rank::ANSWERED,
            is_camera: true,
            detail,
            web_url,
        },
    ))
}

/// Haal het modeltype uit de SADP-XML. `DeviceDescription` bevat doorgaans het type;
/// anders leiden we het af uit het serienummer (model staat vooraan), met `DeviceType` als
/// laatste redmiddel.
fn model_from(xml: &str) -> Option<String> {
    if let Some(d) = text_of(xml, "DeviceDescription").filter(|s| !s.is_empty()) {
        return Some(d);
    }
    if let Some(sn) = text_of(xml, "DeviceSN").filter(|s| !s.is_empty()) {
        return Some(model_from_sn(&sn));
    }
    text_of(xml, "DeviceType").filter(|s| !s.is_empty())
}

/// Hikvision-serienummers zijn "<MODEL><lange cijferreeks>". Knip bij de eerste reeks van
/// 8+ cijfers (datum/serienr), zodat het modeltype overblijft.
fn model_from_sn(sn: &str) -> String {
    let mut run = 0usize;
    for (i, b) in sn.bytes().enumerate() {
        if b.is_ascii_digit() {
            run += 1;
            if run >= 8 {
                let cut = i + 1 - run;
                return sn[..cut].trim_end_matches(['-', ' ']).to_string();
            }
        } else {
            run = 0;
        }
    }
    sn.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alleen op de kaart van de scan, nooit op alle kaarten. Loopback staat er altijd.
    #[test]
    fn listens_only_on_the_card_of_the_scan() {
        let card = Ipv4Addr::LOCALHOST;
        let socket = bind_socket(card).expect("poort 37020 vrij en multicast op loopback");
        assert_eq!(socket.local_addr().unwrap(), SocketAddrV4::new(card, SADP_PORT).into());
    }

    const SAMPLE: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?><ProbeMatch>\
<Types>inquiry</Types><DeviceType>1</DeviceType>\
<DeviceDescription>DS-2CD2143G0-I</DeviceDescription>\
<DeviceSN>DS-2CD2143G0-I20190101AAWR123456789</DeviceSN><MAC>50-E5-38-00-00-01</MAC>\
<IPv4Address>192.168.1.64</IPv4Address><HttpPort>80</HttpPort>\
<Activated>false</Activated><SoftwareVersion>V5.5.160build 230101</SoftwareVersion></ProbeMatch>";

    const V31: &str = "<ProbeMatch><Types>inquiry</Types>\
<DeviceSN>iDS-2CD7547G2/P-XZHSY20240101AAWR123456789</DeviceSN>\
<IPv4Address>192.168.1.227</IPv4Address><HttpPort>8080</HttpPort>\
<Encrypt>true</Encrypt><SADPVersion>3.0,3.1.1</SADPVersion></ProbeMatch>";

    #[test]
    fn parses_model_ip_link_and_detail() {
        let (key, dev) = crate::text::in_language("en", || parse_probe_match(SAMPLE, |_| true)).expect("moet parsen");
        assert_eq!(key, "50:e5:38:00:00:01");
        assert_eq!(dev.ip, "192.168.1.64");
        assert_eq!(dev.brand.as_deref(), Some("Hikvision"));
        assert_eq!(dev.model.as_deref(), Some("DS-2CD2143G0-I"));
        assert_eq!(dev.rank, rank::ANSWERED);
        assert!(dev.is_camera);
        assert_eq!(dev.web_url.as_deref(), Some("http://192.168.1.64"));
        assert_eq!(dev.detail.as_deref(), Some("V5.5.160 · SADP v3.0 · not activated"));
    }

    #[test]
    fn parses_v31_device_model_from_serial_and_falls_back_to_ip_key() {
        let (key, dev) = parse_probe_match(V31, |_| true).unwrap();
        assert_eq!(key, "192.168.1.227");
        assert_eq!(dev.model.as_deref(), Some("iDS-2CD7547G2/P-XZHSY"));
        assert_eq!(dev.web_url.as_deref(), Some("http://192.168.1.227:8080"));
        assert_eq!(dev.detail.as_deref(), Some("SADP v3.1"));
    }

    #[test]
    fn derives_model_from_serial_when_no_description() {
        let sn = "DS-2CD2143G0-I20190101AAWR123456789";
        assert_eq!(model_from_sn(sn), "DS-2CD2143G0-I");
    }

    #[test]
    fn address_must_be_an_ip_that_fits_the_sender_or_the_range() {
        let odd = SAMPLE.replace("<IPv4Address>192.168.1.64<", "<IPv4Address>kwaad.example/x<");
        assert!(odd != SAMPLE && parse_probe_match(&odd, |_| true).is_none());
        assert!(parse_probe_match(SAMPLE, |_| false).is_none());
    }

    /// Wat een apparaat ook stuurt, het programma mag er nooit op stoppen.
    #[test]
    fn broken_answers_never_stop_the_program() {
        for broken in crate::util::mangled(SAMPLE.as_bytes()) {
            let xml = String::from_utf8_lossy(&broken);
            let _ = parse_probe_match(&xml, |_| true);
            let _ = model_from_sn(&xml);
        }
    }

    #[test]
    fn ignores_own_probe_and_junk() {
        assert!(parse_probe_match("<Probe><Types>inquiry</Types></Probe>", |_| true).is_none());
        assert!(parse_probe_match("<ProbeMatch><Types>inquiry</Types></ProbeMatch>", |_| true).is_none());
    }
}
