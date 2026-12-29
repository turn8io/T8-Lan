//! Het toegangspunt via het hosted network van Windows, helemaal met netsh.

use super::cards::{up_luids, wait_for_new_wifi_adapter};
use crate::network::netsh;

/// Hosted network via netsh. Vereist administrator, wat de app toch al is.
pub fn start(ssid: &str, passphrase: &str) -> Result<String, String> {
    // Eerst elk draaiend hosted network weg: na een crash of hard afsluiten loopt het
    // door, en `start` op een lopend netwerk levert geen nieuwe adapter op, waardoor de
    // nulmeting hieronder hem nooit zou zien.
    stop();
    let up_before = up_luids();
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
    wait_for_new_wifi_adapter(&up_before, "hosted network").inspect_err(|_| stop())
}

/// Stoppen en weer op `disallow`, anders blijft de hosted-network-instelling in Windows
/// op "aan" staan nadat T8-Lan klaar is.
pub fn stop() {
    let _ = netsh::run(&["wlan", "stop", "hostednetwork"]);
    let _ = netsh::run(&["wlan", "set", "hostednetwork", "mode=disallow"]);
}
