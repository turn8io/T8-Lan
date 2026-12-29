//! Internet delen via WinNAT (`New-NetNat`), het NAT dat Hyper-V en WSL ook gebruiken.
//!
//! Waarom niet ICS (Internet Connection Sharing, de techniek achter de Windows "Mobiele
//! hotspot"): die dwingt 192.168.137.x af en neemt DHCP over, en dan verliest de hotspot
//! ons adresplan en onze DHCP-server. WinNAT vertaalt alleen: alles uit het hotspot-subnet
//! gaat via de standaardroute van de pc naar buiten, de hotspot-adapter blijft het
//! gateway-adres en onze DHCP-server blijft uitdelen (met echte DNS-servers, want de pc
//! draait zelf geen DNS). Windows staat één NAT-netwerk per host toe; bestaat er al een,
//! dan geeft `New-NetNat` een duidelijke fout die we doorgeven.
//!
//! De NAT-opdrachten komen pas met Hyper-V in Windows (gemeten 29-12-2026 op een kale Windows 11: Virtual
//! Machine Platform en Containers zijn niet genoeg). Windows Home heeft geen Hyper-V.
//!
//! Er is geen netsh-commando voor WinNAT, alleen PowerShell-cmdlets; vandaar PowerShell
//! zonder profiel en zonder venster.

use crate::network::netsh;
use std::net::Ipv4Addr;

const NAT_NAME: &str = "T8-Lan";

/// Zet NAT aan voor het subnet van `server`/`mask`. Een oude regel met onze naam (na een
/// crash of hard afsluiten) gaat eerst weg, anders weigert `New-NetNat`.
pub fn enable(server: Ipv4Addr, mask: Ipv4Addr) -> Result<(), String> {
    let network = Ipv4Addr::from(u32::from(server) & u32::from(mask));
    let prefix = format!("{network}/{}", u32::from(mask).count_ones());
    disable();
    netsh::powershell(&format!(
        "New-NetNat -Name '{NAT_NAME}' -InternalIPInterfaceAddressPrefix '{prefix}' | Out-Null"
    ))
    .map_err(|e| format!("{} ({e})", not_on()))
}

/// Waarom internet delen niet aan ging. Ook voor het hulpdeel, dat alleen zegt dat Windows weigerde.
pub fn not_on() -> String {
    say!(
        "Internet delen lukte niet. Het werkt alleen als Hyper-V aan staat in Windows; Windows Home heeft dat niet. Staat het aan? Dan gebruikt misschien een ander programma het al, zoals Docker.",
        "Could not share the internet. It only works when Hyper-V is switched on in Windows; Windows Home does not have it. Is it on? Then another program may be using it already, such as Docker."
    )
}

/// Haal de NAT-regel weg; een ontbrekende regel is geen fout.
pub fn disable() {
    let _ = netsh::powershell(&format!(
        "Remove-NetNat -Name '{NAT_NAME}' -Confirm:$false -ErrorAction SilentlyContinue"
    ));
}

/// Voor wie blijft zitten met een regel die T8-Lan zelf niet weg krijgt: welke het is en hoe hij weggaat.
pub fn left_on() -> String {
    say!(
        "Internet delen van een vorige keer ging niet uit. Een beheerder kan het uitzetten in PowerShell met: Remove-NetNat -Name '{NAT_NAME}'",
        "Internet sharing from an earlier run could not be switched off. An administrator can switch it off in PowerShell with: Remove-NetNat -Name '{NAT_NAME}'"
    )
}

/// Leest bij Windows na of de NAT-regel echt weg is.
pub fn is_off() -> bool {
    none_in("Get-NetNat")
}

/// Geeft `list` geen regel met onze naam? Zonder naam vragen: zo is "niets gevonden" geen fout, en een
/// echte fout telt als "nog aan". Kent deze Windows geen NAT (WBEM_E_INVALID_CLASS), dan is er ook geen regel.
/// Dat herkennen we aan het foutnummer en niet aan de tekst, want die hangt af van de taal van Windows.
fn none_in(list: &str) -> bool {
    netsh::powershell(&format!(
        "$ErrorActionPreference = 'Stop'; try {{ if (@({list} | Where-Object Name -eq '{NAT_NAME}').Count) {{ exit 1 }} }} \
         catch {{ if ($_.FullyQualifiedErrorId -notlike 'HRESULT 0x80041010*') {{ exit 1 }} }}; exit 0"
    ))
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_rule_or_a_real_error_counts_as_on() {
        assert!(none_in("@()"));
        assert!(none_in("[pscustomobject]@{ Name = 'Docker' }"), "de regel van een ander");
        assert!(none_in("Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_T8Bestaatniet"), "Windows zonder NAT");
        assert!(!none_in("[pscustomobject]@{ Name = 'T8-Lan' }"));
        assert!(!none_in("(throw 'proef')"));
    }

    #[test]
    fn the_message_gives_the_rule_and_the_command() {
        assert!(left_on().ends_with("Remove-NetNat -Name 'T8-Lan'"));
    }

    /// Live, als administrator op de test-pc: zet internet delen echt aan en uit. Een wifi-kaart is
    /// niet nodig, een ander programma met een NAT-regel (Hyper-V, Docker) zit wel in de weg.
    #[test]
    #[ignore]
    fn sharing_live() {
        disable();
        assert!(is_off(), "bij het begin");
        enable(Ipv4Addr::new(192, 168, 8, 8), Ipv4Addr::new(255, 255, 255, 0)).unwrap();
        let seen_on = !is_off();
        disable();
        assert!(seen_on, "aan, maar het teruglezen zegt uit");
        assert!(is_off(), "na het uitzetten");
    }
}
