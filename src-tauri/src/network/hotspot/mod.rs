//! WiFi-hotspot: een toegangspunt (gewone SSID + WPA2-wachtwoord) op een virtuele adapter
//! die de hotspot zelf van het server-IP (standaard 192.168.8.8) voorziet en bij stoppen
//! weer vrijgeeft. De eigen DHCP-server kan er optioneel op draaien, met dezelfde
//! instellingen als bij een directe kabel.
//!
//! Waarom niet de Windows "Mobiele hotspot": die hangt aan Internet Connection Sharing,
//! met een vast 192.168.137.1 en een eigen DHCP-server, en eist een te delen verbinding.
//!
//! De gebruiker kiest een WiFi-kaart. Windows laat dat bij geen enkele techniek
//! rechtstreeks kiezen, dus deze module kiest de techniek die daar het beste kan landen en
//! controleert het na de start:
//!
//! - Wi-Fi Direct: een "autonome group owner" met legacy-instellingen, zodat ook camera's
//!   en telefoons zonder Wi-Fi Direct kunnen verbinden. Werkt op vrijwel elke ingebouwde
//!   kaart sinds Windows 10; Windows kiest zelf de kaart, in de praktijk de ingebouwde.
//! - Hosted network (`netsh wlan hostednetwork`): door Microsoft afgeschaft en op moderne
//!   ingebouwde chips weg, maar door veel USB-adapters nog ondersteund. Windows pakt de
//!   eerste kaart die het kan; of een kaart het kan, zegt de driver zelf (`wifi.rs`).
//!
//! Na de start wordt aan het MAC-adres (en de omschrijving) gecontroleerd of de virtuele
//! adapter van de gekozen kaart afstamt. Zo niet, dan gaat die techniek weer uit en komt de
//! andere aan de beurt; lukt geen van beide, dan één duidelijke fout.

mod cards;
mod hosted;
mod wifi_direct;

pub use cards::{cards, HotspotCard};

use crate::changes;
use crate::network::{adapter, ip, nat, wifi, AdapterInfo};
use crate::settings::KNOWN_HOTSPOT_PASSWORD;
use cards::{hosted_capable, physical_cards, same_card};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use wifi_direct::WifiDirect;

/// Techniek waarmee het toegangspunt is opgezet; zie de moduledocumentatie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HotspotMethod {
    WifiDirect,
    HostedNetwork,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotspotInfo {
    pub ssid: String,
    /// Friendly name van de virtuele adapter waarop het toegangspunt draait.
    pub adapter: String,
    pub method: HotspotMethod,
    /// Server-IP en masker op de virtuele adapter; ook de basis voor de NAT-regel.
    pub server_ip: Ipv4Addr,
    pub subnet: Ipv4Addr,
    /// Internet delen staat aan (WinNAT-regel actief, zie `nat.rs`).
    pub internet: bool,
}

#[derive(Default)]
pub struct Hotspot {
    wifi_direct: WifiDirect,
    info: Mutex<Option<HotspotInfo>>,
    /// De hotspot is uit, maar internet delen ging niet mee uit. De volgende `stop` doet het nog eens.
    still_sharing: AtomicBool,
}

impl Hotspot {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn info(&self) -> Option<HotspotInfo> {
        self.info.lock().ok().and_then(|g| g.clone())
    }

    pub fn is_running(&self) -> bool {
        self.info().is_some()
    }

    /// Start het toegangspunt op `card` (friendly name; `None` laat Windows kiezen), zet
    /// `server_ip`/`subnet` op de virtuele adapter, met `internet` ook de NAT-regel, en
    /// geef terug waar het draait.
    pub fn start(
        &self,
        ssid: &str,
        passphrase: &str,
        card: Option<&str>,
        server_ip: Ipv4Addr,
        subnet: Ipv4Addr,
        internet: bool,
    ) -> Result<HotspotInfo, String> {
        let ssid = ssid.trim();
        check(ssid, passphrase)?;
        if self.is_running() {
            return Err(say!(
                "De hotspot staat al aan.",
                "The hotspot is already on."
            ));
        }
        let target = match card {
            None => None,
            Some(name) => Some(
                physical_cards()
                    .into_iter()
                    .find(|a| a.friendly_name == name)
                    .ok_or_else(|| say!(
                        "De WiFi-kaart '{name}' is er niet meer. Sluit hem weer aan of kies een andere kaart.",
                        "WiFi card '{name}' is gone. Plug it back in or choose another card."
                    ))?,
            ),
        };

        let (adapter, method) = self.raise(ssid, passphrase, target.as_ref())?;
        // Windows zet de virtuele adapter eerst op APIPA; even wachten voordat netsh erop
        // schrijft. De hotspot is eigenaar van dit adres en geeft het bij `stop` weer vrij.
        std::thread::sleep(Duration::from_millis(500));
        configure(&adapter, server_ip, subnet, internet).inspect_err(|_| self.stop_method(method))?;
        // `configure` zette de oude regel uit, of er staat nu een nieuwe voor in de plaats.
        self.still_sharing.store(false, Ordering::SeqCst);

        let info = HotspotInfo {
            ssid: ssid.to_string(),
            adapter,
            method,
            server_ip,
            subnet,
            internet,
        };
        if let Ok(mut g) = self.info.lock() {
            *g = Some(info.clone());
        }
        Ok(info)
    }

    /// Zet een toegangspunt op met de eerste techniek die op `target` landt, en geef de
    /// virtuele adapter en die techniek terug.
    fn raise(
        &self,
        ssid: &str,
        passphrase: &str,
        target: Option<&AdapterInfo>,
    ) -> Result<(String, HotspotMethod), String> {
        let mut last_err = not_started();
        for method in plan_for(target) {
            let started = match method {
                HotspotMethod::WifiDirect => self.wifi_direct.start(ssid, passphrase),
                HotspotMethod::HostedNetwork => hosted::start(ssid, passphrase),
            };
            match (started, target) {
                (Err(e), _) => last_err = e,
                (Ok(name), Some(card)) if !landed_on(&name, card) => {
                    self.stop_method(method);
                    let chosen = &card.friendly_name;
                    last_err = say!(
                        "Windows kan de hotspot niet op '{chosen}' zetten. Kies bij WiFi-kaart Automatisch of een andere kaart.",
                        "Windows cannot put the hotspot on '{chosen}'. At WiFi card, choose Automatic or another card."
                    );
                }
                (Ok(name), _) => return Ok((name, method)),
            }
        }
        Err(last_err)
    }

    /// Internet delen live aan- of uitzetten op een draaiende hotspot: alleen de NAT-regel
    /// wisselt, de DNS-servers deelt de DHCP-server toch al uit. Zonder hotspot is het
    /// een no-op; de instelling geldt dan bij de volgende start.
    pub fn set_internet(&self, enabled: bool) -> Result<(), String> {
        self.switch_internet(enabled, changes::share, changes::unshare)
    }

    fn switch_internet(
        &self,
        enabled: bool,
        share: impl FnOnce(Ipv4Addr, Ipv4Addr) -> Result<(), String>,
        unshare: impl FnOnce() -> bool,
    ) -> Result<(), String> {
        let mut guard = self.info.lock().map_err(crate::text::unexpected)?;
        let Some(info) = guard.as_mut() else {
            return Ok(());
        };
        if enabled && !info.internet {
            share(info.server_ip, info.subnet)?;
        } else if !enabled && info.internet && !unshare() {
            return Err(still_shared());
        }
        info.internet = enabled;
        Ok(())
    }

    /// `false`: internet delen ging niet uit. Laat de herstelgegevens dan staan, zodat de volgende start
    /// het nog eens doet.
    #[must_use]
    pub fn stop(&self) -> bool {
        self.stop_with(changes::unshare, changes::free)
    }

    fn stop_with(&self, unshare: impl FnOnce() -> bool, free: impl FnOnce(&str)) -> bool {
        let info = self.info.lock().ok().and_then(|mut g| g.take());
        let left = self.still_sharing.load(Ordering::SeqCst);
        // NAT en het server-IP weer vrijgeven vóór de adapter verdwijnt: Windows bewaart de
        // configuratie van een verdwenen virtuele adapter, en een volgende start op een
        // andere kaart zou dan op "het object bestaat al" stuklopen.
        let off = !(left || info.as_ref().is_some_and(|i| i.internet)) || unshare();
        self.still_sharing.store(!off, Ordering::SeqCst);
        if let Some(info) = info {
            free(&info.adapter);
            self.stop_method(info.method);
        }
        off
    }

    fn stop_method(&self, method: HotspotMethod) {
        match method {
            HotspotMethod::WifiDirect => self.wifi_direct.stop(),
            HotspotMethod::HostedNetwork => hosted::stop(),
        }
    }
}

fn not_started() -> String {
    say!(
        "De hotspot starten lukte niet. Controleer of WiFi aan staat, of kies een andere WiFi-kaart.",
        "Could not start the hotspot. Check that WiFi is switched on, or choose another WiFi card."
    )
}

fn landed_on(adapter_name: &str, card: &AdapterInfo) -> bool {
    adapter::list_adapters()
        .unwrap_or_default()
        .iter()
        .find(|a| a.friendly_name == adapter_name)
        .is_some_and(|a| same_card(a, card))
}

/// Zet het adres op de virtuele adapter en, met `internet`, de NAT-regel.
fn configure(adapter: &str, server_ip: Ipv4Addr, subnet: Ipv4Addr, internet: bool) -> Result<(), String> {
    changes::borrow(adapter, server_ip, subnet)?;
    if internet {
        return changes::share(server_ip, subnet).inspect_err(|_| {
            changes::free(adapter);
        });
    }
    // Een oude NAT-regel (na een crash of hard afsluiten) zou anders stilletjes
    // toch internet delen op een hotspot die gesloten hoort te zijn.
    if !changes::unshare() {
        changes::free(adapter);
        return Err(still_shared());
    }
    Ok(())
}

pub fn still_shared() -> String {
    say!(
        "Internet delen ging niet uit. Sluit T8-Lan en start het opnieuw.",
        "Internet sharing could not be switched off. Close T8-Lan and start it again."
    )
}

/// Ruim een hotspot op van een vorig proces dat hard stopte. Een Wi-Fi Direct-hotspot
/// verdween met dat proces; een hosted network draait door en de NAT-regel blijft bestaan.
/// `holds_ip`: de adapter heeft nog het server-IP. Rechtstreeks en niet via `changes`, want dit
/// draait alleen als beheerder (`recovery::clean_up`), nooit via het hulpdeel. `false`: internet delen
/// ging niet uit.
#[must_use]
pub fn clean_up_leftover(info: &HotspotInfo, holds_ip: bool) -> bool {
    // Altijd, want internet delen kan na de start nog aangezet zijn.
    nat::disable();
    if holds_ip {
        let _ = ip::set_dhcp(&info.adapter);
    }
    if info.method == HotspotMethod::HostedNetwork {
        hosted::stop();
    }
    nat::is_off()
}

/// Volgorde van technieken. Hosted network landt gegarandeerd op een kaart die het kan, dus
/// die gaat voor zodra er echt iets te kiezen valt. Met één kaart, of zonder keuze, is
/// Wi-Fi Direct de moderne eerste keus en hosted network de uitwijk.
fn plan_for(target: Option<&AdapterInfo>) -> Vec<HotspotMethod> {
    use HotspotMethod::*;
    let Some(t) = target else {
        return vec![WifiDirect, HostedNetwork];
    };
    let hosted = hosted_capable(t, &wifi::hosted_network_capable());
    if hosted && physical_cards().len() > 1 {
        vec![HostedNetwork, WifiDirect]
    } else if hosted {
        vec![WifiDirect, HostedNetwork]
    } else {
        vec![WifiDirect]
    }
}

/// Mag de hotspot met deze naam en dit wachtwoord aan? Los van het starten, zodat de proeven nooit
/// een echte hotspot aanzetten.
pub(crate) fn check(ssid: &str, passphrase: &str) -> Result<(), String> {
    if ssid.is_empty() || ssid.len() > 32 {
        return Err(say!(
            "De netwerknaam moet 1 tot en met 32 tekens zijn; een letter met een accent telt dubbel.",
            "The network name must be 1 to 32 characters; an accented letter counts twice."
        ));
    }
    if !(8..=63).contains(&passphrase.len()) || !passphrase.is_ascii() {
        return Err(say!(
            "Het wachtwoord moet 8 tot en met 63 tekens zijn, zonder letters met een accent.",
            "The password must be 8 to 63 characters, without accented letters."
        ));
    }
    if passphrase == KNOWN_HOTSPOT_PASSWORD {
        return Err(say!(
            "Kies eerst een eigen wachtwoord. {passphrase} staat in de handleiding, dus iedereen kent het.",
            "Choose your own password first. {passphrase} is in the manual, so everyone knows it."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: Ipv4Addr = Ipv4Addr::new(192, 168, 8, 8);
    const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);

    /// Het venster en de herstelgegevens van een vorige versie lezen adressen als tekst.
    #[test]
    fn addresses_stay_text_outside() {
        let text = r#"{"ssid":"T8","adapter":"Wi-Fi 2","method":"wifi-direct","server_ip":"192.168.8.8","subnet":"255.255.255.0","internet":false}"#;
        let info: HotspotInfo = serde_json::from_str(text).unwrap();
        assert_eq!((info.server_ip, info.subnet), (IP, MASK));
        assert_eq!(serde_json::to_string(&info).unwrap(), text);
    }

    #[test]
    fn validates_ssid_and_passphrase() {
        assert_eq!(check("T8-Lan", "eigen-keuze"), Ok(()));
        assert_eq!(check(&"x".repeat(32), &"w".repeat(63)), Ok(()));
        for ssid in ["", &"x".repeat(33)] {
            assert!(check(ssid, "eigen-keuze").is_err(), "{ssid:?}");
        }
        for passphrase in ["", "kort", "zeven-7", &"w".repeat(64), "wachtwoord-é"] {
            assert!(check("T8-Lan", passphrase).is_err(), "{passphrase:?}");
        }
    }

    #[test]
    fn the_password_from_the_manual_is_refused() {
        let default = crate::settings::DhcpSettings::default().hotspot_password;
        let refused = check("T8-Lan", &default);
        assert!(refused.is_err());
        // Ook bij het starten zelf. De kaart bestaat niet, dus er gaat nooit echt iets aan.
        let started = Hotspot::new().start("T8-Lan", &default, Some("kaart die er niet is"), IP, MASK, false);
        assert_eq!(started.map(|_| ()), refused);
    }

    /// Een hotspot die "draait", zonder iets aan Windows te doen.
    fn running(internet: bool) -> Hotspot {
        let info = HotspotInfo {
            ssid: "T8".into(),
            adapter: "Proefkaart".into(),
            method: HotspotMethod::WifiDirect,
            server_ip: IP,
            subnet: MASK,
            internet,
        };
        Hotspot { info: Mutex::new(Some(info)), ..Hotspot::default() }
    }

    /// Adviseur 28-12: stoppen zet internet delen ook echt uit, voor de kaart vrijkomt.
    #[test]
    fn stopping_also_stops_sharing() {
        for (internet, goes_off) in [(true, true), (true, false), (false, true)] {
            let (h, did) = (running(internet), std::cell::RefCell::new(Vec::new()));
            let off = h.stop_with(
                || {
                    did.borrow_mut().push("delen uit".to_string());
                    goes_off
                },
                |card| did.borrow_mut().push(card.to_string()),
            );
            let wanted: &[&str] = if internet { &["delen uit", "Proefkaart"] } else { &["Proefkaart"] };
            assert_eq!(*did.borrow(), wanted);
            assert_eq!(off, goes_off, "een regel die blijft staan, moet gemeld worden");
            assert!(!h.is_running());
        }
    }

    /// Bij het afsluiten stopt T8-Lan alles nog eens. Zegt dat dan ten onrechte "uit", dan zijn de
    /// herstelgegevens weg en blijft internet delen voorgoed aan.
    #[test]
    fn a_second_stop_tries_again() {
        let h = running(true);
        let tries = std::cell::Cell::new(0);
        let stop = |goes_off: bool| {
            h.stop_with(
                || {
                    tries.set(tries.get() + 1);
                    goes_off
                },
                |_| (),
            )
        };
        assert!(!stop(false));
        assert!(!stop(false), "nog steeds aan, dus niet vergeten");
        assert!(stop(true));
        assert!(stop(false), "er is niets meer om uit te zetten");
        assert_eq!(tries.get(), 3);
    }

    #[test]
    fn sharing_that_does_not_go_off_stays_on_in_the_window() {
        let h = running(true);
        fn share(_: Ipv4Addr, _: Ipv4Addr) -> Result<(), String> {
            panic!("aanzetten was niet de vraag")
        }
        assert!(h.switch_internet(false, share, || false).is_err());
        assert!(h.info().unwrap().internet);
        assert_eq!(h.switch_internet(false, share, || true), Ok(()));
        assert!(!h.info().unwrap().internet);
    }

    /// Live-test op een machine met WiFi, als administrator (zet een IP via netsh):
    /// `cargo test --lib hotspot_live -- --ignored --nocapture`.
    /// Zet `T8_HOTSPOT_CARD` op een friendly name om een kaart te kiezen, en
    /// `T8_HOTSPOT_INTERNET=1` om ook de NAT-regel te zetten.
    #[test]
    #[ignore]
    fn hotspot_live() {
        let card = std::env::var("T8_HOTSPOT_CARD").ok();
        let internet = std::env::var("T8_HOTSPOT_INTERNET").is_ok_and(|v| v == "1");
        let h = Hotspot::new();
        let info = h
            .start("T8-Lan-test", "eigen-keuze", card.as_deref(), IP, MASK, internet)
            .expect("hotspot start");
        println!("hotspot actief: {info:?}");
        std::thread::sleep(Duration::from_secs(8));
        assert!(h.stop(), "internet delen staat nog aan");
        assert!(!h.is_running());
    }
}
