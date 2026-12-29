#[macro_use]
mod text;
pub mod autostart;
pub mod changes;
mod commands;
pub mod elevation;
pub mod helper;
mod network;
pub mod recovery;
pub mod mcp;
mod settings;
pub mod single_instance;
mod ssid_watcher;
mod switching;
#[cfg(test)]
mod test_app;
mod tray;
mod util;
mod window;

use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::ShortcutState;

static LAST_MOVE_SAVE: LazyLock<Mutex<Instant>> = LazyLock::new(|| Mutex::new(Instant::now()));
/// Tijdens het slepen van het venster hooguit zo vaak de plek bewaren, anders schrijven we het
/// instellingenbestand bij elke pixel.
const MOVE_SAVE_EVERY: Duration = Duration::from_millis(350);

/// Zoveel opeenvolgende gemiste pings voordat de tray op "offline" (rood) springt. Eén
/// gemiste ping komt op 4G of een drukke klantrouter geregeld voor en is nog geen storing.
const OFFLINE_AFTER_FAILS: u8 = 2;
/// Zoveel recente metingen (à 3 s) tellen mee voor "wisselvallig" (oranje): één gemiste
/// ping of een trage ping in dit venster maakt de verbinding verdacht.
const LINK_HISTORY: usize = 6;
/// Vanaf deze responstijd (ms) telt een geslaagde ping als "traag".
const SLOW_RTT_MS: u32 = 400;

/// Wat `tauri.conf.json` en `capabilities` vastleggen.
fn context() -> tauri::Context {
    tauri::generate_context!()
}

pub fn run() {
    window::forget_webview_overrides();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        commands::hotkeys::handle_shortcut(app, shortcut);
                    }
                })
                .build(),
        )
        .manage(Arc::new(commands::ping::PingController::new()))
        .manage(Arc::new(switching::UndoState::new()))
        .manage(Arc::new(ssid_watcher::SsidWatcher::new()))
        .manage(Arc::new(network::dhcp::DhcpServer::default()))
        .manage(Arc::new(network::hotspot::Hotspot::new()))
        .invoke_handler(tauri::generate_handler![
            commands::get_adapters,
            commands::get_current_status,
            commands::switch_to_dhcp,
            commands::dhcp_renew,
            commands::switch_to_static,
            commands::check_ip_conflict,
            commands::scan_devices,
            commands::list_wifi_networks,
            commands::load_settings,
            commands::save_settings,
            commands::save_window_position,
            commands::has_undo,
            commands::has_redo,
            commands::undo_last_switch,
            commands::redo_last_switch,
            commands::hotkeys::update_hotkeys,
            commands::hotkeys::pause_hotkeys,
            commands::ssid_watcher_set_enabled,
            commands::ping::ping_start,
            commands::ping::ping_stop,
            commands::ping::dns_ping,
            commands::open_external,
            commands::get_app_version,
            commands::mcp_command,
            commands::show_main_window,
            commands::set_autostart,
            commands::autostart_registered,
            commands::server::dhcp_start,
            commands::server::dhcp_stop,
            commands::server::dhcp_status,
            commands::server::hotspot_start,
            commands::server::hotspot_stop,
            commands::server::hotspot_cards,
            commands::server::hotspot_set_internet,
        ])
        .setup(|app| {
            let main_window = app
                .get_webview_window("main")
                .expect("main window should exist");

            let damaged = settings::mend(app.handle());
            let loaded = settings::load(app.handle());
            // Weten we niet zeker wat de gebruiker koos, dan blijft starten met Windows zoals het is.
            let settings_are_sure = damaged == Ok(false) && loaded.is_ok();
            let stored_settings = loaded.unwrap_or_default();
            if damaged != Ok(false) {
                switching::notice(app.handle(), &say!(
                    "Het bestand met instellingen was beschadigd of niet te lezen. Kijk of je instellingen nog kloppen.",
                    "The settings file was damaged or could not be read. Check that your settings are still correct."
                ));
            }
            window::position_initial(&main_window, stored_settings.window.as_ref());

            commands::hotkeys::apply_hotkeys(app.handle(), &stored_settings);

            if !stored_settings.ssid_rules.is_empty() {
                let watcher = app.state::<Arc<ssid_watcher::SsidWatcher>>().inner().clone();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    ssid_watcher::start(handle, watcher).await;
                });
            }

            // Eerst terugzetten wat een harde stop liet staan; daarna pas kan er iets nieuws starten.
            let handle = app.handle().clone();
            switching::first_turn(move || clean_up_before(&handle));
            guard_helper(app.handle().clone());

            tray::build(app.handle())?;

            // Een tweede start (Startmenu, dubbele taak) seint dit proces: venster tonen.
            single_instance::watch_show_requests(app.handle().clone());
            // De deur voor een assistent (MCP). Hij antwoordt alleen als MCP in het venster aan staat.
            mcp::open_door(app.handle().clone());

            // Autostart-taak (her)registreren zodat pad en instellingen altijd kloppen.
            // Alleen in release-builds: een dev-exe hoort niet in de Taakplanner.
            if !cfg!(debug_assertions) && settings_are_sure {
                let enabled = stored_settings.autostart;
                // De uitgave heeft geen console, dus een fout gaat naar het logboek.
                tauri::async_runtime::spawn_blocking(move || {
                    if let Err(e) = autostart::apply(enabled) {
                        helper::eventlog::trouble(&format!("autostart: {e}"));
                    }
                });
            }

            watch_link(app.handle().clone());

            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = commands::save_window_position(window.app_handle().clone());
                let _ = window.hide();
            }
            WindowEvent::Moved(_) => {
                if let Ok(mut last) = LAST_MOVE_SAVE.lock() {
                    if last.elapsed() >= MOVE_SAVE_EVERY {
                        *last = Instant::now();
                        let _ = commands::save_window_position(window.app_handle().clone());
                    }
                }
            }
            _ => {}
        })
        .build(context())
        .expect("error while building T8-Lan");

    app.run(|app, event| {
        // "Afsluiten" in het systeemvak geeft ExitRequested. Bij afmelden of uitzetten van de pc
        // komt alleen Exit, en na "Afsluiten" allebei; de tweede keer is er niets meer te doen.
        if let RunEvent::ExitRequested { .. } | RunEvent::Exit = event {
            stop_servers(app);
        }
    });
}

/// Elke 3 s de stand in het systeemvak: tooltip "DHCP 192.168.x.x - online (12 ms)" en een stip op
/// het icoon, zie [`link`].
fn watch_link(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut fails: u8 = 0;
        let mut history = VecDeque::with_capacity(LINK_HISTORY);
        loop {
            tick.tick().await;
            let h = app.clone();
            let Ok((text, rtt)) = tokio::task::spawn_blocking(move || switching::tray_status(&h)).await else {
                continue;
            };
            fails = if rtt.is_some() { 0 } else { fails.saturating_add(1) };
            if history.len() == LINK_HISTORY {
                history.pop_front();
            }
            history.push_back(rtt);
            let (state, label) = link(fails, &history, rtt);
            tray::update_tooltip(&app, &format!("T8-Lan: {text} - {label}"));
            tray::set_link_badge(&app, state);
        }
    });
}

/// Groen = goed, oranje = wisselvallig (een gemiste of trage ping in de laatste ~18 s), rood =
/// offline (twee gemiste pings op rij).
fn link(fails: u8, history: &VecDeque<Option<u32>>, rtt: Option<u32>) -> (tray::LinkState, String) {
    if fails >= OFFLINE_AFTER_FAILS {
        return (tray::LinkState::Offline, say!("misschien geen internet, DNS-server antwoordt niet", "maybe no internet, DNS server does not reply"));
    }
    if history.iter().any(|r| r.is_none_or(|ms| ms >= SLOW_RTT_MS)) {
        let detail = match rtt {
            Some(ms) => say!("wisselvallig, {ms} ms", "unstable, {ms} ms"),
            None => say!("wisselvallig, gemiste pings", "unstable, packet loss"),
        };
        return (tray::LinkState::Unstable, detail);
    }
    (tray::LinkState::Online, format!("online, {} ms", rtt.unwrap_or(0)))
}

/// Zet de DHCP-server en de hotspot uit, zodat de netwerkkaart niet op 192.168.8.8 blijft staan.
fn stop_servers(app: &tauri::AppHandle) {
    let _turn = switching::last_turn();
    // Lukt terugzetten nu niet, dan doet de volgende start het: de herstelgegevens blijven staan.
    let _ = commands::server::stop_all(app);
}

/// Zet terug wat een vorige keer bleef staan. Het hulpdeel doet dat voor zijn eigen wijzigingen;
/// voor een rest van een T8-Lan dat als beheerder draaide vragen we een keer om een beheerder. Zegt
/// de gebruiker nee, dan melden we het daarna alleen nog.
fn clean_up_before(app: &tauri::AppHandle) {
    if changes::helper().is_none() {
        if !recovery::clean_up() {
            switching::notice(app, &network::nat::left_on());
        }
        return;
    }
    let waiting = recovery::waiting();
    let asked = settings::load(app).map(|s| s.restore_asked);
    let keep = || settings::update(app, |s| s.restore_asked.clone_from(&waiting)).is_ok();
    if must_ask(waiting.as_deref(), asked, keep) {
        elevation::run_as_admin("--restore", Some(Duration::from_secs(60)));
    }
    if waiting.is_some() && recovery::waiting().is_some() {
        switching::notice(app, &say!(
            "Een netwerkkaart staat nog op het adres van de DHCP-server of hotspot van een vorige keer. Start T8-Lan een keer als beheerder, dan gaat hij terug.",
            "A network card still has the address of a DHCP server or hotspot from an earlier run. Run T8-Lan once as administrator to restore it."
        ));
    }
}

/// Vragen we nu om een beheerder? Alleen voor iets nieuws. Kunnen we met `keep` niet onthouden dat we
/// het vroegen, dan vragen we niets: anders komt de vraag elke start terug.
fn must_ask(waiting: Option<&str>, asked: Result<Option<String>, String>, keep: impl FnOnce() -> bool) -> bool {
    asked.is_ok_and(|asked| asked.as_deref() != waiting) && keep() && waiting.is_some()
}

/// Let op het hulpdeel, op een eigen draad.
fn guard_helper(app: tauri::AppHandle) {
    std::thread::spawn(move || match changes::helper() {
        Some(helper) => loop {
            std::thread::sleep(Duration::from_secs(2));
            if helper.lost() {
                helper_is_gone(&app, helper);
            }
        },
        None => warn_of_other_user(&app),
    });
}

/// Zonder het hulpdeel werken de DHCP-server en hotspot niet meer. Zet ze ook hier uit, laat het
/// hulpdeel alsnog opruimen, en zeg hoe het nu staat.
fn helper_is_gone(app: &tauri::AppHandle, helper: &helper::Client) {
    let _turn = switching::wait_turn();
    // Zonder hulpdeel lukt terugzetten hier niet; dat doet `recover` hieronder.
    let _ = commands::server::stop_all(app);
    let restored = helper.recover() && !helper::anything_open();
    tray::show_main(app, None);
    switching::fail(app, "dhcp", if restored {
        say!(
            "Het hulpdeel van T8-Lan viel even weg. De DHCP-server en hotspot staan uit en de netwerkkaart heeft zijn vorige instelling terug.",
            "The T8-Lan helper stopped for a moment. The DHCP server and hotspot are off, and the network card has its previous setting back."
        )
    } else {
        say!(
            "Het hulpdeel van T8-Lan viel weg. De DHCP-server staat uit, maar de netwerkkaart of hotspot is nog niet teruggezet. Start de pc opnieuw, dan gebeurt dat alsnog.",
            "The T8-Lan helper stopped. The DHCP server is off, but the network card or hotspot has not been restored yet. Restart the PC and it will be."
        )
    });
}

/// Dit T8-Lan draait als beheerder en doet alles zelf. Gebruikt een ander aangemeld T8-Lan via de
/// dienst een kaart, dan zetten die twee elkaars wijziging terug. Tegenhouden kan niet, melden wel.
fn warn_of_other_user(app: &tauri::AppHandle) {
    let mut told = false;
    loop {
        let open = helper::anything_open();
        if open && !told {
            switching::notice(app, &say!(
                "Een andere T8-Lan op deze pc gebruikt nu een netwerkkaart. Wijzig die kaart hier niet: het wordt straks teruggezet.",
                "Another T8-Lan on this PC is using a network card. Do not change that card here: it will be put back later."
            ));
        }
        told = open;
        std::thread::sleep(Duration::from_secs(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_an_administrator_once() {
        let card = Some("Ethernet 192.168.8.8");
        let asked = |text: Option<&str>| Ok(text.map(str::to_string));
        assert!(must_ask(card, asked(None), || true));
        assert!(must_ask(card, asked(Some("usb 192.168.8.8")), || true), "een andere kaart is nieuw");
        assert!(!must_ask(card, asked(card), || panic!("er is niets te bewaren")));
        assert!(!must_ask(card, asked(None), || false), "niet te bewaren");
        assert!(!must_ask(card, Err("schijf".into()), || true), "niet te lezen");
    }

    #[test]
    fn one_missed_ping_is_shaky_and_two_in_a_row_are_offline() {
        let state = |fails, history: &[Option<u32>], rtt| link(fails, &history.iter().copied().collect(), rtt).0;
        assert_eq!(state(0, &[Some(12), Some(15)], Some(15)), tray::LinkState::Online);
        assert_eq!(state(0, &[None, Some(15)], Some(15)), tray::LinkState::Unstable, "een gemiste ping in de rij");
        assert_eq!(state(0, &[Some(SLOW_RTT_MS)], Some(SLOW_RTT_MS)), tray::LinkState::Unstable, "traag");
        assert_eq!(state(1, &[Some(12), None], None), tray::LinkState::Unstable);
        assert_eq!(state(OFFLINE_AFTER_FAILS, &[None, None], None), tray::LinkState::Offline);
    }

    /// Is de kaart terug, dan vergeten we de vraag; blijft hij later weer staan, dan is dat nieuw.
    #[test]
    fn a_restored_card_is_forgotten() {
        let mut kept = false;
        let asked = Ok(Some("Ethernet 192.168.8.8".to_string()));
        assert!(!must_ask(None, asked, || { kept = true; true }));
        assert!(kept);
    }
}
