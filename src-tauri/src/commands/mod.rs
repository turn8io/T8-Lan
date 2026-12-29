//! Wat het venster aan de kern kan vragen.

pub mod hotkeys;
pub mod ping;
pub mod server;

use crate::network::scan::{self, ScanEvent};
use crate::network::{adapter, ip, wifi, AdapterInfo, CurrentStatus, StatusState};
use crate::settings::{self, Settings};
use crate::switching::{self, PreviousConfig, UndoState};
use crate::text;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub fn get_adapters() -> Result<Vec<AdapterInfo>, String> {
    adapter::list_adapters()
}

#[tauri::command]
pub fn get_current_status(adapter_name: Option<String>) -> Result<CurrentStatus, String> {
    let adapters = adapter::list_adapters()?;
    let selected = match adapter_name {
        Some(name) => adapters.into_iter().find(|a| a.friendly_name == name),
        None => adapters
            .iter()
            .find(|a| a.is_up && a.current_ip.is_some())
            .cloned()
            .or_else(|| adapter::list_adapters().ok().and_then(|v| v.into_iter().next())),
    };

    let (state, message) = match &selected {
        Some(a) if !a.is_up => (StatusState::Error, "Adapter is down".into()),
        Some(a) if a.current_ip.is_none() && a.is_dhcp => {
            (StatusState::WaitingDhcp, "Wacht op DHCP lease...".into())
        }
        Some(a) if a.current_ip.is_none() => (StatusState::Error, "Geen IP toegekend".into()),
        Some(a) => (
            StatusState::Idle,
            if a.is_dhcp { "DHCP".into() } else { "Statisch".into() },
        ),
        None => (StatusState::Error, "Geen adapter gevonden".into()),
    };

    Ok(CurrentStatus {
        adapter: selected,
        state,
        message,
    })
}

#[tauri::command]
pub async fn dhcp_renew(adapter_name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || ip::renew_dhcp(&adapter_name))
        .await
        .map_err(text::unexpected)?
}

#[tauri::command]
pub async fn switch_to_dhcp(app: AppHandle, adapter_name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || switching::do_dhcp(&app, &adapter_name, "ui"))
        .await
        .map_err(text::unexpected)
}

#[tauri::command]
pub async fn switch_to_static(
    app: AppHandle,
    adapter_name: String,
    ip_addr: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || switching::do_static(&app, &adapter_name, &ip_addr, "ui"))
        .await
        .map_err(text::unexpected)
}

#[tauri::command]
pub fn check_ip_conflict(ip: String) -> Result<Option<String>, String> {
    ip::check_ip_conflict(&ip, None)
}

#[tauri::command]
pub async fn scan_devices(
    app: AppHandle,
    adapter_ip: String,
    subnet_mask: Option<String>,
    target: Option<String>,
) -> Result<(), String> {
    static SCANNING: Mutex<()> = Mutex::new(());
    // Een ongeldig subnet meteen terugmelden, vóór de scan start.
    let plan = scan::plan(&adapter_ip, subnet_mask.as_deref(), target.as_deref())?;
    tokio::task::spawn_blocking(move || {
        // Eén scan tegelijk: twee door elkaar mengen hun uitslag in dezelfde lijst.
        let Ok(_busy) = SCANNING.try_lock() else {
            return Err(say!(
                "Er loopt al een scan. Wacht tot die klaar is.",
                "A scan is already running. Wait until it is finished."
            ));
        };
        let emitter = app.clone();
        // Gevonden apparaten → "scan-device"; voortgang → "scan-progress"; iets waardoor
        // de scan minder vindt → "scan-warning" (een code die de UI vertaalt).
        scan::scan_devices(plan, move |ev| match ev {
            ScanEvent::Device(device) => {
                let _ = emitter.emit("scan-device", device);
            }
            ScanEvent::Progress { done, total } => {
                let _ = emitter.emit("scan-progress", (done, total));
            }
            ScanEvent::Warning(code) => {
                let _ = emitter.emit("scan-warning", code);
            }
        });
        // Sein einde-scan, zodat de UI de status kan afronden.
        let _ = app.emit("scan-done", ());
        Ok(())
    })
    .await
    .map_err(text::unexpected)?
}

#[tauri::command]
pub fn list_wifi_networks() -> Result<Vec<String>, String> {
    wifi::list_available_networks()
}

#[tauri::command]
pub fn load_settings(app: AppHandle) -> Result<Settings, String> {
    settings::load(&app)
}

#[tauri::command]
pub fn save_settings(app: AppHandle, changes: settings::Changes) -> Result<Settings, String> {
    let settings = settings::change(&app, changes)?;
    let _ = crate::tray::rebuild(&app);
    Ok(settings)
}

#[tauri::command]
pub fn has_undo(state: tauri::State<'_, Arc<UndoState>>) -> Option<PreviousConfig> {
    state.prev.lock().ok().and_then(|g| g.clone())
}

#[tauri::command]
pub fn has_redo(state: tauri::State<'_, Arc<UndoState>>) -> Option<PreviousConfig> {
    state.next.lock().ok().and_then(|g| g.clone())
}

/// Take the config from `from`, capture the current config into `to` (so the move
/// stays reversible), then apply the taken config. Shared by undo and redo, which
/// only differ in which slot they pop from and the message when it's empty.
fn restore_step(
    app: &AppHandle,
    from: &Mutex<Option<PreviousConfig>>,
    to: &Mutex<Option<PreviousConfig>>,
    nothing: String,
) -> Result<PreviousConfig, String> {
    let _turn = switching::take_turn()?;
    let mut slot = from.lock().map_err(text::unexpected)?;
    if let Some(cfg) = slot.as_ref() {
        switching::not_serving(app, &cfg.adapter_name)?;
    }
    let cfg = slot.take().ok_or(nothing)?;
    drop(slot);

    if let Some(cur) = switching::capture_current(&cfg.adapter_name) {
        if let Ok(mut g) = to.lock() {
            *g = Some(cur);
        }
    }

    switching::apply_config(app, &cfg)?;
    Ok(cfg)
}

#[tauri::command]
pub fn undo_last_switch(
    app: AppHandle,
    state: tauri::State<'_, Arc<UndoState>>,
) -> Result<PreviousConfig, String> {
    restore_step(
        &app,
        &state.prev,
        &state.next,
        say!(
            "Er is geen vorige instelling om terug te zetten.",
            "There is no previous setting to restore."
        ),
    )
}

#[tauri::command]
pub fn redo_last_switch(
    app: AppHandle,
    state: tauri::State<'_, Arc<UndoState>>,
) -> Result<PreviousConfig, String> {
    restore_step(
        &app,
        &state.next,
        &state.prev,
        say!(
            "Er is niets om opnieuw te doen.",
            "There is nothing to redo."
        ),
    )
}

// ---- SSID watcher ----

#[tauri::command]
pub async fn ssid_watcher_set_enabled(
    app: AppHandle,
    state: tauri::State<'_, Arc<crate::ssid_watcher::SsidWatcher>>,
    enabled: bool,
) -> Result<(), String> {
    let watcher = state.inner().clone();
    if enabled {
        crate::ssid_watcher::start(app, watcher).await;
    } else {
        crate::ssid_watcher::stop(watcher).await;
    }
    Ok(())
}

/// Alleen gewone webadressen: T8-Lan draait als beheerder, dus een bestand, programma of
/// ander schema mag hier nooit doorheen.
fn web_url(url: &str) -> Result<String, String> {
    tauri::Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.username().is_empty() && u.password().is_none())
        .map(String::from)
        .ok_or_else(|| say!(
            "Dit is geen geldig webadres.",
            "This is not a valid web address."
        ))
}

#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    let url = web_url(&url)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| say!(
            "De browser openen lukte niet. Kopieer het adres en open het zelf. ({e})",
            "Could not open the browser. Copy the address and open it yourself. ({e})"
        ))
}

// ---- App ----

/// Versie uit tauri.conf.json (één bron van waarheid; de UI en de update-check
/// gebruiken deze i.p.v. een hardcoded constante).
#[tauri::command]
pub fn get_app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Toon het hoofdvenster (bv. voor de update-melding terwijl de app verborgen in het
/// systeemvak draait), met dezelfde positionering als een tray-klik.
#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    crate::tray::show_main(&app, None);
}

// ---- Autostart ----

/// Zet autostart aan/uit: bewaart de instelling én (her)registreert/verwijdert de
/// Taakplanner-taak. Eerst de taak: lukt die niet, dan blijft de schakelaar staan zoals hij
/// stond en toont hij wat er echt is.
#[tauri::command]
pub async fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    tokio::task::spawn_blocking(move || crate::autostart::apply(enabled))
        .await
        .map_err(text::unexpected)??;
    settings::update(&app, |s| s.autostart = enabled).map(|_| ())
}

#[tauri::command]
pub fn autostart_registered() -> bool {
    crate::autostart::is_registered()
}

#[tauri::command]
pub fn save_window_position(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| text::unexpected("main window"))?;
    let pos = window.outer_position().map_err(text::unexpected)?;
    let size = window.outer_size().map_err(text::unexpected)?;

    let place = settings::WindowPos { x: pos.x, y: pos.y, width: size.width, height: size.height };
    settings::update(&app, |s| s.window = Some(place)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::web_url;

    #[test]
    fn only_plain_web_addresses_may_open() {
        for ok in ["https://www.turn8.io", "http://192.168.1.64", "http://192.168.1.64:8080/login"] {
            assert!(web_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "file:///C:/Windows/System32/cmd.exe",
            r"C:\Windows\System32\cmd.exe",
            r"\\server\deel\x.exe",
            "cmd.exe",
            "ms-settings:network",
            "javascript:alert(1)",
            "http://",
            "https://github.com@10.0.0.1/",
            "",
        ] {
            assert!(web_url(bad).is_err(), "{bad}");
        }
    }
}
