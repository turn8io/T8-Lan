//! Wat de WiFi-kaarten van deze pc zeggen: met welk netwerk ze verbonden zijn, welke netwerken er
//! in de buurt zijn, en of de driver nog een hotspot met de oude techniek kan maken.

use std::ffi::c_void;
use windows::core::{BOOL, GUID};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_current_connection, wlan_intf_opcode_hosted_network_capable,
    wlan_interface_state_connected, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetAvailableNetworkList, WlanOpenHandle, WlanQueryInterface, DOT11_SSID,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE,
};

/// WLAN client API-versie (v2; vereist op Windows Vista en nieuwer).
const WLAN_CLIENT_VERSION: u32 = 2;

/// Open een WLAN-handle, enumereer de interfaces en roep `f` aan voor elke interface.
/// De handle wordt altijd weer gesloten. Faalt alleen als de handle niet te openen is;
/// als er geen interfaces zijn loopt `f` simpelweg nul keer.
fn for_each_interface<F>(mut f: F) -> Result<(), String>
where
    F: FnMut(HANDLE, &GUID),
{
    let mut client_handle = HANDLE::default();
    let mut negotiated = 0u32;
    let open =
        unsafe { WlanOpenHandle(WLAN_CLIENT_VERSION, None, &mut negotiated, &mut client_handle) };
    if open != 0 {
        return Err(say!(
            "WiFi is niet beschikbaar. Controleer of deze pc een WiFi-kaart heeft en of die aan staat. (code {open})",
            "WiFi is not available. Check that this PC has a WiFi card and that it is switched on. (code {open})"
        ));
    }

    let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    let enum_r = unsafe { WlanEnumInterfaces(client_handle, None, &mut list_ptr) };
    if enum_r == 0 && !list_ptr.is_null() {
        unsafe {
            let list = &*list_ptr;
            let count = list.dwNumberOfItems as usize;
            let interfaces = std::slice::from_raw_parts(list.InterfaceInfo.as_ptr(), count);
            for iface in interfaces {
                f(client_handle, &iface.InterfaceGuid);
            }
            WlanFreeMemory(list_ptr as *mut c_void);
        }
    }

    unsafe {
        let _ = WlanCloseHandle(client_handle, None);
    }
    Ok(())
}

/// Decodeer een `DOT11_SSID` naar een String (max 32 bytes). `None` bij een lege of
/// niet-UTF-8 SSID.
fn ssid_to_string(dot11: &DOT11_SSID) -> Option<String> {
    let len = (dot11.uSSIDLength as usize).min(32);
    if len == 0 {
        return None;
    }
    std::str::from_utf8(&dot11.ucSSID[..len])
        .ok()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// De netwerknaam waarmee elke WiFi-kaart nu verbonden is (meestal nul of een). Leeg: geen
/// WiFi-verbinding.
pub fn current_ssids() -> Result<Vec<String>, String> {
    let mut ssids = Vec::new();
    for_each_interface(|handle, guid| {
        if let Some(ssid) = query_ssid(handle, guid) {
            ssids.push(ssid);
        }
    })?;
    Ok(ssids)
}

/// Vraag Windows iets over een kaart. `read` krijgt het antwoord in de vorm die bij `opcode` hoort;
/// daarna geven we het terug aan Windows. `None` als Windows niets zegt.
fn query<T>(handle: HANDLE, guid: &GUID, opcode: WLAN_INTF_OPCODE, read: impl FnOnce(*const c_void) -> T) -> Option<T> {
    let mut data_size = 0u32;
    let mut data_ptr: *mut c_void = std::ptr::null_mut();
    // SAFETY: alle plekken zijn geldig; bij code 0 wijst `data_ptr` naar een blok van Windows.
    let r = unsafe {
        WlanQueryInterface(handle, guid as *const GUID, opcode, None, &mut data_size, &mut data_ptr, None)
    };
    if r != 0 || data_ptr.is_null() {
        return None;
    }
    let answer = read(data_ptr.cast_const());
    // SAFETY: het blok komt van WlanQueryInterface en wordt hierna niet meer gelezen.
    unsafe { WlanFreeMemory(data_ptr) };
    Some(answer)
}

fn query_ssid(handle: HANDLE, guid: &GUID) -> Option<String> {
    query(handle, guid, wlan_intf_opcode_current_connection, |data| {
        // SAFETY: bij dit opcode geeft Windows een WLAN_CONNECTION_ATTRIBUTES.
        let conn = unsafe { &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>() };
        if conn.isState == wlan_interface_state_connected {
            ssid_to_string(&conn.wlanAssociationAttributes.dot11Ssid)
        } else {
            None
        }
    })
    .flatten()
}

/// De netwerknamen die nu in de buurt zijn, van alle WiFi-kaarten samen, elk een keer.
pub fn list_available_networks() -> Result<Vec<String>, String> {
    let mut ssids: Vec<String> = Vec::new();
    for_each_interface(|handle, guid| collect_networks(handle, guid, &mut ssids))?;
    ssids.sort();
    ssids.dedup();
    Ok(ssids)
}

fn collect_networks(handle: HANDLE, guid: &GUID, out: &mut Vec<String>) {
    let mut list_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
    let r = unsafe {
        WlanGetAvailableNetworkList(handle, guid as *const GUID, 0, None, &mut list_ptr)
    };
    if r != 0 || list_ptr.is_null() {
        return;
    }
    unsafe {
        let list = &*list_ptr;
        let count = list.dwNumberOfItems as usize;
        let networks = std::slice::from_raw_parts(list.Network.as_ptr(), count);
        for net in networks {
            if let Some(ssid) = ssid_to_string(&net.dot11Ssid) {
                out.push(ssid);
            }
        }
        WlanFreeMemory(list_ptr as *mut c_void);
    }
}

/// GUID's van de WLAN-interfaces waarvan de driver het (afgeschafte) hosted network nog
/// ondersteunt. Aan de driver zelf gevraagd, niet uit de taalafhankelijke `netsh`-tekst.
pub fn hosted_network_capable() -> Vec<GUID> {
    let mut capable = Vec::new();
    let _ = for_each_interface(|handle, guid| {
        if query_hosted_capable(handle, guid) {
            capable.push(*guid);
        }
    });
    capable
}

fn query_hosted_capable(handle: HANDLE, guid: &GUID) -> bool {
    // SAFETY: bij dit opcode geeft Windows een BOOL.
    query(handle, guid, wlan_intf_opcode_hosted_network_capable, |data| unsafe { *data.cast::<BOOL>() }.as_bool())
        .unwrap_or(false)
}
