//! Het toegangspunt via het hosted network van Windows, met netsh of via het hulpdeel.

use super::cards::{up_luids, wait_for_new_wifi_adapter};
use crate::changes;
use crate::network::netsh;

/// Hosted network, via het hulpdeel of met netsh als T8-Lan zelf beheerder is.
pub fn start(ssid: &str, passphrase: &str) -> Result<String, String> {
    // Eerst elk draaiend hosted network weg: na een crash of hard afsluiten loopt het
    // door, en `start` op een lopend netwerk levert geen nieuwe adapter op, waardoor de
    // nulmeting hieronder hem nooit zou zien.
    stop();
    let up_before = up_luids();
    match changes::helper() {
        Some(helper) => helper.hotspot_on(ssid, passphrase)?,
        None => switch_on(ssid, passphrase)?,
    }
    wait_for_new_wifi_adapter(&up_before, "hosted network").inspect_err(|_| stop())
}

fn switch_on(ssid: &str, passphrase: &str) -> Result<(), String> {
    let ssid_arg = format!("ssid={ssid}");
    let key_arg = format!("key={passphrase}");
    netsh::run(&["wlan", "set", "hostednetwork", "mode=allow", &ssid_arg, &key_arg])
        .map_err(|e| say!(
            "De hotspot starten lukte niet. Controleer of WiFi aan staat, of kies een andere WiFi-kaart. ({e})",
            "Could not start the hotspot. Check that WiFi is switched on, or choose another WiFi card. ({e})"
        ))?;
    if let Err(e) = netsh::run(&["wlan", "start", "hostednetwork"]) {
        stop();
        return Err(say!(
            "De hotspot starten lukte niet. De WiFi-kaart staat uit of kan geen hotspot zijn; kies een andere kaart. ({e})",
            "Could not start the hotspot. The WiFi card is off or cannot be a hotspot; choose another card. ({e})"
        ));
    }
    Ok(())
}

/// Stoppen en weer op `disallow`, anders blijft de hosted-network-instelling in Windows
/// op "aan" staan nadat T8-Lan klaar is.
pub fn stop() {
    if let Some(helper) = changes::helper() {
        return helper.hotspot_off();
    }
    let _ = netsh::run(&["wlan", "stop", "hostednetwork"]);
    let _ = netsh::run(&["wlan", "set", "hostednetwork", "mode=disallow"]);
}
