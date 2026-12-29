//! Sneltoetsen die overal in Windows werken.

use crate::settings::{self, Settings};
use crate::switching;
use std::str::FromStr;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

fn parse_shortcut(s: &str) -> Option<Shortcut> {
    Shortcut::from_str(s).ok()
}

/// Re-register the configured hotkeys. Unregisters everything first. Geeft de toetsen terug
/// die niet lukten, meestal omdat een ander programma ze al gebruikt.
pub fn apply_hotkeys(app: &AppHandle, s: &Settings) -> Vec<String> {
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

/// Called from the global-shortcut handler: figure out which hotkey fired.
pub fn handle_shortcut(app: &AppHandle, fired: &Shortcut) {
    let s = settings::load(app).unwrap_or_default();
    let dhcp = parse_shortcut(&s.hotkey_dhcp);
    let stat = parse_shortcut(&s.hotkey_static);

    if dhcp.as_ref() == Some(fired) {
        if let Some(name) = switching::selected_adapter_name(app) {
            let app = app.clone();
            std::thread::spawn(move || switching::do_dhcp(&app, &name, "hotkey"));
        } else {
            switching::fail(app, "hotkey", switching::no_card_chosen());
        }
    } else if stat.as_ref() == Some(fired) {
        if switching::selected_adapter_name(app).is_none() {
            switching::fail(app, "hotkey", switching::no_card_chosen());
        } else if let Some((name, ip)) = switching::last_static_ip(app) {
            let app = app.clone();
            std::thread::spawn(move || switching::do_static(&app, &name, &ip, "hotkey"));
        } else {
            switching::fail(app, "hotkey", say!(
                "Op deze kaart is nog geen statisch IP gebruikt. Stel er eerst een in op het tabblad Adapter.",
                "No static IP has been used on this card yet. Set one on the Adapter tab first."
            ));
        }
    }
}

#[tauri::command]
pub fn update_hotkeys(app: AppHandle, changes: settings::Changes) -> Result<Vec<String>, String> {
    let settings = settings::change(&app, changes)?;
    Ok(apply_hotkeys(&app, &settings))
}
