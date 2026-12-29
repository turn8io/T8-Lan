//! Wie praat er met het hulpdeel? Elk programma op de pc kan het proberen; alleen T8-Lan zelf mag
//! erin, en alleen van wie er achter het scherm zit.
//!
//! Dit is een extra laag, geen harde grens: een programma van dezelfde gebruiker kan zich in
//! T8-Lan nestelen. Daarom keurt het hulpdeel daarna ook elke vraag en elke kaart zelf.

use super::work::Caller;
use serde::{Deserialize, Serialize};

/// Wat Windows over de vrager zegt. Niets hiervan komt van de vrager zelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visitor {
    pub caller: Caller,
    /// Via het netwerk of een sessie op afstand.
    pub remote: bool,
    /// Dezelfde gebruiker als wie nu achter het scherm zit.
    pub at_screen: bool,
    /// Met een geldige handtekening van Turn8.io BV.
    pub signed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stranger {
    /// Windows zegt niet wie het is.
    Unknown,
    Remote,
    NotAtScreen,
    OtherProgram,
    NotSigned,
}

impl Visitor {
    /// `window` is het volle pad van T8-Lan in Program Files. Een andere schrijfwijze van
    /// hetzelfde pad weigeren we; Windows geeft altijd de gewone.
    pub fn check(&self, window: &str) -> Result<(), Stranger> {
        if self.remote {
            Err(Stranger::Remote)
        } else if !self.at_screen {
            Err(Stranger::NotAtScreen)
        } else if !self.caller.program.eq_ignore_ascii_case(window) {
            Err(Stranger::OtherProgram)
        } else if !self.signed {
            Err(Stranger::NotSigned)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const WINDOW: &str = r"C:\Program Files\T8-Lan\T8-Lan.exe";

    pub fn visitor(program: &str) -> Visitor {
        let caller = Caller { program: program.into(), user: "gebruiker".into() };
        Visitor { caller, remote: false, at_screen: true, signed: true }
    }

    #[test]
    fn only_the_window_itself_may_come_in() {
        let own = visitor(WINDOW);
        assert_eq!(own.check(WINDOW), Ok(()));
        assert_eq!(visitor(&WINDOW.to_uppercase()).check(WINDOW), Ok(()));
        for (other, reason) in [
            (Visitor { remote: true, ..own.clone() }, Stranger::Remote),
            (Visitor { at_screen: false, ..own.clone() }, Stranger::NotAtScreen),
            (Visitor { signed: false, ..own }, Stranger::NotSigned),
        ] {
            assert_eq!(other.check(WINDOW), Err(reason));
        }
        for program in [
            "",
            "T8-Lan.exe",
            r"D:\Downloads\T8-Lan.exe",
            r"C:\Program Files\T8-Lan\T8-Lan.exe.exe",
            r"C:\Program Files\T8-Lan\..\T8-Lan\T8-Lan.exe",
            r"C:\PROGRA~1\T8-Lan\T8-Lan.exe",
        ] {
            assert_eq!(visitor(program).check(WINDOW), Err(Stranger::OtherProgram), "{program}");
        }
    }
}
