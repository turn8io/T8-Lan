//! De echte T8-Lan: elke [`Call`] gaat naar precies de functie die de knop in het venster ook
//! aanroept. Draait op de draad van de MCP-deur, niet op die van het venster.

use super::{Call, Lan};
use crate::commands::{self, hotkeys, server};
use crate::network::{dhcp, ping, scan};
use crate::settings::{self, Settings};
use crate::switching::UndoState;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::block_on as wait;
use tauri::{AppHandle, Manager};

pub struct App(pub AppHandle);

fn to<T: Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

impl App {
    fn settings(&self) -> Result<Settings, String> {
        settings::load(&self.0)
    }

    fn config(&self) -> Result<dhcp::DhcpConfig, String> {
        let d = self.settings()?.dhcp;
        Ok(dhcp::DhcpConfig { server_ip: d.server_ip, subnet: d.subnet, pool_start: d.pool_start, pool_size: d.pool_size, lease_secs: d.lease_secs })
    }

    /// Het adres en masker van een kaart, uit dezelfde stand als het venster toont.
    fn address(&self, card: &str) -> Result<(String, Option<String>), String> {
        let found = commands::get_current_status(Some(card.into()))?.adapter;
        let found = found.ok_or_else(|| format!("Er is geen kaart \"{card}\". Zie lan_lees kaarten."))?;
        let ip = found.current_ip.filter(|ip| !ip.is_empty());
        let ip = ip.ok_or_else(|| format!("Kaart \"{card}\" heeft geen adres om in te zoeken."))?;
        Ok((ip, found.current_subnet))
    }

    fn scan(&self, card: &str, target: Option<String>) -> Result<Value, String> {
        let (ip, mask) = self.address(card)?;
        let plan = scan::plan(&ip, mask.as_deref(), target.as_deref())?;
        // Adviseur L4: alleen het netwerk van de kaart, ook als het venster ook andere bereiken mag.
        if !plan.on_link {
            return Err(format!("Via MCP alleen binnen het netwerk van \"{card}\" ({ip}). Een ander bereik kan in het venster."));
        }
        let found = Arc::new(Mutex::new(Vec::new()));
        let keep = found.clone();
        // Zelfde slot als de knop: geen twee scans door elkaar.
        let _busy = commands::SCANNING.try_lock().map_err(|_| say!("Er loopt al een scan. Wacht tot die klaar is.", "A scan is already running. Wait until it is finished."))?;
        scan::scan_devices(plan, move |event| {
            if let scan::ScanEvent::Device(d) = event {
                if let Ok(mut all) = keep.lock() {
                    all.push(d);
                }
            }
        });
        let all = found.lock().map(|a| a.clone()).unwrap_or_default();
        Ok(json!({ "apparaten": to(all) }))
    }
}

impl Lan for App {
    fn version(&self) -> String {
        commands::get_app_version(self.0.clone())
    }

    fn run(&self, call: Call) -> Result<Value, String> {
        let app = || self.0.clone();
        let dhcp_state = || self.0.state::<Arc<dhcp::DhcpServer>>();
        let undo = || self.0.state::<Arc<UndoState>>();
        Ok(match call {
            Call::Adapters => to(commands::get_adapters()?),
            Call::Status(card) => to(commands::get_current_status(card)?),
            Call::WifiNetworks => to(commands::list_wifi_networks()?),
            Call::Settings => to(self.settings()?),
            Call::UndoRedo => json!({ "terug": to(commands::has_undo(undo())), "opnieuw": to(commands::has_redo(undo())) }),
            Call::DhcpStatus => to(server::dhcp_status(dhcp_state())),
            Call::HotspotCards => to(server::hotspot_cards()),
            Call::Autostart => json!(commands::autostart_registered()),
            Call::Conflict(ip) => to(commands::check_ip_conflict(ip)?),
            Call::SetDhcp(card) => to(wait(commands::switch_to_dhcp(app(), card))?),
            Call::Renew(card) => to(wait(commands::dhcp_renew(card))?),
            Call::SetStatic { card, ip } => to(wait(commands::switch_to_static(app(), card, ip))?),
            Call::Undo => to(commands::undo_last_switch(app(), undo())?),
            Call::Redo => to(commands::redo_last_switch(app(), undo())?),
            Call::DhcpStart { card, beside_rival } => {
                let status = wait(server::dhcp_start(app(), card, self.config()?, Some(beside_rival)))?;
                // Het venster vraagt dan een extra bevestiging; via MCP is dat een fout met uitleg.
                if let (false, Some(rival)) = (status.running, status.rival) {
                    return Err(format!("Er antwoordt al een DHCP-server op {rival}. Twee servers naast elkaar leggen het netwerk plat. Alleen als de gebruiker dat zeker wil: opnieuw met \"naast_andere\": true."));
                }
                to(status)
            }
            Call::DhcpStop => to(wait(server::dhcp_stop(app()))?),
            Call::HotspotStart => {
                let d = self.settings()?.dhcp;
                let start = server::hotspot_start(app(), d.hotspot_ssid, d.hotspot_password, d.hotspot_adapter, d.hotspot_dhcp, d.hotspot_internet, self.config()?);
                to(wait(start)?)
            }
            Call::HotspotStop => to(wait(server::hotspot_stop(app()))?),
            Call::HotspotInternet(on) => {
                let status = wait(server::hotspot_set_internet(app(), on))?;
                if on && status.hotspot.is_none() {
                    return Err(say!(
                        "Er draait geen hotspot, dus er is niets veranderd. Start eerst de hotspot, of zet hotspot_internet aan in instelling/dhcp voor de volgende start.",
                        "No hotspot is running, so nothing changed. Start the hotspot first, or turn on hotspot_internet in instelling/dhcp for the next start."
                    ));
                }
                to(status)
            }
            Call::SetAutostart(on) => to(wait(commands::set_autostart(app(), on))?),
            Call::SsidWatcher(on) => to(wait(commands::ssid_watcher_set_enabled(app(), self.0.state(), on))?),
            Call::Hotkeys(changes) => {
                let taken = hotkeys::update_hotkeys(app(), changes)?;
                if !taken.is_empty() {
                    let keys = taken.join(", ");
                    return Err(say!(
                        "Bewaard, maar deze sneltoets werkt niet: {keys}. Waarschijnlijk gebruikt een ander programma hem. Kies een andere.",
                        "Saved, but this hotkey does not work: {keys}. Another program probably uses it. Choose another one."
                    ));
                }
                json!(true)
            }
            Call::ChangeSettings(changes, was) => match commands::save_settings(app(), changes, was)? {
                Some(_) => json!(true),
                None => return Err(say!(
                    "De instelling is intussen in het venster gewijzigd; er is niets veranderd. Lees haar opnieuw en probeer het opnieuw.",
                    "The setting was changed in the window meanwhile; nothing changed. Read it again and try again."
                )),
            },
            Call::Scan { card, target } => self.scan(&card, target)?,
            Call::Ping { target, times } => {
                let results: Vec<ping::PingResult> = (0..times).map(|_| ping::ping_once(&target, 1000)).collect();
                let rtt: Vec<u32> = results.iter().filter_map(|r| r.rtt_ms).collect();
                let error = results.iter().find_map(|r| r.error.clone());
                json!({ "doel": target, "verzonden": times, "ontvangen": rtt.len(), "rtt_ms": rtt, "fout": error })
            }
        })
    }

    fn allowed(&self, what: &str) -> bool {
        super::super::door::ask(&self.0, what)
    }

    fn asks(&self) -> bool {
        settings::load(&self.0).map_or(true, |s| s.mcp_ask)
    }

    fn note(&self, line: &str) {
        crate::helper::eventlog::change(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{switching, test_app::app};

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(window: isize, id: i32, modifiers: u32, key: u32) -> i32;
    }

    /// Er loopt al een andere wijziging, dus de wissel mislukt voordat hij Windows aanraakt.
    #[test]
    fn a_failed_switch_is_not_reported_as_done() {
        let _alone = switching::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let lan = App(app());
        let _turn = switching::take_turn().unwrap();
        let card = || "Proefkaart".to_string();
        assert!(lan.run(Call::SetDhcp(card())).is_err());
        assert!(lan.run(Call::SetStatic { card: card(), ip: "192.0.2.5".into() }).is_err());
    }

    #[test]
    fn sharing_without_a_hotspot_is_not_reported_as_done() {
        let _alone = switching::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let lan = App(app());
        assert!(lan.run(Call::HotspotInternet(true)).unwrap_err().contains("hotspot"));
        assert!(lan.run(Call::HotspotInternet(false)).is_ok(), "uit was het al");
    }

    #[test]
    fn a_hotkey_in_use_is_reported() {
        // SAFETY: gewone aanroep zonder venster; Ctrl+Alt+Shift+F21 blijft van deze draad tot hij stopt.
        assert_ne!(unsafe { RegisterHotKey(0, 1, 0x7, 0x84) }, 0, "Ctrl+Alt+Shift+F21 is op deze pc al bezet");
        let keys = |fixed: &str| Call::Hotkeys(settings::Changes::from_iter([
            ("hotkey_dhcp".to_string(), json!("Control+Alt+Shift+F20")),
            ("hotkey_static".to_string(), json!(fixed)),
        ]));
        let lan = App(app());
        let refused = lan.run(keys("Control+Alt+Shift+F21")).unwrap_err();
        assert!(refused.contains("F21") && !refused.contains("F20"), "{refused}");
        assert_eq!(lan.run(keys("Control+Alt+Shift+F19")), Ok(json!(true)));
    }
}
