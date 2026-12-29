pub mod adapter;
pub mod address;
pub mod dhcp;
pub mod dns;
pub mod hotspot;
pub mod ip;
pub mod nat;
pub mod netsh;
pub mod ping;
pub mod registry;
pub mod scan;
pub mod wifi;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub friendly_name: String,
    pub description: String,
    pub luid: u64,
    /// MAC-adres in kleine letters met dubbele punten ("dc:56:7b:00:00:1b"), leeg als onbekend.
    pub mac: String,
    pub kind: AdapterKind,
    pub is_up: bool,
    pub is_dhcp: bool,
    pub current_ip: Option<String>,
    pub current_subnet: Option<String>,
    pub current_gateway: Option<String>,
    pub dns_servers: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AdapterKind {
    Ethernet,
    WiFi,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrentStatus {
    pub adapter: Option<AdapterInfo>,
    pub state: StatusState,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StatusState {
    Idle,
    Busy,
    Success,
    Error,
    WaitingDhcp,
}
