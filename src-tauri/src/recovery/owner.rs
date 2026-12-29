//! Welk T8-Lan de herstelgegevens nu gebruikt. Er is een plek voor de hele pc, maar elke aangemelde
//! gebruiker kan een eigen T8-Lan hebben. Zonder dit zet de tweede bij zijn start de kaart terug
//! waarop de DHCP-server van de eerste nog draait, en wist hij diens gegevens.
//!
//! Het slot is een bestand in Program Files, waar alleen een beheerder iets kan maken. Een naam in het
//! geheugen van Windows (een mutex) kan elk programma bezet houden, en dan was er geen vangnet.

use super::rights::Rights;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_NONE, OPEN_ALWAYS,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Shell::FOLDERID_ProgramFiles;

/// Ook lezen mag niet: wie het bestand opent, kan het bezet houden.
const NOBODY_ELSE: PCWSTR = w!("D:P(A;;FA;;;SY)(A;;FA;;;BA)");

static OURS: Mutex<Option<Owner>> = Mutex::new(None);

/// Waarom wij de gegevens niet mogen gebruiken.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Een ander T8-Lan gebruikt ze nu.
    InUse,
    Failed(String),
}

/// Bestaat zolang dit T8-Lan de gegevens gebruikt. Daarna, ook na een crash, wist Windows het bestand.
struct Owner {
    _open: OwnedHandle,
}

impl Owner {
    fn claim(file: &Path) -> Result<Self, Refused> {
        let rights = Rights::new(NOBODY_ELSE).map_err(Refused::Failed)?;
        let attributes = rights.attributes();
        let flags = FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT;
        let name = HSTRING::from(file);
        // SAFETY: naam en rechten bestaan tijdens de aanroep; de uitkomst is alleen van ons.
        let opened = unsafe {
            CreateFileW(&name, GENERIC_WRITE.0, FILE_SHARE_NONE, Some(&attributes), OPEN_ALWAYS, flags, None)
        };
        match opened {
            // SAFETY: een geldige verwijzing die niemand anders sluit.
            Ok(handle) => Ok(Self { _open: unsafe { OwnedHandle::from_raw_handle(handle.0) } }),
            Err(e) if e.code() == ERROR_SHARING_VIOLATION.to_hresult() => Err(Refused::InUse),
            Err(e) => Err(Refused::Failed(e.message())),
        }
    }
}

/// Voor elke kopie van T8-Lan op deze pc dezelfde plek.
fn place() -> Option<PathBuf> {
    Some(crate::util::known_folder(&FOLDERID_ProgramFiles)?.join("T8-Lan-herstel.lock"))
}

/// Pak de gegevens, als wij ze niet al hebben.
pub fn claim() -> Result<(), Refused> {
    let mut ours = OURS.lock().unwrap_or_else(|e| e.into_inner());
    if ours.is_none() {
        let place = place().ok_or_else(|| Refused::Failed("Program Files".into()))?;
        *ours = Some(Owner::claim(&place)?);
    }
    Ok(())
}

pub fn is_ours() -> bool {
    OURS.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Gebruikt een ander T8-Lan ze nu? Voor wie geen beheerder is en het slot dus niet zelf kan proberen.
pub fn in_use() -> bool {
    let made = || place()?.metadata().ok()?.created().ok();
    // SAFETY: gewone vraag zonder argumenten.
    let running = Duration::from_millis(unsafe { GetTickCount64() });
    !is_ours() && made().is_some_and(|made| since_start(made, SystemTime::now(), running))
}

/// Alleen als de stroom uitvalt blijft het bestand liggen. Is het ouder dan de start van Windows, dan
/// gebruikt niemand het meer.
fn since_start(made: SystemTime, now: SystemTime, running: Duration) -> bool {
    now.duration_since(made).map_or(true, |age| age < running)
}

pub fn release() {
    *OURS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_admin() -> bool {
        unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool()
    }

    #[test]
    fn only_one_t8_lan_uses_the_leftovers() {
        let file = std::env::temp_dir().join(format!("t8-lan-proef-{}.lock", crate::util::pseudo_uuid()));
        let first = Owner::claim(&file).expect("niemand had hem");
        let second = Owner::claim(&file).err().expect("de tweede kreeg hem ook");
        // Een gewone gebruiker ziet niet eens dat hij in gebruik is.
        if is_admin() {
            assert_eq!(second, Refused::InUse);
        }
        drop(first);
        assert!(!file.exists(), "er blijft een bestand achter");
        assert!(Owner::claim(&file).is_ok(), "na afloop mag een ander");
    }

    /// Na een stroomuitval ligt het bestand er nog. Dan moet de kaart juist terug.
    #[test]
    fn a_file_from_before_the_power_cut_is_not_in_use() {
        let (now, hour) = (SystemTime::now(), Duration::from_secs(3600));
        assert!(since_start(now - hour, now, hour * 2));
        assert!(!since_start(now - hour * 3, now, hour * 2));
        assert!(since_start(now + hour, now, hour * 2), "klok verzet: liever niets vragen");
    }

    /// Wie het bestand niet mag openen, ziet wel dat het er is en van wanneer.
    #[test]
    fn everyone_sees_that_the_file_is_there() {
        let file = std::env::temp_dir().join(format!("t8-lan-proef-{}.lock", crate::util::pseudo_uuid()));
        let _ours = Owner::claim(&file).expect("niemand had hem");
        assert!(file.metadata().and_then(|m| m.created()).is_ok());
    }

    /// Zegt alleen iets zonder beheerdersrechten.
    #[test]
    fn an_ordinary_program_cannot_keep_it_from_us() {
        if is_admin() {
            eprintln!("overgeslagen: deze proef draait als beheerder");
            return;
        }
        let place = place().expect("Program Files");
        assert!(matches!(Owner::claim(&place), Err(Refused::Failed(_))));
        assert!(!place.exists());
    }
}
