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
        None => adapters.iter().find(|a| a.is_up && a.current_ip.is_some()).or(adapters.first()).cloned(),
    };
    // Alleen voor de kleur van het venster (`data-state`); de tekst staat bij de kaart zelf.
    let state = match &selected {
        Some(a) if a.is_up && a.current_ip.is_some() => StatusState::Idle,
        Some(a) if a.is_up && a.is_dhcp => StatusState::WaitingDhcp,
        _ => StatusState::Error,
    };
    Ok(CurrentStatus { adapter: selected, state })
}

#[tauri::command]
pub async fn dhcp_renew(adapter_name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || crate::changes::renew(&adapter_name))
        .await
        .map_err(text::unexpected)?
}

#[tauri::command]
pub async fn switch_to_dhcp(app: AppHandle, adapter_name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || switching::do_dhcp(&app, &adapter_name, "ui"))
        .await
        .map_err(text::unexpected)?
}

#[tauri::command]
pub async fn switch_to_static(
    app: AppHandle,
    adapter_name: String,
    ip_addr: String,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || switching::do_static(&app, &adapter_name, &ip_addr, "ui"))
        .await
        .map_err(text::unexpected)?
}

#[tauri::command]
pub fn check_ip_conflict(ip: String) -> Result<Option<String>, String> {
    ip::check_ip_conflict(&ip, None)
}

/// Eén scan tegelijk: twee door elkaar mengen hun uitslag in dezelfde lijst. Ook MCP houdt zich hieraan.
pub static SCANNING: Mutex<()> = Mutex::new(());

#[tauri::command]
pub async fn scan_devices(
    app: AppHandle,
    adapter_ip: String,
    subnet_mask: Option<String>,
    target: Option<String>,
) -> Result<(), String> {
    // Een ongeldig subnet meteen terugmelden, vóór de scan start.
    let plan = scan::plan(&adapter_ip, subnet_mask.as_deref(), target.as_deref())?;
    tokio::task::spawn_blocking(move || {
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

/// `async`: anders staat het venster stil zolang een ander T8-Lan aan het bewaren is.
#[tauri::command(async)]
pub fn save_settings(
    app: AppHandle,
    changes: settings::Changes,
    was: settings::Changes,
) -> Result<Option<Settings>, String> {
    let settings = settings::change(&app, changes, &was)?;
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

/// Undo en redo: pak de stand uit `from`, bewaar de huidige in `to` zodat de stap terug kan, en zet
/// de gepakte stand. `nothing` is de melding als `from` leeg is.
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

    if let Err(e) = switching::apply_config(app, &cfg) {
        // De stap is niet gelukt, dus hij moet nog een keer kunnen.
        if let Ok(mut slot) = from.lock() {
            *slot = Some(cfg);
        }
        return Err(e);
    }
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

/// Kant-en-klaar, met het echte pad: de opdracht voor Claude Code en het stuk voor
/// `claude_desktop_config.json` van Claude Desktop.
#[tauri::command]
pub fn mcp_command() -> Result<(String, String), String> {
    let exe = std::env::current_exe().map_err(text::unexpected)?;
    let code = format!("claude mcp add t8-lan -- \"{}\" mcp", exe.display());
    let desktop = serde_json::json!({ "mcpServers": { "t8-lan": { "command": exe, "args": ["mcp"] } } });
    Ok((code, serde_json::to_string_pretty(&desktop).map_err(text::unexpected)?))
}

/// Versie uit tauri.conf.json, de enige bron voor het venster en de updatecheck.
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

/// De nieuwste plek van het venster die nog bewaard moet worden.
static WINDOW_PLACE: Mutex<Option<settings::WindowPos>> = Mutex::new(None);

/// Bewaart in een eigen draad, want tijdens het slepen mag het venster niet op de schijf wachten.
#[tauri::command]
pub fn save_window_position(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| text::unexpected("main window"))?;
    let pos = window.outer_position().map_err(text::unexpected)?;
    let size = window.outer_size().map_err(text::unexpected)?;

    let place = settings::WindowPos { x: pos.x, y: pos.y, width: size.width, height: size.height };
    *WINDOW_PLACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(place);
    std::thread::spawn(move || {
        settings::update(&app, |s| {
            // Pas hier ophalen: wie het laatst schrijft, schrijft dan ook de nieuwste plek.
            if let Some(place) = WINDOW_PLACE.lock().unwrap_or_else(|e| e.into_inner()).take() {
                s.window = Some(place);
            }
        })
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Een vast adres zonder adres: dat weigert T8-Lan voordat het Windows aanraakt.
    #[test]
    fn an_undo_that_fails_can_be_tried_again() {
        let _alone = switching::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let old = PreviousConfig { adapter_name: "Proefkaart".into(), was_dhcp: false, ip: None, subnet: None, gateway: None, dns: None };
        let (from, to) = (Mutex::new(Some(old)), Mutex::new(None));
        assert!(restore_step(&crate::test_app::app(), &from, &to, "leeg".into()).is_err());
        assert_eq!(from.lock().unwrap().as_ref().map(|c| c.adapter_name.as_str()), Some("Proefkaart"));
    }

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
