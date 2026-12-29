//! Ingebouwde DHCPv4-server (RFC 2131) voor veldgebruik.
//!
//! Scenario: een netwerk zonder DHCP-server, of een apparaat op DHCP dat met een directe
//! (cross)kabel aan de laptop hangt. T8-Lan zet de gekozen adapter op een statisch IP
//! (standaard 192.168.8.8/24, zonder gateway) en deelt adressen uit een kleine pool
//! (standaard 192.168.8.100 t/m .149).
//!
//! Bewust beperkt tot één adapter: de socket bindt op het IP van die adapter, dus
//! DISCOVER-broadcasts via WiFi of een andere kaart worden nooit beantwoord. Zolang de
//! kabel niet is aangesloten heeft Windows dat IP nog niet actief en faalt de bind; de
//! serverthread probeert het dan elke seconde opnieuw ("wacht op link").
//!
//! Twee DHCP-servers op een netwerk leggen het plat. Antwoordt er al een andere (zie
//! [`rival`]), dan vraagt het venster een extra bevestiging. Was er geen en komt er later een
//! bij, dan stopt de server vanzelf. Wie bevestigt, krijgt twee servers naast elkaar.
//!
//! Bij stoppen (of afsluiten van de app) krijgt de adapter zijn vorige configuratie terug.

mod leases;
mod packet;
mod pool;
mod rival;
mod serve;

pub use pool::DhcpConfig;

use crate::changes;
use crate::network::hotspot::HotspotInfo;
use crate::recovery;
use crate::switching::{self, PreviousConfig};
use leases::{Lease, Shared};
use pool::Pool;
use rival::Watch;
use serde::Serialize;
use serve::Worker;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tauri::{AppHandle, Emitter, Manager};

/// Event naar de UI met de volledige [`DhcpStatus`] bij elke wijziging.
const STATUS_EVENT: &str = "dhcp-status";
/// Event voor de pop-up als de server vanzelf stopte.
const RIVAL_EVENT: &str = "dhcp-rival";

/// Toestand zoals de UI die toont.
#[derive(Debug, Clone, Serialize, Default)]
pub struct DhcpStatus {
    pub running: bool,
    pub adapter: Option<String>,
    pub server_ip: Option<String>,
    pub pool: Option<String>,
    /// `true` zodra de socket op het server-IP gebonden is (adapter heeft link + IP).
    pub listening: bool,
    pub leases: Vec<Lease>,
    pub error: Option<String>,
    /// Gevuld als de server op een eigen WiFi-hotspot draait.
    pub hotspot: Option<HotspotInfo>,
    /// De andere DHCP-server waardoor de onze niet startte, of vanzelf stopte.
    pub rival: Option<Ipv4Addr>,
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    shared: Arc<Mutex<Shared>>,
    adapter: String,
    restore: PreviousConfig,
    /// Wij zetten het adres erop, en niet de hotspot of de gebruiker.
    borrowed: bool,
    pool: Pool,
}

/// Door Tauri beheerde servertoestand (één server tegelijk). De hotspot staat er los van:
/// die kan draaien zonder DHCP-server (apparaten met een vast IP) en de UI moet dat blijven
/// zien, dus hij hoort bij de status en niet bij de draaiende server.
#[derive(Default)]
pub struct DhcpServer {
    inner: Mutex<Option<Running>>,
    hotspot: Mutex<Option<HotspotInfo>>,
    rival: Mutex<Option<Ipv4Addr>>,
}

impl DhcpServer {
    pub fn is_running(&self) -> bool {
        self.inner.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    /// De kaart waarop de server draait.
    pub fn adapter(&self) -> Option<String> {
        self.inner.lock().ok()?.as_ref().map(|run| run.adapter.clone())
    }

    /// Onthoud (of vergeet) de hotspot waar de server bij hoort; zichtbaar in elke status.
    pub fn set_hotspot(&self, info: Option<HotspotInfo>) {
        if let Ok(mut g) = self.hotspot.lock() {
            *g = info;
        }
    }

    fn hotspot_info(&self) -> Option<HotspotInfo> {
        self.hotspot.lock().ok().and_then(|g| g.clone())
    }

    fn set_rival(&self, ip: Option<Ipv4Addr>) {
        if let Ok(mut g) = self.rival.lock() {
            *g = ip;
        }
    }

    pub fn status(&self) -> DhcpStatus {
        let idle = DhcpStatus {
            hotspot: self.hotspot_info(),
            rival: self.rival.lock().ok().and_then(|g| *g),
            ..DhcpStatus::default()
        };
        let Ok(guard) = self.inner.lock() else {
            return idle;
        };
        match guard.as_ref() {
            Some(run) => running_status(&run.pool, &run.shared, &run.adapter, idle.hotspot),
            None => idle,
        }
    }

    /// Start de server op `adapter_name`: zet de adapter op het server-IP (zonder
    /// gateway), onthoudt de vorige configuratie en start de luisterthread. Staat het
    /// server-IP er al statisch op (zoals op de hotspot-adapter), dan blijft dat ook na
    /// `stop` staan. `dns` zijn de servers voor de clients; leeg is het server-IP zelf.
    ///
    /// Is er al een andere DHCP-server, dan blijft alles zoals het was en staat die in
    /// [`DhcpStatus::rival`]. Met `beside_rival` start hij toch.
    ///
    /// Alleen met de beurt van [`switching::wait_turn`], zoals `dhcp_start` en `hotspot_start` doen:
    /// daarom mag `is_running` vooraf kijken en het slot pas later genomen worden.
    pub fn start(
        &self,
        app: &AppHandle,
        adapter_name: &str,
        cfg: &DhcpConfig,
        dns: [Option<Ipv4Addr>; 2],
        beside_rival: bool,
    ) -> Result<(), String> {
        let mut pool = Pool::parse(cfg)?;
        pool.dns = dns;
        let hotspot = self.hotspot_info();
        if self.is_running() {
            return Err(already_running());
        }
        self.set_rival(None);
        let restore = switching::capture_current(adapter_name)
            .ok_or_else(|| say!(
                "De netwerkkaart '{adapter_name}' is er niet meer. Sluit hem weer aan of kies een andere kaart.",
                "Network card '{adapter_name}' is gone. Plug it back in or choose another card."
            ))?;

        // Kijken voor er iets aan de kaart verandert. Zonder verbinding kan dat nog niet; dan
        // doet de serverdraad het zodra die er is.
        let card = restore.ip.as_deref().and_then(|ip| ip.parse().ok()).filter(|_| !beside_rival && hotspot.is_none());
        let watch = match card {
            Some(ip) => Watch::open(ip, None)?,
            None => None,
        };
        let checked = watch.is_some();
        if let Some(ip) = watch.and_then(|mut w| w.look(|| false)) {
            self.set_rival(Some(ip));
            emit_status(app, self.status());
            return Ok(());
        }

        let mut guard = self.inner.lock().map_err(crate::text::unexpected)?;
        let already_set = !restore.was_dhcp
            && restore.ip.as_deref() == Some(&pool.server.to_string())
            && restore.subnet.as_deref() == Some(&pool.mask.to_string())
            && restore.gateway.is_none();
        if !already_set {
            if !recovery::remember_dhcp(pool.server.to_string(), restore.clone()) {
                switching::notice(app, &recovery::no_safety_net());
            }
            changes::borrow(adapter_name, pool.server, pool.mask).inspect_err(|_| recovery::forget_dhcp())?;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(Shared::default()));
        let teller = app.clone();
        let worker = Worker {
            tell: Box::new(move |status| emit_status(&teller, status)),
            adapter: adapter_name.to_string(),
            pool,
            shared: Arc::clone(&shared),
            stop: Arc::clone(&stop),
            hotspot,
            beside_rival,
            checked,
        };
        let (handle, this_run, card) = (app.clone(), Arc::clone(&stop), adapter_name.to_string());
        let thread = std::thread::Builder::new()
            .name("t8-dhcp".into())
            .spawn(move || {
                if let Some(ip) = worker.run() {
                    stopped_by_rival(&handle, &this_run, &card, ip);
                }
            })
            .map_err(crate::text::unexpected)?;
        *guard = Some(Running {
            stop,
            thread: Some(thread),
            shared,
            adapter: adapter_name.to_string(),
            restore,
            borrowed: !already_set,
            pool,
        });
        drop(guard);
        emit_status(app, self.status());
        Ok(())
    }

    /// Laat het venster zien hoe het nu staat.
    pub fn announce(&self, app: &AppHandle) {
        emit_status(app, self.status());
    }

    /// Stop de server en zet de adapter terug op de vorige configuratie.
    pub fn stop(&self, app: &AppHandle) -> Result<(), String> {
        let run = {
            let mut guard = self.inner.lock().map_err(crate::text::unexpected)?;
            guard.take()
        };
        let Some(mut run) = run else {
            return Ok(());
        };
        run.stop.store(true, Ordering::SeqCst);
        if let Some(t) = run.thread.take() {
            let _ = t.join();
        }
        // Via het hulpdeel hoort een adres dat er al stond bij de hotspot; die geeft het zelf terug.
        let result = if run.borrowed || changes::helper().is_none() {
            switching::tell_restoring(app, &run.adapter);
            changes::give_back(&run.restore)
        } else {
            Ok(())
        };
        if result.is_ok() {
            recovery::forget_dhcp();
        }
        emit_status(app, self.status());
        result
    }
}

/// Er is een andere DHCP-server bij gekomen: de serverdraad antwoordt al niet meer. Zet de
/// kaart terug en toon het in het venster. Op een eigen draad, want `stop` wacht op de serverdraad.
fn stopped_by_rival(app: &AppHandle, run: &Arc<AtomicBool>, card: &str, ip: Ipv4Addr) {
    let (app, run, card) = (app.clone(), Arc::clone(run), card.to_string());
    std::thread::spawn(move || {
        let _turn = switching::wait_turn();
        let server = app.state::<Arc<DhcpServer>>();
        let same_run = |r: &Running| Arc::ptr_eq(&r.stop, &run);
        if !server.inner.lock().is_ok_and(|g| g.as_ref().is_some_and(same_run)) {
            return; // Intussen al door de gebruiker gestopt.
        }
        server.set_rival(Some(ip));
        let restored = server.stop(&app);
        crate::tray::show_main(&app, None);
        let _ = app.emit(RIVAL_EVENT, serde_json::json!({ "ip": ip, "adapter": card }));
        if let Err(e) = restored {
            switching::fail(&app, "dhcp", e);
        }
    });
}

pub fn already_running() -> String {
    say!(
        "De DHCP-server draait al. Zet die eerst uit.",
        "The DHCP server is already running. Switch it off first."
    )
}

fn emit_status(app: &AppHandle, status: DhcpStatus) {
    let _ = app.emit(STATUS_EVENT, status);
}

/// De stand van een draaiende server.
fn running_status(
    pool: &Pool,
    shared: &Arc<Mutex<Shared>>,
    adapter: &str,
    hotspot: Option<HotspotInfo>,
) -> DhcpStatus {
    let (leases, listening, error) = match shared.lock() {
        Ok(s) => (s.leases.clone(), s.listening, s.error.clone()),
        Err(_) => (Vec::new(), false, None),
    };
    DhcpStatus {
        running: true,
        adapter: Some(adapter.to_string()),
        server_ip: Some(pool.server.to_string()),
        pool: Some(pool.label()),
        listening,
        leases,
        error,
        hotspot,
        rival: None,
    }
}
