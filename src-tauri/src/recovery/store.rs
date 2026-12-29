//! Een sleutel in het register met teksten erin, met rechten die we zelf zetten.

use super::rights::Rights;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegFlushKey, RegGetValueW, RegSetKeyValueW, HKEY, KEY_WRITE,
    REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};

/// Waar het staat. In de proeven een andere plek, zodat ze de echte niet raken.
#[derive(Clone, Copy)]
pub struct Place {
    pub root: HKEY,
    pub key: PCWSTR,
    /// De rechten waarmee een nieuwe sleutel ontstaat.
    pub rights: PCWSTR,
}

impl Place {
    /// `None` als het er niet staat of niet te lezen is.
    pub fn read(self, value: PCWSTR) -> Option<String> {
        let mut bytes = 0u32;
        // SAFETY: eerst alleen vragen hoe lang het is, daarna schrijft Windows hooguit zoveel.
        unsafe {
            let ask = |into, bytes| RegGetValueW(self.root, self.key, value, RRF_RT_REG_SZ, None, into, Some(bytes));
            ask(None, &mut bytes).ok().ok()?;
            let mut raw = vec![0u16; bytes as usize / 2 + 1];
            bytes = (raw.len() * 2) as u32;
            ask(Some(raw.as_mut_ptr().cast()), &mut bytes).ok().ok()?;
            let text = String::from_utf16_lossy(&raw[..bytes as usize / 2]);
            Some(text.trim_end_matches('\0').to_string())
        }
    }

    pub fn write(self, value: PCWSTR, text: &str) -> Result<(), String> {
        let text = HSTRING::from(text);
        let rights = Rights::new(self.rights)?;
        let attributes = rights.attributes();
        let mut key = HKEY::default();
        // SAFETY: alle verwijzingen leven tot na de aanroepen, en we sluiten `key` een keer.
        unsafe {
            checked(RegCreateKeyExW(
                self.root, self.key, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE,
                Some(&attributes), &mut key, None,
            ))?;
            // Met de afsluitende nul erbij; die staat achter elke HSTRING.
            let size = (text.len() as u32 + 1) * 2;
            let stored = RegSetKeyValueW(key, PCWSTR::null(), value, REG_SZ.0, Some(text.as_ptr().cast()), size);
            // Meteen naar schijf, want dit is er juist voor als de stroom uitvalt.
            let _ = RegFlushKey(key);
            let _ = RegCloseKey(key);
            checked(stored)
        }
    }

    /// De hele sleutel weg; een ontbrekende sleutel is geen fout.
    pub fn remove(self) -> Result<(), String> {
        // SAFETY: gewone aanroep; `key` eindigt op een nul.
        let gone = unsafe { RegDeleteKeyW(self.root, self.key) };
        if gone == ERROR_FILE_NOT_FOUND { Ok(()) } else { checked(gone) }
    }
}

fn checked(code: WIN32_ERROR) -> Result<(), String> {
    code.ok().map_err(|e| e.message())
}
