//! `settings.json` lezen en schrijven zonder iets stil kwijt te raken.
//!
//! - **Stroom weg:** eerst helemaal naar schijf in een los bestand, dan pas in een keer op zijn plek.
//! - **Toch kapot:** de vorige versie staat ernaast. Klopt een veld niet, dan blijft de rest staan. Het
//!   kapotte bestand bewaren we, want namen en regels zijn er vaak nog uit te halen.
//! - **Twee keer T8-Lan met dezelfde instellingen** (dezelfde gebruiker, twee sessies): een slot op
//!   schijf, want een slot in het geheugen ziet de ander niet.
//! - **Een koppeling naar een andere plek:** weigeren, zie [`folder`](super::folder).

use super::folder::{self, Folder};
use super::Settings;
use serde_json::Value;
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Zo lang wachten we als een ander T8-Lan net aan het bewaren is.
const PATIENCE: Duration = Duration::from_secs(3);

/// Kapotte bestanden zijn er om iets uit terug te halen, maar het wachtwoord van de hotspot staat er
/// ook in. Dus niet meer en niet langer dan nodig.
const BROKEN_MAX: usize = 3;
const BROKEN_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Wat er in het bestand stond.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Whole,
    /// Nog nooit iets bewaard.
    New,
    /// Kapot; dit is de vorige versie.
    Previous,
    /// Kapot of deels kapot; wat niet te lezen was staat op de standaard.
    Partly,
}

impl State {
    pub fn is_damaged(self) -> bool {
        matches!(self, Self::Previous | Self::Partly)
    }
}

/// Lezen, zonder iets te schrijven. Een fout betekent: er staat iets, maar we kunnen er nu niet bij.
/// Dan nooit de standaard teruggeven, want die zou bij de volgende wijziging alles overschrijven.
pub fn read(path: &Path) -> Result<(Settings, State), String> {
    let folder = match enter(path) {
        Ok(folder) => folder,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Settings::default(), State::New)),
        Err(e) => return Err(not_read(&e)),
    };
    read_in(&inside(&folder, path))
}

/// De map van `path`, geopend.
fn enter(path: &Path) -> std::io::Result<Folder> {
    Folder::open(path.parent().ok_or(ErrorKind::NotFound)?)
}

/// `path` met het echte pad van de geopende map.
fn inside(folder: &Folder, path: &Path) -> PathBuf {
    folder.path().join(path.file_name().unwrap_or_default())
}

fn read_in(path: &Path) -> Result<(Settings, State), String> {
    let raw = match folder::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Settings::default(), State::New)),
        Err(e) => return Err(not_read(&e)),
    };
    let found = understand(&raw);
    if let Some((settings, true)) = found {
        return Ok((settings, State::Whole));
    }
    if let Some((settings, _)) = found {
        return Ok((settings, State::Partly));
    }
    let previous = folder::read(&path.with_extension("vorige.json")).ok().and_then(|raw| understand(&raw));
    Ok(previous.map_or_else(|| (Settings::default(), State::Partly), |(settings, _)| (settings, State::Previous)))
}

/// De instellingen, en of alles klopte. `None` als het geen instellingen zijn.
fn understand(raw: &[u8]) -> Option<(Settings, bool)> {
    if let Ok(settings) = serde_json::from_slice(raw) {
        return Some((settings, true));
    }
    let Ok(Value::Object(found)) = serde_json::from_slice(raw) else { return None };
    let mut all = serde_json::to_value(Settings::default()).ok()?;
    for (key, value) in found {
        let Some(field) = all.get_mut(&key) else { continue };
        let standard = std::mem::replace(field, value);
        if serde_json::from_value::<Settings>(all.clone()).is_err() {
            all[&key] = standard;
        }
    }
    serde_json::from_value(all).ok().map(|settings| (settings, false))
}

/// Lezen, wijzigen en schrijven als een stap, ook als er nog een T8-Lan draait.
pub fn update(path: &Path, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| not_saved(&e))?;
    }
    let folder = enter(path).map_err(|e| not_saved(&e))?;
    let path = &inside(&folder, path);
    let _lock = lock(path, PATIENCE)?;
    folder.is_still_plain().map_err(|e| not_saved(&e))?;
    let (mut settings, state) = read_in(path)?;
    let before = serde_json::to_value(&settings).map_err(crate::text::unexpected)?;
    change(&mut settings);
    // Niets veranderd: niet schrijven, anders is de vorige versie gelijk aan deze.
    let same = serde_json::to_value(&settings).map_err(crate::text::unexpected)? == before;
    if !same || state.is_damaged() {
        write(path, &settings, state).map_err(|e| not_saved(&e))?;
    }
    Ok(settings)
}

/// Te oude en te veel kapotte bestanden weg. Bij elke start; lukt het niet, dan de volgende keer.
pub fn tidy(path: &Path) {
    let Ok(folder) = enter(path) else { return };
    let Ok(files) = fs::read_dir(folder.path()) else { return };
    let mut broken: Vec<_> = files
        .flatten()
        .filter(|f| f.file_name().to_string_lossy().starts_with("settings.kapot"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    broken.sort_by_key(|(saved, _)| std::cmp::Reverse(*saved));
    let too_old = |saved: SystemTime| saved.elapsed().is_ok_and(|age| age > BROKEN_AGE);
    for (i, (saved, file)) in broken.into_iter().enumerate() {
        if i >= BROKEN_MAX || too_old(saved) {
            let _ = fs::remove_file(file);
        }
    }
}

/// Windows laat het slot los zodra het bestand dichtgaat, ook als T8-Lan crasht.
fn lock(path: &Path, patience: Duration) -> Result<File, String> {
    let file = folder::open_lock(&path.with_extension("lock")).map_err(|e| not_saved(&e))?;
    let begun = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if begun.elapsed() < patience => std::thread::sleep(Duration::from_millis(20)),
            Err(TryLockError::WouldBlock) => return Err(not_saved(&ErrorKind::WouldBlock.into())),
            Err(TryLockError::Error(e)) => return Err(not_saved(&e)),
        }
    }
}

fn write(path: &Path, settings: &Settings, state: State) -> std::io::Result<()> {
    if state.is_damaged() {
        let broken = path.with_extension(format!("kapot-{}.json", crate::util::now_ms()));
        folder::put(&broken, &folder::read(path)?)?;
    } else if state == State::Whole {
        // Alleen een versie die klopt wordt de vorige.
        folder::put(&path.with_extension("vorige.json"), &folder::read(path)?)?;
    }
    let new = path.with_extension("json.tmp");
    folder::put(&new, &serde_json::to_vec_pretty(settings)?)?;
    fs::rename(&new, path)
}

fn not_read(e: &std::io::Error) -> String {
    say!(
        "T8-Lan kan zijn instellingen nu niet lezen. Probeer het zo nog eens. ({e})",
        "T8-Lan cannot read its settings right now. Try again in a moment. ({e})"
    )
}

fn not_saved(e: &std::io::Error) -> String {
    say!(
        "T8-Lan kan zijn instellingen niet opslaan. Controleer of de schijf niet vol is. ({e})",
        "T8-Lan cannot save its settings. Check that the disk is not full. ({e})"
    )
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
