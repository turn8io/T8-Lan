//! De adressen die de server mag uitdelen.

use crate::network::ip;
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

/// Door de UI meegegeven configuratie (zelfde velden als `settings.dhcp`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DhcpConfig {
    pub server_ip: String,
    pub subnet: String,
    pub pool_start: String,
    pub pool_size: u32,
    pub lease_secs: u32,
}

/// Gevalideerde pool.
#[derive(Debug, Clone, Copy)]
pub struct Pool {
    pub server: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub first: u32,
    pub last: u32,
    pub lease_secs: u32,
    /// DNS-servers voor de clients (de voorkeur uit de DNS-tab); leeg betekent het
    /// server-IP zelf, als er geen bruikbare voorkeur is.
    pub dns: [Option<Ipv4Addr>; 2],
}

fn outside() -> String {
    say!(
        "De adressen om uit te delen passen niet in het subnet van het server-IP. Kies een ander eerste adres of minder adressen.",
        "The addresses to hand out do not fit in the subnet of the server IP. Choose another first address or fewer addresses."
    )
}

impl DhcpConfig {
    /// Het eigen adres en het masker; meer heeft de hotspot zonder DHCP-server niet nodig.
    pub fn address(&self) -> Result<(Ipv4Addr, Ipv4Addr), String> {
        let server = self.server_ip.trim().parse().map_err(|_| {
            let ip = &self.server_ip;
            say!(
                "Het server-IP '{ip}' klopt niet. Vul een adres in zoals 192.168.8.8.",
                "Server IP '{ip}' is not valid. Enter an address such as 192.168.8.8."
            )
        })?;
        let mask = self.subnet.trim().parse().map_err(|_| ip::bad_mask(&self.subnet))?;
        Ok((server, mask))
    }
}

impl Pool {
    pub fn parse(cfg: &DhcpConfig) -> Result<Self, String> {
        let (server, mask) = cfg.address()?;
        let start: Ipv4Addr = cfg
            .pool_start
            .trim()
            .parse()
            .map_err(|_| {
                let ip = &cfg.pool_start;
                say!(
                    "Het eerste adres '{ip}' klopt niet. Vul een adres in zoals 192.168.8.100.",
                    "First address '{ip}' is not valid. Enter an address such as 192.168.8.100."
                )
            })?;
        if !(1..=1000).contains(&cfg.pool_size) {
            return Err(say!(
                "Kies een aantal adressen van 1 tot en met 1000.",
                "Choose a number of addresses from 1 to 1000."
            ));
        }
        if !(60..=7 * 24 * 3600).contains(&cfg.lease_secs) {
            return Err(crate::text::unexpected("lease_secs"));
        }
        let mask_u = u32::from(mask);
        let host_bits = ip::host_bits(mask)
            .filter(|_| mask_u != 0)
            .ok_or_else(|| ip::bad_mask(&cfg.subnet))?;
        let network = u32::from(server) & mask_u;
        let broadcast = network | host_bits;
        let first = u32::from(start);
        let last = first
            .checked_add(cfg.pool_size - 1)
            .ok_or_else(outside)?;
        if first & mask_u != network || last & mask_u != network {
            return Err(outside());
        }
        if first <= network || last >= broadcast {
            return Err(outside());
        }
        let server_u = u32::from(server);
        if (first..=last).contains(&server_u) {
            return Err(say!(
                "Het server-IP zit tussen de adressen om uit te delen. Kies een ander eerste adres.",
                "The server IP is among the addresses to hand out. Choose another first address."
            ));
        }
        if server_u == network || server_u == broadcast {
            return Err(say!(
                "Het eerste en laatste adres van een subnet kunnen niet het server-IP zijn. Kies een ander server-IP.",
                "The first and last address of a subnet cannot be the server IP. Choose another server IP."
            ));
        }
        Ok(Self {
            server,
            mask,
            first,
            last,
            lease_secs: cfg.lease_secs,
            dns: [None, None],
        })
    }

    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        (self.first..=self.last).contains(&u32::from(ip))
    }

    pub fn broadcast(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.server) | !u32::from(self.mask))
    }

    pub fn label(&self) -> String {
        format!("{} - {}", Ipv4Addr::from(self.first), Ipv4Addr::from(self.last))
    }
}

/// De standaardinstellingen, voor de proeven.
#[cfg(test)]
pub fn example() -> DhcpConfig {
    DhcpConfig {
        server_ip: "192.168.8.8".into(),
        subnet: "255.255.255.0".into(),
        pool_start: "192.168.8.100".into(),
        pool_size: 50,
        lease_secs: 3600,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_defaults_validate() {
        let p = Pool::parse(&example()).unwrap();
        assert_eq!(p.label(), "192.168.8.100 - 192.168.8.149");
        assert_eq!(p.broadcast(), Ipv4Addr::new(192, 168, 8, 255));
        assert!(p.contains(Ipv4Addr::new(192, 168, 8, 149)));
        assert!(!p.contains(Ipv4Addr::new(192, 168, 8, 150)));
    }

    #[test]
    fn pool_rejects_bad_configs() {
        let mut c = example();
        c.pool_start = "192.168.9.100".into();
        assert!(Pool::parse(&c).is_err(), "pool buiten subnet");
        let mut c = example();
        c.pool_start = "192.168.8.1".into();
        c.pool_size = 10;
        assert!(Pool::parse(&c).is_err(), "server-IP in pool");
        let mut c = example();
        c.pool_start = "192.168.8.250".into();
        c.pool_size = 10;
        assert!(Pool::parse(&c).is_err(), "pool bevat broadcast");
        let mut c = example();
        c.subnet = "255.0.255.0".into();
        assert!(Pool::parse(&c).is_err(), "niet-aaneengesloten masker");
        let mut c = example();
        c.pool_size = 0;
        assert!(Pool::parse(&c).is_err(), "lege scope");
    }
}
