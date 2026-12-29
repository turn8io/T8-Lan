//! Meldingen uit de kern in de taal van het venster: Nederlands, of anders Engels.
//!
//! Een melding zegt wat er mis is en wat de gebruiker kan doen. Een technische reden, zoals
//! de tekst van Windows zelf, staat er hooguit tussen haakjes achter.

use std::sync::atomic::{AtomicBool, Ordering};

static DUTCH: AtomicBool = AtomicBool::new(false);

/// `say!("Nederlands {naam}", "English {naam}")`, met namen van variabelen zoals bij `format!`.
macro_rules! say {
    ($nl:literal, $en:literal $(, $name:ident = $value:expr)* $(,)?) => {
        if $crate::text::is_dutch() { format!($nl $(, $name = $value)*) } else { format!($en $(, $name = $value)*) }
    };
}

pub fn is_dutch() -> bool {
    DUTCH.load(Ordering::Relaxed)
}

/// Volg de taalinstelling; elke keer dat de instellingen gelezen worden.
pub fn follow(setting: &str) {
    DUTCH.store(effective_lang(setting) == "nl", Ordering::Relaxed);
}

/// Effectieve UI-taal: de instelling, of bij "auto" de Windows-weergavetaal van de
/// gebruiker (zelfde bron als `navigator.language` in de webview).
pub fn effective_lang(setting: &str) -> &str {
    if setting != "auto" && !setting.is_empty() {
        return setting;
    }
    // SAFETY: eenvoudige Win32-aanroep zonder argumenten.
    let langid = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    match langid & 0x3FF {
        0x13 => "nl",
        0x07 => "de",
        0x0C => "fr",
        0x10 => "it",
        0x0A => "es",
        _ => "en",
    }
}

/// Een fout die niet hoort voor te komen en waar de gebruiker niets aan kan instellen.
pub fn unexpected(reason: impl std::fmt::Display) -> String {
    say!(
        "Er ging iets mis. Probeer het opnieuw, of start T8-Lan opnieuw. ({reason})",
        "Something went wrong. Try again, or restart T8-Lan. ({reason})"
    )
}

/// Voer een proef uit in een vaste taal. De taal geldt voor het hele programma, dus proeven die
/// ervan afhangen wachten op elkaar.
#[cfg(test)]
pub fn in_language<T>(lang: &str, test: impl FnOnce() -> T) -> T {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    follow(lang);
    test()
}

#[cfg(test)]
mod tests {
    #[test]
    fn own_choice_goes_before_the_language_of_windows() {
        assert_eq!(super::effective_lang("nl"), "nl");
        assert_eq!(super::effective_lang("de"), "de");
        assert_ne!(super::effective_lang("auto"), "auto");
    }

    #[test]
    fn messages_follow_the_language_and_other_languages_get_english() {
        let message = |lang| super::in_language(lang, || super::unexpected("x"));
        assert!(message("nl").starts_with("Er ging iets mis"));
        assert!(message("fr").starts_with("Something went wrong"));
        assert!(message("fr").ends_with("(x)"));
    }
}
