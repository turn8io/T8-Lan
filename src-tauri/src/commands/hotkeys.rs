//! Sneltoetsen die overal in Windows werken.

use crate::settings::{self, Settings};
use crate::switching;
use std::str::FromStr;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

fn parse_shortcut(s: &str) -> Option<Shortcut> {
    Shortcut::from_str(s).ok()
}

/// Langer is geen gewone toets; zo past de hele toets ook altijd in de vraag aan de gebruiker.
const LONGEST: usize = 40;

/// Elke nieuwe sneltoets heeft Ctrl, Alt, Shift of Windows erbij. Zonder zou die ene letter in geen
/// enkel programma meer te typen zijn.
pub fn check(changes: &settings::Changes) -> Result<(), String> {
    for keys in ["hotkey_dhcp", "hotkey_static"].iter().filter_map(|name| changes.get(*name)) {
        let text = keys.as_str().unwrap_or_default();
        if text.len() > LONGEST || !parse_shortcut(text).is_some_and(|keys| !keys.mods.is_empty()) {
            return Err(say!(
                "{keys} kan geen sneltoets zijn. Kies een toets samen met Ctrl, Alt of Shift, bijvoorbeeld Ctrl+Alt+D.",
                "{keys} cannot be a hotkey. Choose a key together with Ctrl, Alt or Shift, for example Ctrl+Alt+D."
            ));
        }
    }
    Ok(())
}

/// Komt er een sneltoets bij die al op de andere wissel staat? Windows weigert de tweede dan, en dat
/// lijkt op een toets van een ander programma.
fn used_twice(now: &Settings, changes: &settings::Changes) -> bool {
    let keys = |name: &str, old: &str| parse_shortcut(changes.get(name).and_then(|keys| keys.as_str()).unwrap_or(old));
    ["hotkey_dhcp", "hotkey_static"].iter().any(|name| changes.contains_key(*name))
        && keys("hotkey_dhcp", &now.hotkey_dhcp) == keys("hotkey_static", &now.hotkey_static)
}

/// Zet de sneltoetsen uit de instellingen klaar. Geeft de toetsen terug die niet lukten, meestal
/// omdat een ander programma ze al gebruikt.
///
/// In een keer op de hoofddraad: de plugin houdt bij het afmelden zijn eigen slot vast terwijl hij
/// op die draad wacht. Vraagt [`pause_hotkeys`] daar net hetzelfde, dan wachten ze eeuwig op elkaar.
pub fn apply_hotkeys(app: &AppHandle, s: &Settings) -> Vec<String> {
    let (done, wait) = std::sync::mpsc::channel();
    let (handle, s) = (app.clone(), s.clone());
    let _ = app.run_on_main_thread(move || {
        let _ = done.send(register(&handle, &s));
    });
    // Geen antwoord: T8-Lan sluit net af.
    wait.recv().unwrap_or_default()
}

fn register(app: &AppHandle, s: &Settings) -> Vec<String> {
    let manager = app.global_shortcut();
    let _ = manager.unregister_all();
    if !s.global_hotkey_enabled {
        return Vec::new();
    }
    [&s.hotkey_dhcp, &s.hotkey_static]
        .into_iter()
        .filter(|keys| !parse_shortcut(keys).is_some_and(|sc| manager.register(sc).is_ok()))
        .cloned()
        .collect()
}

/// Sneltoetsen even uit terwijl de gebruiker een nieuwe vastlegt; anders voert de oude
/// toets meteen de wissel uit.
#[tauri::command]
pub fn pause_hotkeys(app: AppHandle, paused: bool) -> Result<(), String> {
    if paused {
        return app.global_shortcut().unregister_all().map_err(crate::text::unexpected);
    }
    apply_hotkeys(&app, &settings::load(&app)?);
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Action {
    Dhcp,
    Static,
}

fn action_for(s: &Settings, fired: &Shortcut) -> Option<Action> {
    let is = |keys: &str| parse_shortcut(keys).as_ref() == Some(fired);
    if is(&s.hotkey_dhcp) {
        Some(Action::Dhcp)
    } else {
        is(&s.hotkey_static).then_some(Action::Static)
    }
}

/// Het laatst gebruikte vaste adres van deze kaart.
fn last_static_ip(s: &Settings, card: &str) -> Option<String> {
    s.recent_ips_by_adapter.get(card)?.first().map(|r| r.ip.clone())
}

/// Een sneltoets is ingedrukt. Zonder leesbare instellingen gebeurt er niets, met een melding: de
/// standaardtoetsen kunnen net andersom staan dan de gebruiker koos.
pub fn handle_shortcut(app: &AppHandle, fired: &Shortcut) {
    let fail = |msg| switching::fail(app, "hotkey", msg);
    let s = match settings::load(app) {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    let Some(action) = action_for(&s, fired) else { return };
    let Some(card) = s.selected_adapter.as_ref().map(|r| r.friendly_name.clone()) else {
        return fail(switching::no_card_chosen());
    };
    let handle = app.clone();
    match action {
        Action::Dhcp => {
            std::thread::spawn(move || switching::do_dhcp(&handle, &card, "hotkey"));
        }
        Action::Static => {
            let Some(ip) = last_static_ip(&s, &card) else {
                return fail(say!(
                    "Op deze kaart is nog geen statisch IP gebruikt. Stel er eerst een in op het tabblad Adapter.",
                    "No static IP has been used on this card yet. Set one on the Adapter tab first."
                ));
            };
            std::thread::spawn(move || switching::do_static(&handle, &card, &ip, "hotkey"));
        }
    }
}

#[tauri::command(async)]
pub fn update_hotkeys(app: AppHandle, changes: settings::Changes) -> Result<Vec<String>, String> {
    check(&changes)?;
    if used_twice(&settings::load(&app)?, &changes) {
        return Err(say!(
            "Deze toets staat al op de andere wissel. Kies een andere.",
            "This key is already used for the other switch. Choose another one."
        ));
    }
    // Alleen het venster schrijft deze velden, dus er is niets om mee te vergelijken.
    let settings = settings::change(&app, changes, &settings::Changes::new())?
        .ok_or_else(|| crate::text::unexpected("hotkeys"))?;
    Ok(apply_hotkeys(&app, &settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::RecentIp;
    use crate::test_app::app;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    /// Het venster legt een toets vast (op de hoofddraad) terwijl een andere draad ze bewaart. Zakt dit,
    /// dan stond ook het echte venster stil. De toetsen bestaan op geen gewoon toetsenbord.
    #[test]
    fn saving_and_recording_hotkeys_never_wait_for_each_other() {
        const ROUNDS: usize = 300;
        let app = app();
        let s = Settings {
            global_hotkey_enabled: true,
            hotkey_dhcp: "Control+Alt+Shift+F22".into(),
            hotkey_static: "Control+Alt+Shift+F23".into(),
            ..Settings::default()
        };
        let (done, wait) = channel();
        let (window, keys, recorded) = (app.clone(), s.clone(), done.clone());
        std::thread::spawn(move || {
            for _ in 0..ROUNDS {
                let (window_again, keys, recorded) = (window.clone(), keys.clone(), recorded.clone());
                let _ = window.run_on_main_thread(move || {
                    let _ = recorded.send(apply_hotkeys(&window_again, &keys));
                });
                std::thread::yield_now();
            }
        });
        std::thread::spawn(move || {
            for _ in 0..ROUNDS {
                let _ = done.send(apply_hotkeys(&app, &s));
            }
        });
        for round in 0..ROUNDS * 2 {
            let failed = wait.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| panic!("vastgelopen na {round} keer"));
            assert!(failed.is_empty(), "ten onrechte in gebruik gemeld: {failed:?}");
        }
    }

    #[test]
    fn the_default_hotkeys_can_be_registered() {
        let s = Settings::default();
        let keys = [parse_shortcut(&s.hotkey_dhcp), parse_shortcut(&s.hotkey_static)];
        assert!(keys.iter().all(Option::is_some), "{keys:?}");
        assert_ne!(keys[0], keys[1]);
    }

    #[test]
    fn a_hotkey_needs_ctrl_alt_or_shift() {
        let set = |keys: serde_json::Value| settings::Changes::from_iter([("hotkey_static".to_string(), keys)]);
        for bad in ["A", "KeyA", "F5", "Ctrl+Alt", "", "geen toets", &format!("{}KeyD", "Ctrl+".repeat(20))] {
            assert!(check(&set(bad.into())).is_err(), "{bad:?}");
            // Ook de opdracht zelf weigert, en bewaart niets.
            assert!(update_hotkeys(app(), set(bad.into())).is_err(), "{bad:?}");
            assert_ne!(settings::load(&app()).unwrap().hotkey_static, bad);
        }
        assert!(check(&set(5.into())).is_err());
        // Zoals het venster hem vastlegt, met de langste erbij.
        for good in ["Control+Alt+KeyS", "Shift+F5", "Super+KeyJ", "Control+Alt+Shift+Super+NumpadSubtract"] {
            assert_eq!(check(&set(good.into())), Ok(()), "{good}");
        }
    }

    #[test]
    fn one_key_cannot_do_both_switches() {
        let now = Settings::default();
        let set = |pairs: &[(&str, &str)]| settings::Changes::from_iter(pairs.iter().map(|(name, keys)| (name.to_string(), (*keys).into())));
        // Anders geschreven, maar dezelfde toets.
        let other = now.hotkey_static.to_lowercase();
        assert!(used_twice(&now, &set(&[("hotkey_dhcp", &now.hotkey_static)])));
        assert!(used_twice(&now, &set(&[("hotkey_dhcp", &other)])), "{other}");
        assert!(used_twice(&now, &set(&[("hotkey_dhcp", "Alt+F9"), ("hotkey_static", "Alt+F9")])));
        assert!(!used_twice(&now, &set(&[("hotkey_dhcp", &now.hotkey_static), ("hotkey_static", &now.hotkey_dhcp)])), "omwisselen mag");
        assert!(!used_twice(&now, &set(&[("hotkey_static", "Alt+F9")])));
        // Stonden ze al gelijk, dan moet uitzetten nog kunnen.
        let same = Settings { hotkey_dhcp: now.hotkey_static.clone(), ..Settings::default() };
        assert!(!used_twice(&same, &settings::Changes::from_iter([("global_hotkey_enabled".to_string(), false.into())])));
    }

    #[test]
    fn a_hotkey_does_what_the_user_chose() {
        let default = Settings::default();
        let swapped = Settings {
            hotkey_dhcp: default.hotkey_static.clone(),
            hotkey_static: default.hotkey_dhcp.clone(),
            ..Settings::default()
        };
        let fired = parse_shortcut(&default.hotkey_dhcp).unwrap();
        assert_eq!(action_for(&default, &fired), Some(Action::Dhcp));
        assert_eq!(action_for(&swapped, &fired), Some(Action::Static));
        let other = parse_shortcut("Control+Alt+Shift+F9").unwrap();
        assert_eq!(action_for(&default, &other), None);
    }

    #[test]
    fn the_static_hotkey_takes_the_newest_address_of_this_card() {
        let recent = |ip: &str| RecentIp { ip: ip.into(), label: None, last_used: None };
        let mut s = Settings::default();
        s.recent_ips_by_adapter.insert("Ethernet".into(), vec![recent("192.168.1.10"), recent("10.0.0.5")]);
        s.recent_ips_by_adapter.insert("Leeg".into(), Vec::new());
        assert_eq!(last_static_ip(&s, "Ethernet").as_deref(), Some("192.168.1.10"));
        assert_eq!(last_static_ip(&s, "Leeg"), None);
        assert_eq!(last_static_ip(&s, "Wi-Fi"), None);
    }
}
