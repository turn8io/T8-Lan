//! De opdrachten voor netsh. Alles is een vast woord of een getal; er kan geen tekst in van wie
//! de vraag stelde. Ook de kaart is een nummer: netsh neemt dat aan op de plek van de naam.

use super::card::Config;
use std::net::Ipv4Addr;

/// De opdrachten die een kaart helemaal instellen, in volgorde. DNS gaat altijd mee, zodat ook
/// na een halve wijziging de hele stand terugkomt. `register`: of de pc zijn naam bij de DNS-server
/// aanmeldt; netsh wijzigt dat mee, dus geven we door wat er nu staat.
pub fn for_card(index: u32, config: &Config, register: &str) -> Vec<Vec<String>> {
    let name = format!("name={index}");
    let register = format!("register={register}");
    let line = |verb: &str, what: &str, rest: &[String]| -> Vec<String> {
        let fixed = ["interface", "ipv4", verb, what, name.as_str()].map(str::to_string);
        fixed.into_iter().chain(rest.iter().cloned()).collect()
    };
    let address = match &config.fixed {
        None => vec!["source=dhcp".to_string()],
        Some(f) => vec![
            "source=static".to_string(),
            format!("addr={}", f.ip),
            format!("mask={}", f.mask),
            format!("gateway={}", or_none(f.gateway)),
        ],
    };
    let first_dns = match (config.dns.first(), &config.fixed) {
        (None, None) => vec!["source=dhcp".to_string(), register],
        (server, _) => vec![
            "source=static".to_string(),
            format!("address={}", or_none(server.copied())),
            register,
            "validate=no".to_string(),
        ],
    };
    let mut lines = vec![line("set", "address", &address), line("set", "dnsservers", &first_dns)];
    for (at, server) in config.dns.iter().enumerate().skip(1) {
        let more = [format!("address={server}"), format!("index={}", at + 1), "validate=no".to_string()];
        lines.push(line("add", "dnsservers", &more));
    }
    lines
}

fn or_none(addr: Option<Ipv4Addr>) -> String {
    addr.map_or_else(|| "none".to_string(), |a| a.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::card::Fixed;
    use super::*;

    fn lines(config: &Config) -> Vec<String> {
        for_card(12, config, "none").iter().map(|words| words.join(" ")).collect()
    }

    #[test]
    fn exactly_these_words_and_nothing_else() {
        let fixed = Fixed { ip: [192, 168, 1, 10].into(), mask: [255, 255, 255, 0].into(), gateway: None, more: false };
        let gateway = Some([192, 168, 1, 1].into());
        assert_eq!(lines(&Config { fixed: None, dns: vec![] }), [
            "interface ipv4 set address name=12 source=dhcp",
            "interface ipv4 set dnsservers name=12 source=dhcp register=none",
        ]);
        assert_eq!(lines(&Config { fixed: Some(fixed), dns: vec![] }), [
            "interface ipv4 set address name=12 source=static addr=192.168.1.10 mask=255.255.255.0 gateway=none",
            "interface ipv4 set dnsservers name=12 source=static address=none register=none validate=no",
        ]);
        let dns: Vec<Ipv4Addr> = vec![[9, 9, 9, 9].into(), [1, 1, 1, 1].into()];
        assert_eq!(lines(&Config { fixed: Some(Fixed { gateway, ..fixed }), dns: dns.clone() }), [
            "interface ipv4 set address name=12 source=static addr=192.168.1.10 mask=255.255.255.0 gateway=192.168.1.1",
            "interface ipv4 set dnsservers name=12 source=static address=9.9.9.9 register=none validate=no",
            "interface ipv4 add dnsservers name=12 address=1.1.1.1 index=2 validate=no",
        ]);
        // Automatisch adres met eigen DNS-servers: dat bestaat, en moet zo terug kunnen komen.
        assert_eq!(lines(&Config { fixed: None, dns })[..2], [
            "interface ipv4 set address name=12 source=dhcp",
            "interface ipv4 set dnsservers name=12 source=static address=9.9.9.9 register=none validate=no",
        ]);
    }
}
