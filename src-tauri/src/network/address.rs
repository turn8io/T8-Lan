//! Rekenen met IPv4-adressen en maskers, en de regels voor een vast adres. Zonder Windows en
//! zonder teksten, zodat het venster en het hulpdeel dezelfde regels gebruiken.

use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

/// Wat er mis is met een vast adres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fault {
    /// Geen adres voor een apparaat, zoals 0.0.0.0, 127.0.0.1 of 239.1.1.1.
    Address,
    /// Geen masker, of een met plek voor minder dan twee apparaten of voor het hele internet.
    Mask,
    /// Het eerste of laatste adres van het subnet.
    Edge,
}

/// Het masker bij een prefix: 24 wordt 255.255.255.0.
pub fn mask_of(prefix: u32) -> Ipv4Addr {
    let bits = 32u32.checked_sub(prefix).and_then(|hosts| u32::MAX.checked_shl(hosts));
    Ipv4Addr::from(bits.unwrap_or(0))
}

/// Het deel van een adres dat binnen het netwerk vrij is, als getal (255.255.255.0 wordt 255).
/// `None` als het masker geen rij enen en dan nullen is.
pub fn host_bits(mask: Ipv4Addr) -> Option<u32> {
    let bits = !u32::from(mask);
    (bits & bits.wrapping_add(1) == 0).then_some(bits)
}

/// Een adres dat bij een apparaat kan horen; dus geen loopback, multicast of rondroep.
pub fn is_device(addr: Ipv4Addr) -> bool {
    !matches!(addr.octets()[0], 0 | 127 | 224..)
}

/// Controleer een vast adres voordat het de kaart op gaat. Windows neemt ook onzin aan, en
/// dan is de kaart onbereikbaar tot iemand hem met de hand herstelt.
pub fn check_static(addr: Ipv4Addr, mask: Ipv4Addr) -> Result<(), Fault> {
    let host_bits = host_bits(mask).filter(|bits| (3..u32::MAX).contains(bits)).ok_or(Fault::Mask)?;
    if !is_device(addr) {
        return Err(Fault::Address);
    }
    let host = u32::from(addr) & host_bits;
    if host == 0 || host == host_bits {
        return Err(Fault::Edge);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks() {
        assert_eq!(mask_of(24), Ipv4Addr::new(255, 255, 255, 0));
        assert_eq!((mask_of(0), mask_of(32)), (Ipv4Addr::UNSPECIFIED, Ipv4Addr::BROADCAST));
        assert_eq!(host_bits(mask_of(24)), Some(255));
        assert_eq!((host_bits(mask_of(0)), host_bits(mask_of(32))), (Some(u32::MAX), Some(0)));
        assert_eq!(host_bits(Ipv4Addr::new(255, 0, 255, 0)), None);
    }

    #[test]
    fn each_fault_has_its_own_name() {
        let check = |ip: [u8; 4], mask| check_static(ip.into(), mask);
        assert_eq!(check([192, 168, 1, 10], mask_of(24)), Ok(()));
        assert_eq!(check([192, 168, 1, 10], mask_of(31)), Err(Fault::Mask));
        assert_eq!(check([239, 1, 1, 1], mask_of(24)), Err(Fault::Address));
        assert_eq!(check([192, 168, 1, 255], mask_of(24)), Err(Fault::Edge));
    }
}
