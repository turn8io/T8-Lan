//! De WiFi-kaarten: welke er zijn, wat ze kunnen, en op welke de hotspot geland is.

use crate::network::{adapter, wifi, AdapterInfo, AdapterKind};
use serde::Serialize;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::Foundation::NO_ERROR;
use windows::Win32::NetworkManagement::IpHelper::ConvertInterfaceLuidToGuid;
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;

/// Hoe lang we wachten tot het toegangspunt "Started" meldt en de virtuele adapter omhoog is.
pub(super) const START_TIMEOUT: Duration = Duration::from_secs(12);

/// Fysieke WiFi-kaart waar de hotspot op kan, voor de keuzelijst in de DHCP-tab.
#[derive(Debug, Clone, Serialize)]
pub struct HotspotCard {
    pub friendly_name: String,
    pub description: String,
    pub hosted_capable: bool,
}

pub fn cards() -> Vec<HotspotCard> {
    let hosted = wifi::hosted_network_capable();
    physical_cards()
        .into_iter()
        .map(|a| HotspotCard {
            hosted_capable: hosted_capable(&a, &hosted),
            friendly_name: a.friendly_name,
            description: a.description,
        })
        .collect()
}

pub(super) fn physical_cards() -> Vec<AdapterInfo> {
    adapter::list_adapters()
        .unwrap_or_default()
        .into_iter()
        .filter(is_physical_wifi)
        .collect()
}

/// Alleen echte kaarten. Virtuele adapters (Wi-Fi Direct, hosted network, de verborgen
/// HBS-tweelingen van een Qualcomm) hebben een lokaal toegekend MAC-adres (bit 0x02 van het
/// eerste byte) of "Virtual" in de omschrijving.
fn is_physical_wifi(a: &AdapterInfo) -> bool {
    a.kind == AdapterKind::WiFi
        && !a.description.to_ascii_lowercase().contains("virtual")
        && mac_bytes(&a.mac).first().is_some_and(|b| b & 0x02 == 0)
}

/// De virtuele adapter van een toegangspunt erft bijna het hele MAC-adres van de fysieke
/// kaart: Wi-Fi Direct wisselt het eerste byte (dc:56:7b:00:00:01 wordt 1e:56:7b:00:00:01),
/// hosted network telt bij het laatste byte op. Vijf van de zes bytes gelijk is dus
/// "dezelfde kaart". Tweede kenmerk: de omschrijving zonder " #n", want een Qualcomm noemt
/// zijn virtuele adapter precies zoals de fysieke.
pub(super) fn same_card(virtual_adapter: &AdapterInfo, card: &AdapterInfo) -> bool {
    let (a, b) = (mac_bytes(&virtual_adapter.mac), mac_bytes(&card.mac));
    let mac_match =
        a.len() == 6 && b.len() == 6 && a.iter().zip(&b).filter(|(x, y)| x == y).count() >= 5;
    mac_match || base_description(&virtual_adapter.description) == base_description(&card.description)
}

fn mac_bytes(mac: &str) -> Vec<u8> {
    mac.split(':')
        .filter_map(|h| u8::from_str_radix(h, 16).ok())
        .collect()
}

fn base_description(d: &str) -> &str {
    match d.rsplit_once(" #") {
        Some((base, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => base,
        _ => d,
    }
}

pub(super) fn hosted_capable(a: &AdapterInfo, capable: &[GUID]) -> bool {
    luid_to_guid(a.luid).is_some_and(|g| capable.contains(&g))
}

/// De WLAN-API spreekt in interface-GUID's, `GetAdaptersAddresses` in LUID's.
fn luid_to_guid(luid: u64) -> Option<GUID> {
    let net_luid = NET_LUID_LH { Value: luid };
    let mut guid = GUID::zeroed();
    (unsafe { ConvertInterfaceLuidToGuid(&net_luid, &mut guid) } == NO_ERROR).then_some(guid)
}

/// LUID's van alle adapters die nu UP zijn: de nulmeting voor `wait_for_new_wifi_adapter`.
pub(super) fn up_luids() -> HashSet<u64> {
    adapter::list_adapters()
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.is_up)
        .map(|a| a.luid)
        .collect()
}

/// Wacht tot er een WiFi-adapter UP komt die bij de nulmeting nog niet bestond: dat is de
/// virtuele adapter van het toegangspunt.
///
/// Zoek NIET alleen op de omschrijving ("Wi-Fi Direct", "Hosted Network"): lang niet elke
/// chip noemt hem zo. Op een Qualcomm FastConnect 7800 erft de virtuele adapter letterlijk
/// de naam van de fysieke kaart, waardoor de hotspot wel startte maar hier werd afgebroken.
/// Soort (WiFi) plus "was er nog niet" klopt overal; `prefer` geeft alleen de doorslag als
/// er meer dan een kandidaat tegelijk opkomt.
pub(super) fn wait_for_new_wifi_adapter(up_before: &HashSet<u64>, prefer: &str) -> Result<String, String> {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Ok(list) = adapter::list_adapters() {
            let fresh: Vec<&AdapterInfo> = list
                .iter()
                .filter(|a| {
                    a.is_up && !up_before.contains(&a.luid) && a.kind == AdapterKind::WiFi
                })
                .collect();
            let pick = fresh
                .iter()
                .copied()
                .find(|a| a.description.to_ascii_lowercase().contains(prefer))
                .or_else(|| fresh.first().copied());
            if let Some(a) = pick {
                return Ok(a.friendly_name.clone());
            }
        }
        if Instant::now() > deadline {
            return Err(super::not_started());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(name: &str, desc: &str, mac: &str) -> AdapterInfo {
        AdapterInfo {
            friendly_name: name.into(),
            description: desc.into(),
            luid: 0,
            mac: mac.into(),
            kind: AdapterKind::WiFi,
            is_up: true,
            is_dhcp: false,
            current_ip: None,
            current_subnet: None,
            current_gateway: None,
            dns_servers: vec![],
        }
    }

    /// Gemeten op een pc met een Qualcomm FastConnect 7800 (ingebouwd) en een UGREEN
    /// USB-stick, 26-10-2026.
    #[test]
    fn only_physical_cards_are_listed() {
        assert!(is_physical_wifi(&fake("Wi-Fi", "Qualcomm FastConnect 7800", "dc:56:7b:00:00:01")));
        assert!(is_physical_wifi(&fake("Wi-Fi 6", "UGREEN Wi-Fi 6 USB Adapter", "6c:1f:f7:00:00:02")));
        // Wi-Fi Direct-adapter: lokaal toegekend MAC, zelfde naam als de kaart.
        assert!(!is_physical_wifi(&fake("Wi-Fi 5", "Qualcomm FastConnect 7800 #5", "1e:56:7b:00:00:01")));
        // HBS-tweeling van de Qualcomm: ook een lokaal MAC.
        assert!(!is_physical_wifi(&fake("Wi-Fi 3", "Qualcomm FastConnect 7800 #3", "fe:56:7b:00:00:01")));
        // Hosted network: globaal ogend MAC, maar "Virtual" in de naam.
        assert!(!is_physical_wifi(&fake(
            "LAN-verbinding* 9",
            "Microsoft Hosted Network Virtual Adapter",
            "6c:1f:f7:00:00:03"
        )));
    }

    #[test]
    fn virtual_adapter_is_matched_to_its_card() {
        let qualcomm = fake("Wi-Fi", "Qualcomm FastConnect 7800 Network Adapter", "dc:56:7b:00:00:01");
        let ugreen = fake("Wi-Fi 6", "UGREEN Wi-Fi 6 USB Adapter", "6c:1f:f7:00:00:02");
        let wfd = fake("Wi-Fi 5", "Qualcomm FastConnect 7800 Network Adapter #5", "1e:56:7b:00:00:01");
        let hosted = fake("LAN-verbinding* 9", "Microsoft Hosted Network Virtual Adapter", "6c:1f:f7:00:00:03");
        assert!(same_card(&wfd, &qualcomm));
        assert!(!same_card(&wfd, &ugreen));
        assert!(same_card(&hosted, &ugreen));
        assert!(!same_card(&hosted, &qualcomm));
    }

    /// Toont de kaartenlijst zoals de DHCP-tab die krijgt, met de hosted-network-vlag van de
    /// driver: `cargo test --lib cards_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn cards_live() {
        for c in cards() {
            println!("{:<12} hosted={:<5} {}", c.friendly_name, c.hosted_capable, c.description);
        }
    }
}
