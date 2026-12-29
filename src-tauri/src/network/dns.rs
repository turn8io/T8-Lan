//! De DNS-servers van een netwerkkaart: welke er met de hand zijn ingesteld, en andere instellen.

use super::{adapter::list_adapters, netsh, registry};
use std::net::Ipv4Addr;
use windows::core::GUID;
use windows::Win32::Foundation::NO_ERROR;
use windows::Win32::NetworkManagement::IpHelper::ConvertInterfaceLuidToGuid;
use windows::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows::Win32::System::Registry::RRF_RT_REG_SZ;

/// De DNS-servers die met de hand op deze kaart staan; leeg als ze van de DHCP-server komen.
/// `None` als het niet te lezen is. De kaartenlijst van Windows zegt dit niet: die noemt alleen de
/// servers die nu gelden, waar ze ook vandaan komen.
pub fn own(luid: u64) -> Option<Vec<Ipv4Addr>> {
    own_in(&key(luid)?)
}

fn own_in(key: &str) -> Option<Vec<Ipv4Addr>> {
    // Staat deze waarde er niet, dan is de sleutel weg of niet te lezen. Dat is niet hetzelfde als "geen eigen servers".
    registry::number(key, "EnableDHCP")?;
    registry::texts(key, "NameServer", RRF_RT_REG_SZ).map(|t| registry::addresses(&t))
}

/// Waar de instellingen van deze kaart staan.
fn key(luid: u64) -> Option<String> {
    let mut id = GUID::zeroed();
    // SAFETY: beide verwijzingen blijven geldig tijdens de aanroep.
    let code = unsafe { ConvertInterfaceLuidToGuid(&NET_LUID_LH { Value: luid }, &mut id) };
    (code == NO_ERROR).then(|| registry::card_key(id.to_u128()))
}

/// Of de pc zijn naam aanmeldt bij de DNS-server. netsh wijzigt dat mee met de servers, dus geven
/// we door wat er nu staat.
pub fn registration(luid: u64) -> &'static str {
    let Some(key) = key(luid) else { return registration_word(None, None) };
    let number = |name| registry::number(&key, name);
    registration_word(number("RegistrationEnabled"), number("RegisterAdapterName"))
}

/// Staat er niets, dan meldt Windows de pc aan onder zijn gewone naam.
fn registration_word(enabled: Option<u32>, also_card_name: Option<u32>) -> &'static str {
    match (enabled, also_card_name) {
        (Some(0), _) => "none",
        (_, None | Some(0)) => "primary",
        _ => "both",
    }
}

/// Zet deze DNS-servers op de kaart, in deze volgorde. Zonder servers komen ze weer van de
/// DHCP-server.
pub fn set(adapter: &str, servers: &[Ipv4Addr]) -> Result<(), String> {
    let card = list_adapters().ok().and_then(|all| all.into_iter().find(|a| a.friendly_name == adapter));
    let register = card.map_or(registration_word(None, None), |a| registration(a.luid));
    for words in commands(adapter, servers, register) {
        netsh::run(&words.iter().map(String::as_str).collect::<Vec<_>>())?;
    }
    Ok(())
}

/// De opdrachten voor netsh. De eerste server vervangt alles wat er stond, de rest komt erachter.
fn commands(adapter: &str, servers: &[Ipv4Addr], register: &str) -> Vec<Vec<String>> {
    let register = format!("register={register}");
    let command = |verb: &str, rest: &[String]| {
        let start = ["interface", "ipv4", verb, "dnsservers"].map(str::to_string);
        [&start[..], &[format!("name={adapter}")][..], rest].concat()
    };
    let Some((first, others)) = servers.split_first() else {
        return vec![command("set", &["source=dhcp".into(), register])];
    };
    let first: [String; 4] = [
        "source=static".into(),
        format!("address={first}"),
        register,
        "validate=no".into(),
    ];
    let mut all = vec![command("set", &first)];
    for (i, server) in others.iter().enumerate() {
        let rest = [format!("address={server}"), format!("index={}", i + 2), "validate=no".into()];
        all.push(command("add", &rest));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Ipv4Addr = Ipv4Addr::new(9, 9, 9, 9);
    const B: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
    const C: Ipv4Addr = Ipv4Addr::new(8, 8, 8, 8);

    #[test]
    fn every_server_keeps_its_place() {
        let lines = |servers: &[Ipv4Addr]| -> Vec<String> {
            commands("Mijn kaart", servers, "none").iter().map(|words| words.join(" ")).collect()
        };
        let set = "interface ipv4 set dnsservers name=Mijn kaart";
        let add = "interface ipv4 add dnsservers name=Mijn kaart";
        assert_eq!(lines(&[]), [format!("{set} source=dhcp register=none")]);
        assert_eq!(
            lines(&[A, B, C]),
            [
                format!("{set} source=static address=9.9.9.9 register=none validate=no"),
                format!("{add} address=1.1.1.1 index=2 validate=no"),
                format!("{add} address=8.8.8.8 index=3 validate=no"),
            ]
        );
    }

    #[test]
    fn a_missing_key_is_not_a_card_without_servers() {
        assert_eq!(own_in(&registry::card_key(0)), None);
    }

    #[test]
    fn the_registration_stays_as_it_was() {
        assert_eq!(registration_word(None, None), "primary");
        assert_eq!(registration_word(Some(1), Some(0)), "primary");
        assert_eq!(registration_word(Some(1), Some(1)), "both");
        assert_eq!(registration_word(Some(0), Some(1)), "none");
    }

    /// Leest alleen. Zou de plek in het register niet kloppen, dan ging eigen DNS stil verloren.
    #[test]
    fn the_dns_of_this_pc_is_readable() {
        for a in super::super::adapter::list_adapters().unwrap().iter().filter(|a| a.is_up) {
            assert!(own(a.luid).is_some(), "{}", a.description);
        }
        assert_eq!(own(0), None);
    }
}
