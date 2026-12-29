//! Het venster laat een wijziging door het hulpdeel doen, en onthoudt wat er straks terug moet.
//!
//! Per wijziging bellen we opnieuw. Alleen zolang de DHCP-server of hotspot een kaart gebruikt,
//! blijft de lijn open: valt die weg, dan zet het hulpdeel alles terug, ook als het venster crasht.

use super::card::NotAllowed;
use super::line::{Line, NoLine, Trouble};
use super::request::{CardStatic, Refused, Request, Servers};
use super::work::Failed;
use super::{scm, SERVICE};
use crate::network::{adapter, address, nat};
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::{Mutex, MutexGuard, TryLockError};

/// Staat de dienst klaar voor dit T8-Lan? Een beheerder kan hem uitzetten; dan werkt T8-Lan zoals
/// voorheen, zelf als beheerder. Een T8-Lan uit een andere map telt niet: die weigert de dienst.
pub fn available() -> bool {
    std::env::current_exe().is_ok_and(|own| scm::usable(SERVICE, &own.with_file_name("T8-Lan-hulp.exe")))
}

/// De lijn, of in een proef iets wat zich zo gedraagt.
pub trait Talk {
    fn ask(&mut self, request: &Request) -> Result<(), Trouble>;
    fn alive(&self) -> bool;
}

impl Talk for Line {
    fn ask(&mut self, request: &Request) -> Result<(), Trouble> {
        Line::ask(self, request)
    }
    fn alive(&self) -> bool {
        Line::alive(self)
    }
}

type Dial<L> = Box<dyn Fn() -> Result<L, NoLine> + Send + Sync>;

pub struct Client<L = Line> {
    dial: Dial<L>,
    state: Mutex<State<L>>,
}

struct State<L> {
    /// Alleen open zolang er iets in `held` staat.
    line: Option<L>,
    held: HashSet<Held>,
    /// De lijn viel weg terwijl er iets openstond.
    broken: bool,
    /// De hotspot stond aan toen het hulpdeel wegviel. Dat staat niet in zijn lijst, dus na een
    /// nieuwe start moeten wij het nog zeggen.
    hotspot_adrift: bool,
    /// Het nummer bij de naam van een geleende kaart: is de kaart even weg, dan is dat nergens
    /// meer op te zoeken.
    borrowed: HashMap<String, u64>,
}

/// Wat het hulpdeel terugzet zodra de lijn weg is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    Card(u64),
    Hotspot,
    Sharing,
}

impl Held {
    fn taken_by(request: &Request) -> Option<Self> {
        match request {
            Request::CardStatic(c) if c.until_window_closes => Some(Self::Card(c.luid)),
            Request::HotspotOn { .. } => Some(Self::Hotspot),
            Request::ShareOn { .. } => Some(Self::Sharing),
            _ => None,
        }
    }

    fn released_by(request: &Request) -> Option<Self> {
        match request {
            Request::CardRestore { luid } => Some(Self::Card(*luid)),
            Request::HotspotOff => Some(Self::Hotspot),
            Request::ShareOff => Some(Self::Sharing),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Problem {
    NoLine(NoLine),
    Trouble(Trouble),
}

impl Client {
    pub fn of_service() -> Self {
        Self::new(Box::new(Line::to_service))
    }
}

impl<L: Talk> Client<L> {
    fn new(dial: Dial<L>) -> Self {
        let state = State { line: None, held: HashSet::new(), broken: false, hotspot_adrift: false, borrowed: HashMap::new() };
        Self { dial, state: Mutex::new(state) }
    }

    fn state(&self) -> MutexGuard<'_, State<L>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, request: &Request) -> Result<(), Problem> {
        let mut state = self.state();
        // Vooraf en hoe het ook afloopt: wie loslaat is klaar, en wat nu niet lukt doet het
        // hulpdeel zelf zodra de lijn weg is.
        if let Some(held) = Held::released_by(request) {
            state.held.remove(&held);
        }
        let mut line = match state.line.take() {
            Some(line) => line,
            None => {
                // Er had een lijn moeten zijn: die viel weg tijdens een eerdere vraag.
                state.broken |= !state.held.is_empty();
                (self.dial)().map_err(Problem::NoLine)?
            }
        };
        let answer = line.ask(request);
        if let (Ok(()), Some(held)) = (&answer, Held::taken_by(request)) {
            state.held.insert(held);
        }
        if answer != Err(Trouble::Lost) && !state.held.is_empty() {
            state.line = Some(line);
        }
        answer.map_err(Problem::Trouble)
    }

    fn ask(&self, request: &Request) -> Result<(), String> {
        self.send(request).map_err(|problem| text(&problem))
    }

    /// Viel de lijn weg terwijl de DHCP-server of hotspot iets gebruikte? Zegt dat een keer.
    pub fn lost(&self) -> bool {
        let mut state = match self.state.try_lock() {
            Ok(state) => state,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            // Er loopt een vraag; die merkt het zelf.
            Err(TryLockError::WouldBlock) => return false,
        };
        let gone = state.broken || !state.line.as_ref().is_some_and(L::alive);
        let lost = gone && !state.held.is_empty();
        state.broken = false;
        if lost {
            state.line = None;
            state.hotspot_adrift = state.held.contains(&Held::Hotspot);
            state.held.clear();
        }
        lost
    }

    /// Laat een weggevallen hulpdeel alsnog opruimen; dat doet het voor het opneemt. `false` als het
    /// niet meer start: dan staat er nog iets open tot de pc opnieuw start.
    pub fn recover(&self) -> bool {
        (self.dial)().is_ok()
    }

    /// Adres van het netwerk. `dns`: `None` laat de servers zoals ze zijn, leeg is die van het netwerk.
    pub fn to_dhcp(&self, card: &str, dns: Option<&[Ipv4Addr]>) -> Result<(), String> {
        self.ask(&Request::CardDhcp { luid: number(card)?, dns: servers(dns) })
    }

    pub fn to_static(
        &self,
        card: &str,
        ip: Ipv4Addr,
        mask: Ipv4Addr,
        gateway: Option<Ipv4Addr>,
        dns: Option<&[Ipv4Addr]>,
    ) -> Result<(), String> {
        let dns = servers(dns);
        self.ask(&Request::CardStatic(CardStatic { luid: number(card)?, ip, mask, gateway, dns, until_window_closes: false }))
    }

    pub fn renew(&self, card: &str) -> Result<(), String> {
        self.ask(&Request::RenewAddress { luid: number(card)? })
    }

    /// Leen een kaart voor de DHCP-server of hotspot.
    pub fn borrow(&self, card: &str, ip: Ipv4Addr, mask: Ipv4Addr) -> Result<(), String> {
        self.borrow_number(card, number(card)?, ip, mask)
    }

    fn borrow_number(&self, card: &str, luid: u64, ip: Ipv4Addr, mask: Ipv4Addr) -> Result<(), String> {
        let request = CardStatic { luid, ip, mask, gateway: None, dns: None, until_window_closes: true };
        self.ask(&Request::CardStatic(request))?;
        self.state().borrowed.insert(card.to_string(), luid);
        Ok(())
    }

    /// Zet een geleende kaart terug zoals het hulpdeel hem vond.
    pub fn give_back(&self, card: &str) -> Result<(), String> {
        let Some(luid) = self.state().borrowed.remove(card) else { return Ok(()) };
        let request = Request::CardRestore { luid };
        let answer = match self.send(&request) {
            // De lijn was al weg. Opnieuw bellen: het hulpdeel ruimt op voor het opneemt.
            Err(Problem::Trouble(Trouble::Lost)) => self.send(&request),
            answer => answer,
        };
        match answer {
            Err(Problem::Trouble(Trouble::Failed(Failed::NothingOpen))) => Ok(()),
            answer => answer.map_err(|problem| text(&problem)),
        }
    }

    pub fn hotspot_on(&self, ssid: &str, passphrase: &str) -> Result<(), String> {
        self.ask(&Request::HotspotOn { ssid: ssid.into(), passphrase: passphrase.into() })
    }

    pub fn hotspot_off(&self) {
        let adrift = std::mem::take(&mut self.state().hotspot_adrift);
        if adrift {
            let _ = self.send(&Request::HotspotOff);
        } else {
            self.release(Held::Hotspot, &Request::HotspotOff);
        }
    }

    pub fn share(&self, server: Ipv4Addr, mask: Ipv4Addr) -> Result<(), String> {
        self.send(&Request::ShareOn { server, mask }).map_err(|problem| match problem {
            Problem::Trouble(Trouble::Failed(Failed::Windows)) => nat::not_on(),
            other => text(&other),
        })
    }

    pub fn unshare(&self) {
        self.release(Held::Sharing, &Request::ShareOff);
    }

    /// Alleen wat wij aanzetten. Lukt uitzetten niet, dan doet het hulpdeel het na dit gesprek.
    fn release(&self, held: Held, request: &Request) {
        if self.state().held.contains(&held) {
            let _ = self.send(request);
        }
    }
}

fn number(card: &str) -> Result<u64, String> {
    let known = adapter::list_adapters()?.into_iter().find(|a| a.friendly_name == card);
    known.map(|a| a.luid).ok_or_else(|| text(&Problem::Trouble(Trouble::Failed(Failed::CardGone))))
}

/// Wat er in een vraag past: twee gewone adressen. Past het niet, dan blijft de DNS zoals hij
/// staat; de helft instellen zou stil iets weggooien.
fn servers(dns: Option<&[Ipv4Addr]>) -> Option<Servers> {
    dns.filter(|all| all.len() <= 2 && all.iter().all(|a| address::is_device(*a)))
        .map(|all| [all.first().copied(), all.get(1).copied()])
}

/// Wat er mis is en wat de gebruiker kan doen.
fn text(problem: &Problem) -> String {
    let failed = match problem {
        Problem::NoLine(NoLine::Windows(e)) => return no_line(&format!(" ({e})")),
        Problem::NoLine(_) => return no_line(""),
        Problem::Trouble(Trouble::Lost) => return say!(
            "T8-Lan weet niet of het gelukt is. Kijk of de netwerkkaart goed staat en probeer het opnieuw.",
            "T8-Lan does not know whether it worked. Check the network card and try again."
        ),
        Problem::Trouble(Trouble::Failed(failed)) => failed,
    };
    match failed {
        Failed::Refused(Refused::OtherVersion) => say!(
            "Twee delen van T8-Lan horen niet bij dezelfde versie. Installeer T8-Lan opnieuw.",
            "Two parts of T8-Lan are not the same version. Install T8-Lan again."
        ),
        Failed::Refused(Refused::Gateway) => say!(
            "De gateway klopt niet. Vul een adres in zoals 192.168.1.1.",
            "The gateway is not valid. Enter an address such as 192.168.1.1."
        ),
        Failed::Refused(Refused::Dns) => say!(
            "De DNS-server klopt niet. Vul een adres in zoals 1.1.1.1.",
            "The DNS server is not valid. Enter an address such as 1.1.1.1."
        ),
        Failed::Refused(_) => say!(
            "Dit adres of deze naam is niet bruikbaar. Controleer wat je hebt ingevuld.",
            "This address or name cannot be used. Check what you entered."
        ),
        Failed::TooMany => say!(
            "Dat waren veel wijzigingen achter elkaar. Wacht een minuut en probeer het opnieuw.",
            "That was a lot of changes in a row. Wait a minute and try again."
        ),
        Failed::CardGone => say!(
            "De netwerkkaart is er niet meer. Sluit hem weer aan of kies een andere kaart.",
            "The network card is gone. Plug it back in or choose another card."
        ),
        Failed::NameClash => say!(
            "Een andere netwerkkaart heet precies zoals het nummer van deze kaart. Geef die in Windows een andere naam.",
            "Another network card is named exactly like the number of this card. Give it another name in Windows."
        ),
        Failed::MoreAddresses => say!(
            "Op deze kaart staat meer dan een IP-adres of gateway. Haal de extra adressen in Windows weg, of {as_admin}.",
            "This card has more than one IP address or gateway. Remove the extra ones in Windows, or {as_admin}.",
            as_admin = as_admin()
        ),
        Failed::Forbidden => say!(
            "De beheerder van deze pc staat een hotspot of internet delen niet toe.",
            "The administrator of this PC does not allow a hotspot or internet sharing."
        ),
        Failed::Card(NotAllowed::Never | NotAllowed::AskFirst) => say!(
            "Dit is geen gewone netwerkkaart, maar een van Windows of een ander programma. Toch wijzigen: {as_admin}.",
            "This is not an ordinary network card but one made by Windows or another program. To change it anyway: {as_admin}.",
            as_admin = as_admin()
        ),
        Failed::InUse => say!(
            "De DHCP-server of hotspot gebruikt deze kaart. Zet die eerst uit op het tabblad DHCP.",
            "The DHCP server or hotspot is using this card. Switch it off on the DHCP tab first."
        ),
        Failed::AddressTaken => say!(
            "Een andere netwerkkaart heeft dit adres al. Kies een ander adres of zet die kaart uit.",
            "Another network card already has this address. Choose another address or switch that card off."
        ),
        Failed::HasFixedAddress => say!(
            "Deze kaart heeft een vast adres. Kies eerst voor DHCP.",
            "This card has a fixed address. Switch to DHCP first."
        ),
        Failed::NotRemembered => say!(
            "Er is niets gewijzigd, want T8-Lan kon de huidige instelling niet bewaren. Start de pc opnieuw en probeer het nog eens.",
            "Nothing was changed, because T8-Lan could not save the current setting. Restart the PC and try again."
        ),
        Failed::NothingOpen => say!(
            "Er is niets om terug te zetten.",
            "There is nothing to restore."
        ),
        Failed::Windows | Failed::Stranger(_) | Failed::NotListed(_) => say!(
            "Windows nam de wijziging niet aan. Controleer of de netwerkkaart en WiFi aan staan en probeer het opnieuw.",
            "Windows did not accept the change. Check that the network card and WiFi are switched on and try again."
        ),
    }
}

fn no_line(reason: &str) -> String {
    say!(
        "T8-Lan kan zijn hulpdeel niet bereiken, dus er is niets gewijzigd. Start de pc opnieuw. Helpt dat niet: {as_admin}.{reason}",
        "T8-Lan cannot reach its helper, so nothing was changed. Restart the PC. If that does not help: {as_admin}.{reason}",
        as_admin = as_admin()
    )
}

/// Als beheerder doet T8-Lan alles zelf, zonder het hulpdeel.
fn as_admin() -> String {
    say!(
        "sluit T8-Lan af en start het via Start met rechtsklik, Als administrator uitvoeren",
        "exit T8-Lan and start it from Start with right-click, Run as administrator"
    )
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
