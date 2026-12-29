//! De lijst van het hulpdeel op schijf: wat nog terug moet, en wat er is gebeurd.
//!
//! In HKLM, waar alleen beheer kan schrijven en iedereen kan lezen: het venster laat er bij de
//! start uit zien wat er is gewijzigd. Elke regel gaat ook naar het logboek van Windows, want deze
//! lijst is kort. Alleen het hulpdeel schrijft hier, dus na het laden is het geheugen de waarheid.

use super::work::{Entry, Journal, Open};
use super::{eventlog, scm};
use crate::recovery::rights;
use crate::recovery::store::Place;
use serde::{Deserialize, Serialize};
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

pub const PLACE: Place =
    Place { root: HKEY_LOCAL_MACHINE, key: w!("SOFTWARE\\T8-Lan-Hulp"), rights: rights::ADMINS_ONLY };
const PENDING: PCWSTR = w!("Pending");
const LIST: PCWSTR = w!("Changes");
/// Zoveel regels bewaren we; de oudste gaan eruit.
const KEEP: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Pending {
    open: Vec<Open>,
    sharing: bool,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.open.is_empty() && !self.sharing
    }
}

/// Heeft de dienst iets openstaan? Lezen mag iedereen; wat een gewoon programma er zelf in kon
/// zetten telt niet.
pub fn anything_open() -> bool {
    open_at(PLACE)
}

fn open_at(place: Place) -> bool {
    rights::admins_only(place.root, place.key)
        && place.read(PENDING).and_then(|text| serde_json::from_str::<Pending>(&text).ok()).is_some_and(|p| !p.is_empty())
}

/// Bij het verwijderen van T8-Lan.
pub fn remove() -> Result<(), String> {
    PLACE.remove()
}

/// Een regel in de lijst, met de tijd erbij.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub at_ms: i64,
    pub entry: Entry,
}

/// Wat er buiten de lijst zelf moet gebeuren; in de proeven nagebootst.
pub struct Around {
    /// Laat Windows de dienst bij het opstarten starten, of niet meer.
    pub at_boot: Box<dyn Fn(bool) -> bool>,
    /// Een regel in het logboek van Windows.
    pub tell: Box<dyn Fn(&str)>,
}

pub struct Disk {
    place: Place,
    around: Around,
    pending: Pending,
    list: Vec<Listed>,
}

impl Disk {
    pub fn of_service() -> Result<Self, String> {
        let at_boot = |on| scm::at_boot(super::SERVICE, on).is_ok();
        Self::load(PLACE, Around { at_boot: Box::new(at_boot), tell: Box::new(eventlog::change) })
    }

    /// Alleen wat een gewoon programma niet kon schrijven telt. De rest gooien we weg; daarna
    /// ontstaat de sleutel met de goede rechten. Lukt dat niet, dan mag de dienst niet beginnen.
    fn load(place: Place, around: Around) -> Result<Self, String> {
        if !rights::admins_only(place.root, place.key) {
            place.remove()?;
        }
        Ok(Self::read(place, around))
    }

    fn read(place: Place, around: Around) -> Self {
        let text = |value| place.read(value).unwrap_or_default();
        let (pending, list) = (text(PENDING), text(LIST));
        let pending = serde_json::from_str(&pending).unwrap_or_else(|_| {
            if !pending.is_empty() {
                (around.tell)("pending changes are unreadable and will not be undone");
            }
            Pending::default()
        });
        Self { place, around, pending, list: serde_json::from_str(&list).unwrap_or_default() }
    }

    /// Eerst Windows laten weten dat we bij het opstarten nodig zijn, dan pas opschrijven: valt de
    /// stroom ertussen uit, dan start de dienst hooguit een keer voor niets.
    fn save(&mut self, next: Pending) -> bool {
        if !next.is_empty() && self.pending.is_empty() && !(self.around.at_boot)(true) {
            return false;
        }
        let text = serde_json::to_string(&next).unwrap_or_default();
        let stored = !text.is_empty() && self.place.write(PENDING, &text).is_ok();
        if stored {
            self.pending = next;
        }
        if self.pending.is_empty() {
            (self.around.at_boot)(false);
        }
        stored
    }
}

impl Journal for Disk {
    fn open(&self) -> Vec<Open> {
        self.pending.open.clone()
    }

    fn remember(&mut self, open: Open) -> bool {
        let mut next = self.pending.clone();
        next.open.retain(|o| o.luid != open.luid);
        next.open.push(open);
        self.save(next)
    }

    /// In het geheugen altijd weg, ook als schrijven niet lukt: anders zet dit gesprek straks iets
    /// terug wat de gebruiker net zelf koos.
    fn forget(&mut self, luid: u64) {
        self.pending.open.retain(|o| o.luid != luid);
        if !self.save(self.pending.clone()) {
            (self.around.tell)("a finished change could not be removed from the list");
        }
    }

    fn sharing(&self) -> bool {
        self.pending.sharing
    }

    fn note_sharing(&mut self, on: bool) -> bool {
        self.save(Pending { sharing: on, ..self.pending.clone() })
    }

    fn log(&mut self, entry: Entry) {
        (self.around.tell)(&describe(&entry));
        self.list.push(Listed { at_ms: crate::util::now_ms(), entry });
        let old = self.list.len().saturating_sub(KEEP);
        self.list.drain(..old);
        let text = serde_json::to_string(&self.list).unwrap_or_default();
        if text.is_empty() || self.place.write(LIST, &text).is_err() {
            (self.around.tell)("the list of changes could not be written");
        }
    }
}

/// Voor de beheerder die in het logboek van Windows kijkt. Engels, zoals daar gebruikelijk is.
fn describe(entry: &Entry) -> String {
    let Entry { caller, action, luid, was, now, result } = entry;
    let action = action.map_or_else(|| "request".to_string(), |a| format!("{a:?}"));
    let mut text = format!("{action}: {}\nprogram: {}\nuser: {}", result.map_or_else(|e| format!("failed, {e:?}"), |()| "done".into()), caller.program, caller.user);
    if let Some(luid) = luid {
        text += &format!("\nadapter: {luid}");
    }
    for (what, config) in [("before", was), ("after", now)] {
        if let Some(c) = config {
            let address = c.fixed.map_or_else(|| "automatic".into(), |f| format!("{} mask {} gateway {:?}", f.ip, f.mask, f.gateway));
            text += &format!("\n{what}: {address}, dns {:?}", c.dns);
        }
    }
    text
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
