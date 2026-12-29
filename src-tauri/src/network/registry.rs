//! Lezen uit HKLM, en de plek waar Windows per kaart de IPv4-instellingen bewaart. De dienst leest
//! hier de stand van een kaart, het venster de eigen DNS-servers; allebei op dezelfde manier.

use std::net::Ipv4Addr;
use windows::core::{GUID, HSTRING};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, NO_ERROR};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD};

const CARDS: &str = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces";

/// De sleutel met de IPv4-instellingen van de kaart met deze GUID.
pub fn card_key(id: u128) -> String {
    format!(r"{CARDS}\{{{:?}}}", GUID::from_u128(id))
}

pub fn number(key: &str, value: &str) -> Option<u32> {
    let (mut number, mut bytes) = (0u32, 4u32);
    // SAFETY: Windows schrijft hooguit `bytes` naar `number`.
    let code = unsafe {
        let into = std::ptr::from_mut(&mut number).cast();
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_DWORD, None, Some(into), Some(&mut bytes))
    };
    (code == NO_ERROR).then_some(number)
}

/// De teksten van een waarde; leeg als hij er niet is. `None` als lezen niet lukt, ook als er te
/// veel in staat: een half gelezen stand mag nooit voor de hele doorgaan.
pub fn texts(key: &str, value: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<String>> {
    let mut raw = [0u16; 1024];
    let mut bytes = size_of_val(&raw) as u32;
    // SAFETY: Windows schrijft hooguit `bytes` naar `raw`.
    let code = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(value), kind, None, Some(raw.as_mut_ptr().cast()), Some(&mut bytes))
    };
    if code == ERROR_FILE_NOT_FOUND {
        return Some(Vec::new());
    }
    let found = raw.split(|c| *c == 0).filter(|t| !t.is_empty());
    (code == NO_ERROR).then(|| found.map(String::from_utf16_lossy).collect())
}

/// Windows scheidt DNS-servers met een komma of een spatie, en vult "geen" soms in als 0.0.0.0.
pub fn addresses(texts: &[String]) -> Vec<Ipv4Addr> {
    let all = texts.iter().flat_map(|t| t.split([',', ' ']));
    all.filter_map(|t| t.parse::<Ipv4Addr>().ok()).filter(|a| !a.is_unspecified()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_windows_writes_them() {
        let (a, b) = (Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(9, 9, 9, 9));
        let read = |t: &str| addresses(&[t.to_string()]);
        assert_eq!(read("1.1.1.1,9.9.9.9"), [a, b]);
        assert_eq!(read("1.1.1.1 9.9.9.9"), [a, b]);
        assert_eq!(addresses(&["1.1.1.1".into(), "9.9.9.9".into()]), [a, b], "een lijst, zoals bij IPAddress");
        assert!(read("0.0.0.0").is_empty() && read("").is_empty() && read("fe80::1").is_empty());
    }

    #[test]
    fn the_key_of_a_card_has_its_guid_in_braces() {
        let key = card_key(0x5d624f94_8850_40c3_a3fa_a4fd2080baf3);
        assert_eq!(key, r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{5D624F94-8850-40C3-A3FA-A4FD2080BAF3}");
    }
}
