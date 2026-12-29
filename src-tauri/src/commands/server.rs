//! De DHCP-server en de WiFi-hotspot.

use crate::network::{dhcp, hotspot};
use crate::{recovery, settings, switching, text};
use std::net::Ipv4Addr;
use std::sync::Arc;
use tauri::AppHandle;

#[tauri::command]
pub async fn dhcp_start(
    app: AppHandle,
    state: tauri::State<'_, Arc<dhcp::DhcpServer>>,
    adapter_name: String,
    config: dhcp::DhcpConfig,
    beside_rival: Option<bool>,
) -> Result<dhcp::DhcpStatus, String> {
    let server = state.inner().clone();
    let handle = app.clone();
    let dns = shared_dns(&app);
    tokio::task::spawn_blocking(move || {
        let _turn = switching::wait_turn();
        server.start(&handle, &adapter_name, &config, dns, beside_rival.unwrap_or(false))
    })
    .await
    .map_err(text::unexpected)??;
    let _ = crate::tray::rebuild(&app);
    Ok(state.status())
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
    dhcp_state: tauri::State<'_, Arc<dhcp::DhcpServer>>,
    hotspot_state: tauri::State<'_, Arc<hotspot::Hotspot>>,
    ssid: String,
    password: String,
    adapter: Option<String>,
    with_dhcp: bool,
    with_internet: bool,
    config: dhcp::DhcpConfig,
) -> Result<dhcp::DhcpStatus, String> {
    if dhcp_state.is_running() {
        return Err(dhcp::already_running());
    }
    let dhcp_server = dhcp_state.inner().clone();
    let hotspot = hotspot_state.inner().clone();
    let handle = app.clone();
    let dns = shared_dns(&app);
    tokio::task::spawn_blocking(move || {
        let _turn = switching::wait_turn();
        // De hotspot zet zelf het server-IP (en de NAT-regel); de DHCP-server treft het al
        // aan en laat het bij zijn stop staan, zodat DHCP uit kan terwijl de hotspot doorgaat.
        let info = hotspot.start(
            &ssid,
            &password,
            adapter.as_deref(),
            &config.server_ip,
            &config.subnet,
            with_internet,
        )?;
        recovery::remember_hotspot(info.clone());
        dhcp_server.set_hotspot(Some(info.clone()));
        if with_dhcp {
            if let Err(e) = dhcp_server.start(&handle, &info.adapter, &config, dns, false) {
                dhcp_server.set_hotspot(None);
                stop_hotspot(&hotspot);
                return Err(e);
            }
        }
        Ok(())
    })
    .await
    .map_err(text::unexpected)??;
    Ok(dhcp_state.status())
}

/// Stop de hotspot; daarna hoeft de volgende start er niets meer van op te ruimen.
pub fn stop_hotspot(hotspot: &hotspot::Hotspot) {
    hotspot.stop();
    recovery::forget_hotspot();
}

/// Fysieke WiFi-kaarten waar de hotspot op kan, voor de keuzelijst in de DHCP-tab.
#[tauri::command]
pub fn hotspot_cards() -> Vec<hotspot::HotspotCard> {
    hotspot::cards()
}

/// Internet delen live aan of uit op de draaiende hotspot (zie `Hotspot::set_internet`).
#[tauri::command]
pub async fn hotspot_set_internet(
    dhcp_state: tauri::State<'_, Arc<dhcp::DhcpServer>>,
    hotspot_state: tauri::State<'_, Arc<hotspot::Hotspot>>,
    enabled: bool,
) -> Result<dhcp::DhcpStatus, String> {
    let dhcp_server = dhcp_state.inner().clone();
    let hotspot = hotspot_state.inner().clone();
    tokio::task::spawn_blocking(move || {
        hotspot.set_internet(enabled)?;
        dhcp_server.set_hotspot(hotspot.info());
        Ok::<(), String>(())
    })
    .await
    .map_err(text::unexpected)??;
    Ok(dhcp_state.status())
}

#[tauri::command]
pub async fn hotspot_stop(
    app: AppHandle,
    dhcp_state: tauri::State<'_, Arc<dhcp::DhcpServer>>,
    hotspot_state: tauri::State<'_, Arc<hotspot::Hotspot>>,
) -> Result<dhcp::DhcpStatus, String> {
    let dhcp_server = dhcp_state.inner().clone();
    let hotspot = hotspot_state.inner().clone();
    let handle = app.clone();
    tokio::task::spawn_blocking(move || {
        let _turn = switching::wait_turn();
        // Eerst vergeten, dan stoppen: zo klopt het statusevent dat `stop` uitstuurt meteen.
        dhcp_server.set_hotspot(None);
        let r = dhcp_server.stop(&handle);
        stop_hotspot(&hotspot);
        r
    })
    .await
    .map_err(text::unexpected)??;
    Ok(dhcp_state.status())
}

#[tauri::command]
pub async fn dhcp_stop(
    app: AppHandle,
    state: tauri::State<'_, Arc<dhcp::DhcpServer>>,
) -> Result<dhcp::DhcpStatus, String> {
    let server = state.inner().clone();
    let handle = app.clone();
    tokio::task::spawn_blocking(move || {
        let _turn = switching::wait_turn();
        server.stop(&handle)
    })
    .await
    .map_err(text::unexpected)??;
    Ok(state.status())
}

#[tauri::command]
pub fn dhcp_status(state: tauri::State<'_, Arc<dhcp::DhcpServer>>) -> dhcp::DhcpStatus {
    state.status()
}
