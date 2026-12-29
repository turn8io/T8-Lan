//! Wat MCP met T8-Lan kan: precies de knoppen van het venster, als lijst. De echte uitvoering
//! (`app.rs`) roept dezelfde functies aan als het venster; de proeven gebruiken een nep-T8-Lan.

use serde_json::Value;

/// Een handeling van het venster. Elke opdracht uit `lib.rs` hoort hier bij een van deze, of staat
/// in [`super::paths::NOT_VIA_MCP`] met de reden.
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    // Lezen
    Adapters,
    Status(Option<String>),
    WifiNetworks,
    Settings,
    UndoRedo,
    DhcpStatus,
    HotspotCards,
    Autostart,
    Conflict(String),
    // Schrijven
    SetDhcp(String),
    Renew(String),
    SetStatic { card: String, ip: String },
    Undo,
    Redo,
    DhcpStart { card: String, beside_rival: bool },
    DhcpStop,
    HotspotStart,
    HotspotStop,
    HotspotInternet(bool),
    SetAutostart(bool),
    SsidWatcher(bool),
    Hotkeys(serde_json::Map<String, Value>),
    /// De wijziging, en de stand die de vraag toonde: is die intussen anders, dan gebeurt er niets.
    ChangeSettings(serde_json::Map<String, Value>, serde_json::Map<String, Value>),
    // Netwerkverkeer, wijzigt niets op de pc
    Scan { card: String, target: Option<String> },
    Ping { target: String, times: u32 },
}

pub trait Lan {
    fn version(&self) -> String;
    fn run(&self, call: Call) -> Result<Value, String>;
    /// Vraag in het venster of dit mag (Adviseur M1: `bevestig` komt van de assistent, niet van een
    /// mens). `true` als de gebruiker ja zegt of het vragen in het venster heeft uitgezet.
    fn allowed(&self, what: &str) -> bool;
    /// Of [`Lan::allowed`] het echt aan de gebruiker vraagt (of dat in het venster is uitgezet).
    fn asks(&self) -> bool;
    /// Een regel in het logboek van Windows, zonder geheimen.
    fn note(&self, line: &str);
}

mod app;
pub use app::App;

/// Een T8-Lan dat niets doet en bij elke tool zegt waarom: MCP staat uit, het venster draait niet,
/// of er komen te veel aanroepen. De gids en de toollijst blijven er wel.
pub struct Refuse(pub String);

impl Lan for Refuse {
    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }
    fn run(&self, _: Call) -> Result<Value, String> {
        Err(self.0.clone())
    }
    /// Ja, want [`Lan::run`] weigert toch, en zegt waarom; "de gebruiker zei nee" klopt hier niet.
    fn allowed(&self, _: &str) -> bool {
        true
    }
    fn asks(&self) -> bool {
        true
    }
    fn note(&self, _: &str) {}
}
