//! De bekabelde en WiFi-kaarten van deze pc met hun huidige IPv4-stand, uit `GetAdaptersAddresses`.

use super::{ip, AdapterInfo, AdapterKind};
use crate::util::mac_text;
use std::net::Ipv4Addr;

use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX,
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    IP_ADAPTER_DHCP_ENABLED,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_OPER_STATUS_UP: i32 = 1;

pub fn list_adapters() -> Result<Vec<AdapterInfo>, String> {
    let buf = read_table()?;
    let mut adapters = Vec::new();
    let mut current = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !current.is_null() {
        // SAFETY: Windows vulde `buf` met een lijst die op een lege verwijzing eindigt.
        let adapter = unsafe { &*current };
        adapters.extend(describe(adapter));
        current = adapter.Next;
    }

    // Eerst de kaarten die aan staan, dan op naam.
    adapters.sort_by(|a, b| b.is_up.cmp(&a.is_up).then_with(|| a.friendly_name.cmp(&b.friendly_name)));

    Ok(adapters)
}

/// De lijst van Windows, in een buffer die groot genoeg is.
fn read_table() -> Result<Vec<u8>, String> {
    let mut size: u32 = 15_000;
    let mut buf: Vec<u8> = vec![0u8; size as usize];

    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_INCLUDE_PREFIX
        | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;

    loop {
        // SAFETY: Windows schrijft hooguit `size` bytes in `buf`.
        let res = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            )
        };

        if res == ERROR_BUFFER_OVERFLOW.0 {
            buf = vec![0u8; size as usize];
            continue;
        }
        if res != NO_ERROR.0 {
            return Err(say!(
                "De netwerkkaarten van deze pc lezen lukte niet. Start T8-Lan opnieuw. (code {res})",
                "Could not read the network cards of this PC. Restart T8-Lan. (code {res})"
            ));
        }
        return Ok(buf);
    }
}

/// Een bekabelde of WiFi-kaart met zijn huidige stand; `None` voor al het andere.
fn describe(adapter: &IP_ADAPTER_ADDRESSES_LH) -> Option<AdapterInfo> {
    let kind = match adapter.IfType {
        IF_TYPE_ETHERNET_CSMACD => AdapterKind::Ethernet,
        IF_TYPE_IEEE80211 => AdapterKind::WiFi,
        _ => return None,
    };
    // SAFETY: de teksten en de LUID staan in de lijst van Windows, die zo lang leeft als de buffer.
    let friendly_name = unsafe { adapter.FriendlyName.to_string() }.unwrap_or_default();
    if friendly_name.is_empty() {
        return None;
    }
    let mac_len = (adapter.PhysicalAddressLength as usize).min(adapter.PhysicalAddress.len());
    let (current_ip, current_subnet) = read_first_unicast_ipv4(adapter);
    Some(AdapterInfo {
        friendly_name,
        description: unsafe { adapter.Description.to_string() }.unwrap_or_default(),
        luid: unsafe { adapter.Luid.Value },
        mac: mac_text(&adapter.PhysicalAddress[..mac_len]).to_lowercase(),
        kind,
        is_up: adapter.OperStatus.0 == IF_OPER_STATUS_UP,
        // De DHCP-vlag van de adapter, niet `Dhcpv4Server`: dat veld is pas gevuld na een
        // lease. Zonder server (169.254-noodadres) staat DHCP wel aan, maar is het leeg.
        is_dhcp: unsafe { adapter.Anonymous2.Flags } & IP_ADAPTER_DHCP_ENABLED != 0,
        current_ip,
        current_subnet,
        current_gateway: read_first_gateway_ipv4(adapter),
        dns_servers: read_dns_servers_ipv4(adapter),
    })
}

/// De IPv4-adressen in een van de lijsten van een kaart (adressen, gateways, DNS-servers), elk met
/// zijn element. Die lijsten hebben elk een eigen soort, maar allemaal `Address` en `Next`.
macro_rules! ipv4s {
    ($first:expr) => {{
        let mut found = Vec::new();
        let mut node = $first;
        while !node.is_null() {
            // SAFETY: Windows vulde de lijst; die eindigt op een lege verwijzing en leeft zo lang als de buffer.
            let entry = unsafe { &*node };
            if let Some(ipv4) = sockaddr_to_ipv4(entry.Address.lpSockaddr) {
                found.push((ipv4, entry));
            }
            node = entry.Next;
        }
        found
    }};
}

fn read_first_unicast_ipv4(adapter: &IP_ADAPTER_ADDRESSES_LH) -> (Option<String>, Option<String>) {
    let first = ipv4s!(adapter.FirstUnicastAddress).into_iter().next();
    first.map(|(ipv4, entry)| (ipv4.to_string(), ip::mask_of(u32::from(entry.OnLinkPrefixLength)).to_string())).unzip()
}

fn read_first_gateway_ipv4(adapter: &IP_ADAPTER_ADDRESSES_LH) -> Option<String> {
    ipv4s!(adapter.FirstGatewayAddress).first().map(|(ipv4, _)| ipv4.to_string())
}

fn read_dns_servers_ipv4(adapter: &IP_ADAPTER_ADDRESSES_LH) -> Vec<String> {
    ipv4s!(adapter.FirstDnsServerAddress).iter().map(|(ipv4, _)| ipv4.to_string()).collect()
}

fn sockaddr_to_ipv4(
    raw: *const windows::Win32::Networking::WinSock::SOCKADDR,
) -> Option<Ipv4Addr> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: niet leeg, en Windows zet er een adres neer; bij AF_INET is dat een SOCKADDR_IN.
    let sa = unsafe { &*raw };
    if sa.sa_family != AF_INET {
        return None;
    }
    let sin: &SOCKADDR_IN = unsafe { &*(raw as *const SOCKADDR_IN) };
    let bytes: [u8; 4] = unsafe {
        std::ptr::read_unaligned(&sin.sin_addr as *const _ as *const [u8; 4])
    };
    Some(Ipv4Addr::from(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vergelijk met `Get-NetIPInterface -AddressFamily IPv4 | ft InterfaceAlias,Dhcp`.
    #[test]
    #[ignore]
    fn adapters_live() {
        for a in list_adapters().unwrap() {
            println!(
                "{:<40} dhcp={:<5} up={:<5} ip={}",
                a.friendly_name,
                a.is_dhcp,
                a.is_up,
                a.current_ip.as_deref().unwrap_or("-")
            );
        }
    }
}
