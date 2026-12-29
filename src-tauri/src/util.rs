//! Kleine, modulebrede helpers zonder eigen domein.

use std::path::{Component, Path, PathBuf};
use tauri::async_runtime::JoinHandle;
use windows::core::GUID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use tokio::sync::Mutex as TokioMutex;

/// Huidige tijd in milliseconden sinds de UNIX-epoch (0 als de klok vóór 1970 staat).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Een MAC-adres als tekst: "50:E5:38:00:00:01".
pub fn mac_text(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// Een geldig gevormde (8-4-4-4-12, hoofdletters) pseudo-UUID voor discovery-protocollen
/// (SADP, WS-Discovery). Geen crypto-eisen: uniek per aanroep is genoeg.
pub fn pseudo_uuid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    // SplitMix64-stap over tijd, teller en pid: goed verspreide bits.
    let mut z = nanos ^ n.rotate_left(32) ^ (std::process::id() as u64).rotate_left(17);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    let a = z ^ (z >> 31);
    let b = a.wrapping_mul(0x2545_F491_4F6C_DD1D).rotate_left(23) ^ nanos;
    // Versie 4 / variant 10xx-bits zetten zodat het als UUIDv4 oogt.
    let hi = (a & 0xFFFF_FFFF_FFFF_0FFF) | 0x0000_0000_0000_4000;
    let lo = (b & 0x3FFF_FFFF_FFFF_FFFF) | 0x8000_0000_0000_0000;
    format!(
        "{:08X}-{:04X}-{:04X}-{:04X}-{:012X}",
        hi >> 32,
        (hi >> 16) & 0xFFFF,
        hi & 0xFFFF,
        lo >> 48,
        lo & 0xFFFF_FFFF_FFFF
    )
}

/// Houdt precies één lopende achtergrondtaak vast en breekt een eventuele vorige
/// taak af bij vervanging. Gedeeld door de ping-loop ([`crate::commands::ping::PingController`])
/// en de SSID-watcher ([`crate::ssid_watcher::SsidWatcher`]).
pub struct AbortableTask {
    handle: TokioMutex<Option<JoinHandle<()>>>,
}

impl AbortableTask {
    pub fn new() -> Self {
        Self {
            handle: TokioMutex::new(None),
        }
    }

    /// Vervang de lopende taak; een eventuele vorige taak wordt afgebroken.
    pub async fn replace(&self, task: JoinHandle<()>) {
        let mut guard = self.handle.lock().await;
        if let Some(old) = guard.take() {
            old.abort();
        }
        *guard = Some(task);
    }

    /// Breek de lopende taak af, indien aanwezig.
    pub async fn abort(&self) {
        let mut guard = self.handle.lock().await;
        if let Some(h) = guard.take() {
            h.abort();
        }
    }
}

impl Default for AbortableTask {
    fn default() -> Self {
        Self::new()
    }
}

/// Kapotte varianten van een echt antwoord, voor de proeven op alles wat van het netwerk
/// komt: op elke plek afgekapt, een byte vervangen, of een lastig teken ertussen.
#[cfg(test)]
pub fn mangled(sample: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for at in 0..=sample.len() {
        let (head, tail) = sample.split_at(at);
        out.push(head.to_vec());
        for insert in ["%aé".as_bytes(), b"%\xff", b"\xff", b"\0", b"<", b">", b"%"] {
            out.push([head, insert, tail].concat());
            out.push([head, insert, tail.get(1..).unwrap_or_default()].concat());
        }
    }
    out
}

/// Een map van Windows zelf, niet uit een omgevingsvariabele die een ander kan zetten.
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: Windows geeft een tekst met nul aan het eind, die we na het kopiëren een keer vrijgeven.
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}

/// Staat dit in Program Files of Program Files (x86)? Daar schrijft alleen een beheerder, dus mogen de
/// dienst en de taak met hoogste rechten het starten; elders kan een gewoon programma het vervangen.
/// Zonder `..`, per padonderdeel, en zonder op hoofdletters te letten, net als Windows zelf.
pub fn in_program_files(path: &Path) -> bool {
    let plain = !path.components().any(|c| c == Component::ParentDir);
    plain && [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86].iter().filter_map(known_folder).any(|dir| inside(path, &dir))
}

fn inside(path: &Path, dir: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nooit iets starten met hoogste rechten uit een map waar een gewoon programma kan schrijven.
    #[test]
    fn only_program_files_counts() {
        let dir = known_folder(&FOLDERID_ProgramFiles).expect("Program Files");
        let x86 = known_folder(&FOLDERID_ProgramFilesX86).expect("Program Files (x86)");
        assert!(in_program_files(&dir.join(r"T8-Lan\T8-Lan-hulp.exe")));
        assert!(in_program_files(&x86.join(r"T8-Lan\T8-Lan.exe")));
        let upper = PathBuf::from(dir.join(r"T8-Lan\T8-Lan.exe").to_string_lossy().to_uppercase());
        assert!(in_program_files(&upper), "hoofdletters tellen niet, net als bij Windows");
        for bad in [
            PathBuf::from(r"D:\Downloads\T8-Lan-hulp.exe"),
            PathBuf::from(r"T8-Lan-hulp.exe"),
            PathBuf::from(r"Program Files\T8-Lan\T8-Lan.exe"),
            dir.join(r"..\Users\Public\T8-Lan-hulp.exe"),
            dir.join(r"T8-Lan\..\..\Users\Public\T8-Lan.exe"),
            PathBuf::from(format!(r"{}-na\T8-Lan-hulp.exe", dir.display())),
            PathBuf::from(format!(r"{} Kwaad\T8-Lan.exe", dir.display())),
            std::env::current_exe().unwrap(),
        ] {
            assert!(!in_program_files(&bad), "{}", bad.display());
        }
    }

    #[test]
    fn pseudo_uuid_has_uuid_shape_and_is_unique() {
        let a = pseudo_uuid();
        let b = pseudo_uuid();
        assert_ne!(a, b);
        let parts: Vec<&str> = a.split('-').collect();
        assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert!(a.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        assert!(parts[2].starts_with('4'));
    }
}
