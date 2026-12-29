//! Of een bestand een geldige handtekening van Turn8 heeft.

use super::wire::Held;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Security::Cryptography::{CertGetEnhancedKeyUsage, CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG, CTL_USAGE};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
    WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};

/// Het vaste nummer dat Microsoft aan Turn8.io BV gaf en in elk certificaat zet. De certificaten
/// zelf gelden maar een paar dagen, en een naam kan een ander bedrijf ook voeren.
const TURN8: &str = "1.3.6.1.4.1.311.97.245750187.69253136.249414911.275995887";

/// Haalt niets van internet: ook op een los netwerk moet dit meteen antwoord geven. Daarom kijken
/// we bewust niet of het certificaat is ingetrokken. Het pad in Program Files geldt daarnaast ook.
pub fn is_ours(file: &Held, path: &str) -> bool {
    let path = HSTRING::from(path);
    let mut about = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: file.0,
        ..Default::default()
    };
    let mut ask = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut about },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: alles waar `ask` naar wijst leeft tot het einde. De tweede aanroep ruimt op wat de
    // eerste bewaarde; daarna kijkt niemand er meer naar.
    unsafe {
        let valid = WinVerifyTrust(HWND::default(), &mut action, (&raw mut ask).cast()) == 0;
        let ours = valid && purposes(ask.hWVTStateData).iter().any(|p| p == TURN8);
        ask.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(HWND::default(), &mut action, (&raw mut ask).cast());
        ours
    }
}

/// De doelen in het certificaat van wie tekende.
///
/// # Safety
/// `state` komt van een gelukte controle die nog niet is opgeruimd.
unsafe fn purposes(state: HANDLE) -> Vec<String> {
    unsafe {
        let data = WTHelperProvDataFromStateData(state);
        if data.is_null() {
            return Vec::new();
        }
        let signer = WTHelperGetProvSignerFromChain(data, 0, false, 0);
        if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
            return Vec::new();
        }
        let certificate = (*(*signer).pasCertChain).pCert;
        let flags = CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG.0;
        let mut bytes = 0;
        if CertGetEnhancedKeyUsage(certificate, flags, None, &mut bytes).is_err() {
            return Vec::new();
        }
        // In stukken van acht bytes, want er staan verwijzingen in.
        let mut room = vec![0u64; (bytes as usize).max(size_of::<CTL_USAGE>()).div_ceil(8)];
        let list = room.as_mut_ptr().cast::<CTL_USAGE>();
        if CertGetEnhancedKeyUsage(certificate, flags, Some(list), &mut bytes).is_err() || (*list).rgpszUsageIdentifier.is_null() {
            return Vec::new();
        }
        let all = std::slice::from_raw_parts((*list).rgpszUsageIdentifier, (*list).cUsageIdentifier as usize);
        all.iter().filter_map(|p| p.to_string().ok()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::process::open_to_check;
    use super::*;

    fn check(path: &str) -> Option<bool> {
        open_to_check(path).map(|file| is_ours(&file, path))
    }

    #[test]
    fn only_a_signature_of_turn8_counts() {
        // Zonder handtekening: deze proef zelf.
        assert_eq!(check(&std::env::current_exe().unwrap().to_string_lossy()), Some(false));
        // Geldig getekend, maar door een ander: Edge staat op elke Windows 11.
        assert_ne!(check(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"), Some(true));
        assert_eq!(check(r"C:\Windows\System32\cmd.exe"), Some(false));
    }

    /// Leest alleen. Zonder T8-Lan op de pc valt er niets te vergelijken.
    #[test]
    fn the_installed_t8_lan_is_ours() {
        match check(r"C:\Program Files\T8-Lan\T8-Lan.exe") {
            Some(ours) => assert!(ours),
            None => eprintln!("overgeslagen: T8-Lan staat niet op deze pc"),
        }
    }
}
