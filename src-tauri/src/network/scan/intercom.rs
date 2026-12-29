//! Intercoms herkennen: 2N en Zenitel/Stentofon.

use super::http;

/// Herkende intercom: merk en type voor regel 2, detail voor regel 3, en de webinterface.
#[derive(Debug, PartialEq)]
pub struct Intercom {
    pub brand: String,
    pub model: Option<String>,
    pub detail: String,
    pub web_url: String,
}

/// Intercomherkenning zonder inloggen, alleen op poorten die al open bleken.
///
/// 2N: het open endpoint `/api/system/info` geeft type, firmware en serienummer als JSON;
/// https eerst, want 2N kan zijn API op "alleen TLS" hebben staan. Zenitel/Stentofon: de
/// StationWeb-loginpagina noemt het merk en de firmware (`?version=9.2.3.3(vsft)`); het
/// exacte type staat pas achter de login. Maximaal drie GET's per apparaat.
pub fn fingerprint(ip: &str, http_open: bool, https_open: bool) -> Option<Intercom> {
    let open: Vec<(&str, u16, bool)> = [("https", 443u16, true), ("http", 80u16, false)]
        .into_iter()
        .filter(|(_, port, _)| if *port == 443 { https_open } else { http_open })
        .collect();

    for (scheme, port, secure) in &open {
        if let Some((200, body)) = http::get(ip, *port, *secure, "/api/system/info") {
            if let Some(intercom) = parse_2n_info(&body, format!("{scheme}://{ip}")) {
                return Some(intercom);
            }
        }
    }
    // Zenitel luistert gewoonlijk op http; één poging, op de laagste open poort.
    if let Some((scheme, port, secure)) = open.last() {
        if let Some((_, body)) = http::get(ip, *port, *secure, "/") {
            if let Some((brand, detail)) = parse_zenitel_page(&body) {
                return Some(Intercom { brand, model: None, detail, web_url: format!("{scheme}://{ip}") });
            }
        }
    }
    None
}

/// 2N `/api/system/info`:
/// `{"success":true,"result":{"variant":"2N IP Verso 2.0","swVersion":"3.2.0.79.2",
/// "serialNumber":"52-6350-3806",...}}` → merk "2N", type "IP Verso 2.0",
/// "Intercom, firmware ..., s/n ...". Merk en type apart: anders vult de ONVIF-melding van
/// hetzelfde apparaat er nog een type achter.
fn parse_2n_info(body: &str, web_url: String) -> Option<Intercom> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let r = v.get("result")?;
    let variant = r.get("variant")?.as_str()?.trim();
    let sw = r.get("swVersion")?.as_str()?.trim();
    let model = variant.strip_prefix("2N").unwrap_or(variant).trim_start();
    if model.is_empty() || sw.is_empty() {
        return None;
    }
    let mut detail = format!("Intercom, firmware {sw}");
    if let Some(sn) = r.get("serialNumber").and_then(|s| s.as_str()).filter(|s| !s.is_empty()) {
        detail.push_str(&format!(", s/n {sn}"));
    }
    Some(Intercom { brand: "2N".into(), model: Some(model.to_string()), detail, web_url })
}

/// Zenitel/Stentofon StationWeb-loginpagina: merk uit de tekst, firmware uit de
/// `?version=`-querystring van een script- of stylesheetverwijzing.
fn parse_zenitel_page(body: &str) -> Option<(String, String)> {
    let lower = body.to_ascii_lowercase();
    if !(lower.contains("zenitel") || lower.contains("stationweb")) {
        return None;
    }
    let detail = match zenitel_version(body) {
        Some((ver, Some(family))) => format!("Intercom, firmware {ver} ({family})"),
        Some((ver, None)) => format!("Intercom, firmware {ver}"),
        None => "Intercom".to_string(),
    };
    Some(("Zenitel Stentofon".to_string(), detail))
}

/// `?version=9.2.3.3(vsft)` → ("9.2.3.3", Some("vsft")); zonder haakjes geen familie.
fn zenitel_version(body: &str) -> Option<(String, Option<String>)> {
    let start = body.find("?version=")? + "?version=".len();
    let rest = &body[start..];
    let ver: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    if ver.is_empty() {
        return None;
    }
    let family = rest[ver.len()..]
        .trim_start()
        .strip_prefix('(')
        .and_then(|a| a.split(')').next())
        .filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_string);
    Some((ver, family))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wat een apparaat ook stuurt, het programma mag er nooit op stoppen.
    #[test]
    fn broken_answers_never_stop_the_program() {
        for sample in [
            &b"stationweb ?version=9.2.3(vsft)"[..],
            br#"{"result":{"variant":"IP Verso","swVersion":"3.2","serialNumber":"52-6"}}"#,
        ] {
            for broken in crate::util::mangled(sample) {
                let text = String::from_utf8_lossy(&broken);
                let _ = parse_zenitel_page(&text);
                let _ = parse_2n_info(&text, String::new());
            }
        }
    }

    /// Antwoord van een 2N IP Verso 2.0, gemeten 12-11-2026.
    #[test]
    fn parses_2n_system_info() {
        let body = r#"{"success":true,"result":{"variant":"2N IP Verso 2.0","serialNumber":"52-6350-3806","hwVersion":"570v1","swVersion":"3.2.0.79.2","buildType":"release","deviceName":"Voordeur","macAddr":"7C1EB3010203"}}"#;
        let url = || "https://192.168.1.50".to_string();
        assert_eq!(
            parse_2n_info(body, url()),
            Some(Intercom {
                brand: "2N".to_string(),
                model: Some("IP Verso 2.0".to_string()),
                detail: "Intercom, firmware 3.2.0.79.2, s/n 52-6350-3806".to_string(),
                web_url: url(),
            })
        );
        assert_eq!(parse_2n_info(r#"{"success":false}"#, url()), None);
        assert_eq!(parse_2n_info("<html>niet json</html>", url()), None);
    }

    /// Loginpagina van een Stentofon (Zenitel), gemeten 12-11-2026: alleen de firmware,
    /// het type staat achter de login.
    #[test]
    fn parses_zenitel_login_page() {
        let body = r#"<html><head><title>StationWeb</title><link rel="stylesheet" href="/css/main.css?version=9.2.3.3(vsft)"></head><body>Zenitel</body></html>"#;
        assert_eq!(
            parse_zenitel_page(body),
            Some(("Zenitel Stentofon".to_string(), "Intercom, firmware 9.2.3.3 (vsft)".to_string()))
        );
        assert_eq!(zenitel_version("x.js?version=1.2.3\""), Some(("1.2.3".to_string(), None)));
        assert_eq!(parse_zenitel_page("<html><title>Printer</title></html>"), None);
    }
}
