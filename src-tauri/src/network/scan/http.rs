//! Een korte http(s)-aanvraag via WinHTTP, de HTTP-stack van Windows zelf: TLS zonder
//! extra crates.

use super::probe::READ_LIMIT;
use std::ffi::c_void;
use std::time::Instant;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts, SECURITY_FLAG_IGNORE_CERT_CN_INVALID,
    SECURITY_FLAG_IGNORE_CERT_DATE_INVALID, SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE,
    SECURITY_FLAG_IGNORE_UNKNOWN_CA, WINHTTP_ACCESS_TYPE_NO_PROXY,
    WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_AUTOLOGON_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_LOCATION,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_SECURITY_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

/// Maximale body die we lezen: de 2N-JSON en de loginpagina van een Stentofon passen ruim.
const HTTP_MAX_BODY: usize = 64 * 1024;
/// Per fase (resolve, connect, send, receive) van één http-probe.
const HTTP_TIMEOUT_MS: i32 = 1500;

/// Sluit een WinHTTP-handle bij het verlaten van de scope, ook na een vroege `?`.
struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        // SAFETY: de handle is door WinHTTP uitgegeven en wordt precies één keer gesloten.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

struct Answer {
    status: u32,
    body: String,
    location: Option<String>,
}

/// Een korte GET met hooguit één doorverwijzing, en alleen naar hetzelfde apparaat: een
/// apparaat mag T8-Lan niet naar een ander adres sturen. Geeft `(status, body)` terug.
pub fn get(ip: &str, port: u16, secure: bool, path: &str) -> Option<(u32, String)> {
    let first = http_get_once(ip, port, secure, path)?;
    let next = first.location.as_deref().and_then(|to| same_device(ip, port, secure, path, to));
    let answer = match next {
        Some((port, secure, path)) => http_get_once(ip, port, secure, &path)?,
        None => first,
    };
    Some((answer.status, answer.body))
}

/// Waar een doorverwijzing heen gaat als `(poort, https, pad)`; `None` bij een ander adres.
fn same_device(ip: &str, port: u16, secure: bool, path: &str, to: &str) -> Option<(u16, bool, String)> {
    let scheme = if secure { "https" } else { "http" };
    let target = tauri::Url::parse(&format!("{scheme}://{ip}:{port}{path}")).ok()?.join(to).ok()?;
    if target.host_str() != Some(ip) || !matches!(target.scheme(), "http" | "https") {
        return None;
    }
    let path = match target.query() {
        Some(q) => format!("{}?{q}", target.path()),
        None => target.path().to_string(),
    };
    Some((target.port_or_known_default()?, target.scheme() == "https", path))
}

/// Een WinHTTP-handle, of `None` als WinHTTP er geen gaf.
fn owned(handle: *mut c_void) -> Option<WinHttpHandle> {
    (!handle.is_null()).then(|| WinHttpHandle(handle))
}

/// Eén GET zonder doorverwijzing en zonder aanmelding met het Windows-account. Self-signed
/// certificaten worden geaccepteerd: het gaat om herkenning op het LAN, niet om vertrouwen.
/// `None` als er niets te halen viel (dicht, timeout, geen HTTP).
fn http_get_once(ip: &str, port: u16, secure: bool, path: &str) -> Option<Answer> {
    // SAFETY: alle handles sluiten via `WinHttpHandle`; de buffers waarin WinHTTP schrijft
    // leven langer dan de aanroepen.
    unsafe {
        let none = PCWSTR::null();
        let session = owned(WinHttpOpen(w!("T8-LAN"), WINHTTP_ACCESS_TYPE_NO_PROXY, none, none, 0))?;
        let ms = HTTP_TIMEOUT_MS;
        WinHttpSetTimeouts(session.0, ms, ms, ms, ms).ok()?;
        let connect = owned(WinHttpConnect(session.0, &HSTRING::from(ip), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let path = HSTRING::from(path);
        let request =
            owned(WinHttpOpenRequest(connect.0, w!("GET"), &path, none, none, std::ptr::null(), flags))?;
        set_options(request.0, secure)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;

        let status = status(request.0)?;
        let body = String::from_utf8_lossy(&read_body(request.0)).into_owned();
        let location = (300..400).contains(&status).then(|| header(request.0, WINHTTP_QUERY_LOCATION)).flatten();
        Some(Answer { status, body, location })
    }
}

/// Niet doorverwijzen, niet aanmelden, en bij https elk certificaat goedvinden.
///
/// # Safety
/// `request` is een open WinHTTP-aanvraag die nog niet verstuurd is.
unsafe fn set_options(request: *mut c_void, secure: bool) -> Option<()> {
    let set = |option: u32, value: u32| {
        WinHttpSetOption(Some(request as *const c_void), option, Some(&value.to_ne_bytes())).ok()
    };
    set(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)?;
    set(WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH)?;
    if secure {
        let ignore = SECURITY_FLAG_IGNORE_UNKNOWN_CA
            | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
            | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID
            | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE;
        set(WINHTTP_OPTION_SECURITY_FLAGS, ignore)?;
    }
    Some(())
}

/// # Safety
/// `request` is een open WinHTTP-aanvraag waarvan het antwoord binnen is.
unsafe fn status(request: *mut c_void) -> Option<u32> {
    let mut status = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    let which = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
    let into = &mut status as *mut u32 as *mut c_void;
    WinHttpQueryHeaders(request, which, PCWSTR::null(), Some(into), &mut len, std::ptr::null_mut()).ok()?;
    Some(status)
}

/// De inhoud, tot [`HTTP_MAX_BODY`] en hooguit [`READ_LIMIT`] lang.
///
/// # Safety
/// `request` is een open WinHTTP-aanvraag waarvan het antwoord binnen is.
unsafe fn read_body(request: *mut c_void) -> Vec<u8> {
    let mut body = Vec::new();
    let mut chunk = [0u8; 4096];
    let deadline = Instant::now() + READ_LIMIT;
    while body.len() < HTTP_MAX_BODY && Instant::now() < deadline {
        let mut read = 0u32;
        let into = chunk.as_mut_ptr() as *mut c_void;
        if WinHttpReadData(request, into, chunk.len() as u32, &mut read).is_err() || read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read as usize]);
    }
    body
}

/// Eén antwoordkop als tekst; `None` als die ontbreekt of langer is dan een gewoon adres.
///
/// # Safety
/// `request` is een open WinHTTP-aanvraag waarvan het antwoord binnen is.
unsafe fn header(request: *mut c_void, which: u32) -> Option<String> {
    let mut text = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&text) as u32;
    let into = text.as_mut_ptr() as *mut c_void;
    WinHttpQueryHeaders(request, which, PCWSTR::null(), Some(into), &mut bytes, std::ptr::null_mut()).ok()?;
    Some(String::from_utf16_lossy(text.get(..bytes as usize / 2)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::Ipv4Addr;

    #[test]
    fn redirect_only_within_the_same_device() {
        let go = |to| same_device("10.0.0.5", 80, false, "/", to);
        assert_eq!(go("/login?x=1"), Some((80, false, "/login?x=1".into())));
        assert_eq!(go("login.html"), Some((80, false, "/login.html".into())));
        assert_eq!(go("https://10.0.0.5/"), Some((443, true, "/".into())));
        assert_eq!(go("http://10.0.0.6/"), None);
        assert_eq!(go("//intern.example/x"), None);
        assert_eq!(go("file:///C:/x"), None);
    }

    /// Een doorverwijzing naar een ander adres mag niet gevolgd worden, ook niet door WinHTTP zelf.
    #[test]
    fn winhttp_does_not_follow_a_redirect_elsewhere() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let other = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        other.set_nonblocking(true).unwrap();
        let elsewhere = other.local_addr().unwrap().port();
        let device = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.read(&mut [0u8; 1024]);
            let to = format!("http://localhost:{elsewhere}/");
            write!(s, "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        assert_eq!(get("127.0.0.1", port, false, "/").map(|a| a.0), Some(302));
        device.join().unwrap();
        assert!(other.accept().is_err(), "de doorverwijzing is toch gevolgd");
    }

    /// Live: `T8_HTTP_IP=192.168.1.1 cargo test --lib http_live -- --ignored --nocapture`.
    /// Bewijst de WinHTTP-route inclusief https met een self-signed certificaat.
    #[test]
    #[ignore]
    fn http_live() {
        let ip = std::env::var("T8_HTTP_IP").expect("T8_HTTP_IP");
        for (port, secure) in [(443u16, true), (80u16, false)] {
            match get(&ip, port, secure, "/") {
                Some((status, body)) => println!("{ip}:{port} secure={secure}: HTTP {status}, {} bytes", body.len()),
                None => println!("{ip}:{port} secure={secure}: geen antwoord"),
            }
        }
    }
}
