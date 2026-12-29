//! Rechten op wat T8-Lan zelf maakt (de sleutels met herstelgegevens en die van de dienst, het
//! slotbestand, de pipes), en of alleen beheer in een sleutel kan schrijven. Wat er in die sleutels
//! staat, voert een beheerder of de dienst uit; wat een gewoon programma kan schrijven telt dus niet.

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL, NO_ERROR};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    GetSecurityInfo, SDDL_REVISION_1, SE_OBJECT_TYPE, SE_REGISTRY_KEY,
};
use windows::Win32::Security::{
    DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
};
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, KEY_READ};

/// Schrijven: Windows zelf (SY) en beheerders (BA). Gewone gebruikers (BU) mogen alleen lezen.
pub const ADMINS_ONLY: PCWSTR = w!("O:BAG:BAD:P(A;;KA;;;SY)(A;;KA;;;BA)(A;;KR;;;BU)");

/// SY, BA en TrustedInstaller, waarmee Windows zijn eigen onderdelen beheert.
const MANAGERS: [&str; 3] = ["SY", "BA", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"];

/// Rechten voor een nieuwe sleutel.
pub struct Rights(PSECURITY_DESCRIPTOR);

impl Rights {
    pub fn new(text: PCWSTR) -> Result<Self, String> {
        let mut made = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `text` eindigt op een nul en `made` is een geldige plek voor de uitkomst.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(text, SDDL_REVISION_1, &mut made, None) }
            .map_err(|e| e.message())?;
        Ok(Self(made))
    }

    /// Alleen geldig zolang deze `Rights` bestaat.
    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.0.0, ..Default::default() }
    }
}

impl Drop for Rights {
    fn drop(&mut self) {
        // SAFETY: Windows gaf dit blok aan ons, en niemand gebruikt het hierna nog.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// `true` als alleen beheer in deze sleutel kan schrijven. `false` ook als dat niet te zien is.
pub fn admins_only(root: HKEY, key: PCWSTR) -> bool {
    text(root, key).is_some_and(|rights| only_managers_write(&rights))
}

/// De eigenaar en de rechten van een sleutel, zoals Windows ze opschrijft.
pub fn text(root: HKEY, key: PCWSTR) -> Option<String> {
    let mut open = HKEY::default();
    // SAFETY: `open` is een geldige plek, en we sluiten hem een keer.
    unsafe {
        if RegOpenKeyExW(root, key, None, KEY_READ, &mut open) != NO_ERROR {
            return None;
        }
        let text = of(HANDLE(open.0), SE_REGISTRY_KEY);
        let _ = RegCloseKey(open);
        text
    }
}

/// Hetzelfde voor iets dat al open is.
pub fn of(open: HANDLE, kind: SE_OBJECT_TYPE) -> Option<String> {
    let what = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let (mut found, mut words) = (PSECURITY_DESCRIPTOR::default(), PWSTR::null());
    // SAFETY: elke uitkomst heeft een geldige plek; wat Windows aan ons geeft, geven we een keer terug.
    unsafe {
        let code = GetSecurityInfo(open, kind, what, None, None, None, None, Some(&mut found));
        if code != NO_ERROR {
            return None;
        }
        let found = Rights(found);
        ConvertSecurityDescriptorToStringSecurityDescriptorW(found.0, SDDL_REVISION_1, what, &mut words, None).ok()?;
        let text = words.to_string().ok();
        LocalFree(Some(HLOCAL(words.0.cast())));
        text
    }
}

/// Bijvoorbeeld `O:BAD:P(A;;KA;;;SY)(A;;KR;;;BU)`: eigenaar BA, SY mag alles (KA), BU mag lezen (KR).
/// Wat we niet herkennen, telt als "een ander kan schrijven".
fn only_managers_write(text: &str) -> bool {
    let Some((owner, list)) = text.strip_prefix("O:").and_then(|t| t.split_once("D:")) else { return false };
    let mut rules = list.split('(').skip(1).peekable();
    // Een eigenaar kan de rechten altijd veranderen. Zonder regels: niet te beoordelen.
    MANAGERS.contains(&owner)
        && rules.peek().is_some()
        && rules.all(|rule| {
            match rule.trim_end_matches(')').split(';').collect::<Vec<_>>()[..] {
                ["D", ..] => true,
                // CO is wie een nieuwe sleutel maakt; op deze sleutel zelf is dat niemand.
                ["A", _, rights, _, _, who] => rights == "KR" || who == "CO" || MANAGERS.contains(&who),
                _ => false,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    #[test]
    fn only_management_may_write() {
        let ours = unsafe { ADMINS_ONLY.to_string() }.unwrap().replace("G:BA", "");
        for good in [ours.as_str(), "O:SYD:AI(A;CI;KA;;;CO)(A;CIID;KA;;;BA)(A;;KR;;;AC)", "O:BAD:(D;;KA;;;WD)(A;;KR;;;BU)"] {
            assert!(only_managers_write(good), "{good}");
        }
        for bad in [
            "O:BAD:P(A;;KA;;;SY)(A;;KA;;;BU)",
            "O:BAD:P(A;;KA;;;SY)(A;;KRKW;;;BU)",
            "O:BAD:P(A;;KA;;;SY)(A;;CCDCLCSWRP;;;S-1-5-21-1-2-3-1001)",
            // De eigenaar is een gewone gebruiker.
            "O:S-1-5-21-1-2-3-1001D:P(A;;KA;;;SY)",
            // Geen regels betekent hier: iedereen mag alles.
            "O:BAD:NO_ACCESS_CONTROL",
            "D:P(A;;KA;;;SY)",
            "",
        ] {
            assert!(!only_managers_write(bad), "{bad}");
        }
    }

    /// Leest alleen, op de pc zelf. Onder SOFTWARE maakt T8-Lan zijn sleutel.
    #[test]
    fn windows_keeps_the_place_for_management() {
        assert!(admins_only(HKEY_LOCAL_MACHINE, w!("SOFTWARE")));
        assert!(!admins_only(HKEY_CURRENT_USER, w!("Software")));
        assert!(!admins_only(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\T8-Lan-bestaat-niet")));
    }
}
