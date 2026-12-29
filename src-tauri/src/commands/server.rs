//! De DHCP-server en de WiFi-hotspot.

use crate::network::{dhcp, hotspot};
use crate::{recovery, settings, switching, text};
use std::net::Ipv4Addr;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Voer `work` uit als dit programma aan de beurt is, en laat het venster zien hoe het daarna staat.
/// Elke wijziging hier loopt hierlangs, ook die van een assistent (MCP) terwijl het venster open is.
async fn on_turn(
    app: AppHandle,
    work: impl FnOnce(&AppHandle, &dhcp::DhcpServer, &hotspot::Hotspot) -> Result<(), String> + Send + 'static,
) -> Result<dhcp::DhcpStatus, String> {
    tokio::task::spawn_blocking(move || {
        let _turn = switching::wait_turn();
        let (server, hotspot) = (app.state::<Arc<dhcp::DhcpServer>>(), app.state::<Arc<hotspot::Hotspot>>());
        let result = work(&app, &server, &hotspot);
        server.announce(&app);
        result.map(|()| server.status())
    })
    .await
    .map_err(text::unexpected)?
}

#[tauri::command]
pub async fn dhcp_start(
    app: AppHandle,
    adapter_name: String,
    config: dhcp::DhcpConfig,
    beside_rival: Option<bool>,
) -> Result<dhcp::DhcpStatus, String> {
    on_turn(app, move |app, server, _| {
        server.start(app, &adapter_name, &config, shared_dns(app), beside_rival.unwrap_or(false))
    })
    .await
}

/// DNS-servers die de DHCP-server uitdeelt: altijd de voorkeur uit de DNS-tab, ook zonder
/// internet-delen. Zonder NAT komen die aanvragen niet verder (geen kwaad), en mét NAT
/// werkt internet dan meteen, ook voor apparaten die al verbonden waren toen het vinkje
/// omging. Geen bruikbare voorkeur: leeg, dan deelt de server zijn eigen IP uit.
fn shared_dns(app: &AppHandle) -> [Option<Ipv4Addr>; 2] {
    let Ok(s) = settings::load(app) else {
        return [None, None];
    };
    let (primary, secondary) = switching::resolve_dns(&s.dns);
    [primary.parse().ok(), secondary.and_then(|v| v.parse().ok())]
}

// ---- WiFi-hotspot + (optioneel) DHCP-server op de virtuele adapter ----

#[tauri::command]
pub async fn hotspot_start(
    app: AppHandle,
    ssid: String,
    password: String,
    adapter: Option<String>,
    with_dhcp: bool,
    with_internet: bool,
    config: dhcp::DhcpConfig,
) -> Result<dhcp::DhcpStatus, String> {
    on_turn(app, move |app, server, hotspot| {
        if server.is_running() {
            return Err(dhcp::already_running());
        }
        let (server_ip, subnet) = config.address()?;
        // De hotspot zet zelf het server-IP (en de NAT-regel); de DHCP-server treft het al
        // aan en laat het bij zijn stop staan, zodat DHCP uit kan terwijl de hotspot doorgaat.
        let info = hotspot.start(
            &ssid,
            &password,
            adapter.as_deref(),
            server_ip,
            subnet,
            with_internet,
        )?;
        if !recovery::remember_hotspot(info.clone()) {
            switching::notice(app, &recovery::no_safety_net());
        }
        server.set_hotspot(Some(info.clone()));
        if !with_dhcp {
            return Ok(());
        }
        server.start(app, &info.adapter, &config, shared_dns(app), false).map_err(|e| {
            server.set_hotspot(None);
            with_leftover(e, stop_hotspot(hotspot))
        })
    })
    .await
}

/// Zet de DHCP-server en de hotspot uit. De aanroeper heeft de beurt. Een fout gaat over het
/// terugzetten van de netwerkkaart of internet delen; de hotspot gaat ook dan uit.
pub fn stop_all(app: &AppHandle) -> Result<(), String> {
    let (server, hotspot) = (app.try_state::<Arc<dhcp::DhcpServer>>(), app.try_state::<Arc<hotspot::Hotspot>>());
    // Eerst vergeten, dan stoppen: zo klopt het bericht dat `stop` aan het venster stuurt meteen.
    let restored = server.as_ref().map_or(Ok(()), |server| {
        server.set_hotspot(None);
        server.stop(app)
    });
    let unshared = hotspot.map_or(Ok(()), |hotspot| stop_hotspot(&hotspot));
    if let Some(server) = server {
        server.announce(app);
    }
    restored.and(unshared)
}

/// De fout van het starten, met erachter wat er daarna niet uit ging.
fn with_leftover(e: String, stopped: Result<(), String>) -> String {
    match stopped {
        Ok(()) => e,
        Err(left) => format!("{e} {left}"),
    }
}

/// Stop de hotspot. Ging alles uit, dan hoeft de volgende start er niets meer van op te ruimen.
fn stop_hotspot(hotspot: &hotspot::Hotspot) -> Result<(), String> {
    if !hotspot.stop() {
        return Err(hotspot::still_shared());
    }
    recovery::forget_hotspot();
    Ok(())
}

/// Fysieke WiFi-kaarten waar de hotspot op kan, voor de keuzelijst in de DHCP-tab.
#[tauri::command]
pub fn hotspot_cards() -> Vec<hotspot::HotspotCard> {
    hotspot::cards()
}

/// Internet delen live aan of uit op de draaiende hotspot (zie `Hotspot::set_internet`).
#[tauri::command]
pub async fn hotspot_set_internet(app: AppHandle, enabled: bool) -> Result<dhcp::DhcpStatus, String> {
    on_turn(app, move |_, server, hotspot| {
        hotspot.set_internet(enabled)?;
        server.set_hotspot(hotspot.info());
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn hotspot_stop(app: AppHandle) -> Result<dhcp::DhcpStatus, String> {
    on_turn(app, |app, _, _| stop_all(app)).await
}

#[tauri::command]
pub async fn dhcp_stop(app: AppHandle) -> Result<dhcp::DhcpStatus, String> {
    on_turn(app, |app, server, _| server.stop(app)).await
}

#[tauri::command]
pub fn dhcp_status(state: tauri::State<'_, Arc<dhcp::DhcpServer>>) -> dhcp::DhcpStatus {
    state.status()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_app::app;
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Duration;
    use tauri::async_runtime::block_on;
    use tauri::Listener;

    #[test]
    fn a_failed_start_also_tells_what_stayed_on() {
        assert_eq!(with_leftover("Starten lukte niet.".into(), Ok(())), "Starten lukte niet.");
        let both = with_leftover("Starten lukte niet.".into(), Err("Internet delen ging niet uit.".into()));
        assert_eq!(both, "Starten lukte niet. Internet delen ging niet uit.");
    }

    /// Wat het venster te zien krijgt.
    fn window(app: &AppHandle) -> Receiver<serde_json::Value> {
        let (tell, told) = channel();
        app.listen("dhcp-status", move |event| {
            let _ = tell.send(serde_json::from_str(event.payload()).unwrap());
        });
        told
    }

    /// Zonder draaiende hotspot verandert er niets aan Windows; alleen het wachten telt hier.
    #[test]
    fn sharing_internet_waits_its_turn() {
        let _alone = switching::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let app = app();
        let turn = switching::take_turn().unwrap();
        let (done, wait) = channel();
        std::thread::spawn(move || done.send(block_on(hotspot_set_internet(app, true)).map(|_| ())));
        assert!(wait.recv_timeout(Duration::from_millis(300)).is_err(), "internet delen dringt voor");
        drop(turn);
        assert_eq!(wait.recv_timeout(Duration::from_secs(5)), Ok(Ok(())));
    }

    /// De opdrachten zelf draaien hier zonder hotspot of server, dus zonder iets aan Windows te
    /// veranderen. Starten kan niet zonder WiFi-kaart, maar loopt ook door `on_turn`.
    #[test]
    fn the_window_hears_of_every_change() {
        let _alone = switching::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let app = app();
        let told = window(&app);
        let heard = || told.recv_timeout(Duration::from_secs(5)).expect("het venster hoort niets");
        let quiet = || while told.recv_timeout(Duration::from_millis(100)).is_ok() {};

        let info = hotspot::HotspotInfo {
            ssid: "Proef".into(),
            adapter: "Proefkaart".into(),
            method: hotspot::HotspotMethod::WifiDirect,
            server_ip: [192, 168, 8, 8].into(),
            subnet: [255, 255, 255, 0].into(),
            internet: false,
        };
        let status = block_on(on_turn(app.clone(), move |_, server, _| {
            server.set_hotspot(Some(info));
            Ok(())
        }));
        assert_eq!(status.unwrap().hotspot.unwrap().ssid, "Proef");
        assert_eq!(heard()["hotspot"]["ssid"], "Proef", "het venster krijgt de oude stand");

        // Er draait geen hotspot, dus na deze opdrachten hoort hij uit het venster te zijn.
        quiet();
        block_on(hotspot_set_internet(app.clone(), true)).unwrap();
        assert!(heard()["hotspot"].is_null());
        quiet();
        block_on(hotspot_stop(app.clone())).unwrap();
        assert!(heard()["hotspot"].is_null());
        quiet();
        block_on(dhcp_stop(app.clone())).unwrap();
        heard();

        // Ook als het mislukt: dan staat er weer wat echt zo is.
        quiet();
        assert!(block_on(on_turn(app, |_, _, _| Err("proef".into()))).is_err());
        heard();
    }
}
