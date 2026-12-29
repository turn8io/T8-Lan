//! De hotspot met de oude techniek van Windows (hosted network), rechtstreeks via de WLAN-API.
//!
//! Niet met `netsh wlan`, zoals de rest van T8-Lan nu nog doet: de netwerknaam en het wachtwoord
//! zijn de enige vrije tekst die het hulpdeel krijgt, en die horen niet op een opdrachtregel. Hier
//! zijn het rijtjes bytes met een lengte; een aanhalingsteken of spatie betekent dan niets.

use super::work::Failed;
use windows::core::BOOL;
use windows::Win32::Foundation::{ERROR_SERVICE_NOT_ACTIVE, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_hosted_network_active, wlan_hosted_network_opcode_connection_settings,
    wlan_hosted_network_opcode_enable, wlan_hosted_network_reason_gp_denied,
    wlan_hosted_network_reason_success, WlanCloseHandle, WlanFreeMemory, WlanHostedNetworkForceStop,
    WlanHostedNetworkQueryStatus, WlanHostedNetworkSetProperty, WlanHostedNetworkSetSecondaryKey,
    WlanHostedNetworkStartUsing, WlanOpenHandle, DOT11_SSID, WLAN_HOSTED_NETWORK_CONNECTION_SETTINGS,
    WLAN_HOSTED_NETWORK_OPCODE, WLAN_HOSTED_NETWORK_REASON,
};

/// Versie van de WLAN-API voor Windows Vista en later.
const CLIENT_VERSION: u32 = 2;
/// Zoveel apparaten laat Windows hooguit toe; de kaart kan zelf een lagere grens hebben.
const MAX_PEERS: u32 = 100;

/// Een draaiende hotspot. Windows stopt hem zodra deze verbinding dicht is, dus ook als het
/// hulpdeel wegvalt.
pub struct Hosted(Connection);

/// Een verbinding met de WLAN-dienst. Kijken mag; alleen [`Hosted`] zet iets aan en uit.
struct Connection(HANDLE);

// SAFETY: Windows laat het gebruik van deze verbinding vanaf elke draad toe.
unsafe impl Send for Connection {}

impl Hosted {
    pub fn start(ssid: &str, passphrase: &str) -> Result<Self, Failed> {
        let settings = settings(ssid).ok_or(Failed::Windows)?;
        let key = key(passphrase);
        let hosted = Self(Connection::open().map_err(|_| Failed::Windows)?);
        let handle = hosted.0.0;
        let mut why = wlan_hosted_network_reason_success;
        // SAFETY: elke verwijzing blijft geldig tot de aanroep terug is, en de lengtes kloppen.
        unsafe {
            // Een hotspot die er nog stond eerst weg, anders neemt Windows de nieuwe naam niet aan.
            let _ = WlanHostedNetworkForceStop(handle, None, None);
            let done = hosted.set(wlan_hosted_network_opcode_enable, &BOOL::from(true), &mut why)
                && hosted.set(wlan_hosted_network_opcode_connection_settings, &settings, &mut why)
                && WlanHostedNetworkSetSecondaryKey(handle, &key, true, false, Some(&mut why), None) == 0
                && WlanHostedNetworkStartUsing(handle, Some(&mut why), None) == 0;
            if done { Ok(hosted) } else { Err(reason(why)) }
        }
    }

    /// Vraag Windows of er geen hotspot meer draait. `false` ook als het antwoord uitblijft.
    pub fn is_off() -> bool {
        let query = match Connection::open() {
            Ok(query) => query,
            // Zonder WLAN-dienst kan er geen hotspot zijn.
            Err(code) => return code == ERROR_SERVICE_NOT_ACTIVE.0,
        };
        let mut status = std::ptr::null_mut();
        // SAFETY: bij code 0 wijst `status` naar een blok van Windows, dat we daarna teruggeven.
        unsafe {
            if WlanHostedNetworkQueryStatus(query.0, &mut status, None) != 0 || status.is_null() {
                return false;
            }
            let off = (*status).HostedNetworkState != wlan_hosted_network_active;
            WlanFreeMemory(status.cast_const().cast());
            off
        }
    }

    /// # Safety
    /// `T` moet de vorm hebben die Windows bij `opcode` verwacht.
    unsafe fn set<T>(&self, opcode: WLAN_HOSTED_NETWORK_OPCODE, value: &T, why: &mut WLAN_HOSTED_NETWORK_REASON) -> bool {
        let data = std::ptr::from_ref(value).cast();
        let size = size_of::<T>() as u32;
        unsafe { WlanHostedNetworkSetProperty(self.0.0, opcode, size, data, Some(why), None) == 0 }
    }
}

impl Connection {
    /// Lukt het niet, dan de foutcode van Windows.
    fn open() -> Result<Self, u32> {
        let (mut version, mut handle) = (0, HANDLE::default());
        // SAFETY: beide uitkomsten wijzen naar geldige plekken op de stapel.
        let code = unsafe { WlanOpenHandle(CLIENT_VERSION, None, &mut version, &mut handle) };
        if code == 0 { Ok(Self(handle)) } else { Err(code) }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: de verbinding is van ons en wordt hierna niet meer gebruikt.
        let _ = unsafe { WlanCloseHandle(self.0, None) };
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        // SAFETY: de verbinding is nog open; die sluit hierna vanzelf.
        unsafe {
            let _ = WlanHostedNetworkForceStop(self.0.0, None, None);
            // Anders blijft in Windows staan dat een hotspot mag.
            let _ = self.set(wlan_hosted_network_opcode_enable, &BOOL::from(false), &mut Default::default());
        }
    }
}

/// De WLAN-dienst kijkt zelf naar het beleid voor deze oude techniek ("hosted networks").
fn reason(why: WLAN_HOSTED_NETWORK_REASON) -> Failed {
    if why == wlan_hosted_network_reason_gp_denied { Failed::Forbidden } else { Failed::Windows }
}

fn settings(ssid: &str) -> Option<WLAN_HOSTED_NETWORK_CONNECTION_SETTINGS> {
    let mut name = DOT11_SSID { uSSIDLength: ssid.len() as u32, ..Default::default() };
    name.ucSSID.get_mut(..ssid.len())?.copy_from_slice(ssid.as_bytes());
    Some(WLAN_HOSTED_NETWORK_CONNECTION_SETTINGS { hostedNetworkSSID: name, dwMaxNumberOfPeers: MAX_PEERS })
}

/// Windows wil een wachtwoord met een nul erachter, en telt die mee in de lengte.
fn key(passphrase: &str) -> Vec<u8> {
    [passphrase.as_bytes(), b"\0".as_slice()].concat()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Tekst die op een opdrachtregel een extra woord of opdracht zou worden.
    pub const STRANGE: [&str; 9] = [
        "T8\" key=ander123",
        "a b c d e",
        "ssid=x mode=allow",
        "\\\" \\\\\" ' `",
        "%PATH% $env:X",
        "x & calc | more",
        "; exit > out.txt",
        "/? -h --help",
        "^caret^ (x) !y!",
    ];

    #[test]
    fn a_ban_by_the_administrator_is_told_apart() {
        assert_eq!(reason(wlan_hosted_network_reason_gp_denied), Failed::Forbidden);
        assert_eq!(reason(wlan_hosted_network_reason_success), Failed::Windows);
    }

    #[test]
    fn strange_characters_are_just_characters() {
        for text in STRANGE {
            let ssid = settings(text).unwrap().hostedNetworkSSID;
            assert_eq!(ssid.uSSIDLength as usize, text.len());
            assert_eq!(&ssid.ucSSID[..text.len()], text.as_bytes());
            assert!(ssid.ucSSID[text.len()..].iter().all(|b| *b == 0));
            assert_eq!(key(text).split_last(), Some((&0, text.as_bytes())));
        }
        assert_eq!(settings("Café").unwrap().hostedNetworkSSID.uSSIDLength, 5);
        assert!(settings(&"s".repeat(32)).is_some());
        assert!(settings(&"s".repeat(33)).is_none());
    }
}
