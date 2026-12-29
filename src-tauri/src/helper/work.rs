//! Wat het hulpdeel doet met een goedgekeurde vraag, in een vaste volgorde: kaart zelf opzoeken,
//! kijken of die mag, de oude stand opschrijven, wijzigen, teruglezen.
//!
//! Windows en de lijst zitten achter [`System`] en [`Journal`], zodat elke fout na te bootsen is.

use super::card::{Card, Config, Fixed, Kind, NotAllowed, Purpose, Way};
use super::request::{Refused, Request, Servers};
use super::who::Stranger;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::Ipv4Addr;

pub trait System {
    fn card(&self, luid: u64) -> Option<Card>;
    /// Alle ethernet- en wifi-kaarten, ook die nu uit staan.
    fn cards(&self) -> Vec<Card>;
    /// Hoe de kaart is ingesteld, ook als er geen kabel in zit.
    fn config(&self, card: &Card) -> Option<Config>;
    /// Heet een andere kaart precies zoals het nummer van deze? Dan is niet zeker welke van de
    /// twee netsh pakt.
    fn name_clash(&self, card: &Card) -> bool;
    /// `false` als Windows weigert of te lang niets zegt.
    fn apply(&self, card: &Card, config: &Config) -> bool;
    fn renew(&self, card: &Card) -> bool;
    /// Heeft de beheerder van de pc een hotspot en internet delen verboden? Het hulpdeel draait
    /// als systeem en zou daar anders zomaar langs gaan.
    fn sharing_forbidden(&self) -> bool;
    fn hotspot_on(&self, ssid: &str, passphrase: &str) -> Result<(), Failed>;
    /// `true` als Windows daarna zelf zegt dat hij uit is.
    fn hotspot_off(&self) -> bool;
    fn share_on(&self, server: Ipv4Addr, mask: Ipv4Addr) -> bool;
    /// `true` als de regel daarna echt weg is.
    fn share_off(&self) -> bool;
}

/// Openstaande wijzigingen en de lijst van alles wat er gebeurde. Beide op schijf.
pub trait Journal {
    fn open(&self) -> Vec<Open>;
    /// Schrijf een open wijziging op, in plaats van een eerdere van dezelfde kaart. `false` als
    /// dat niet lukte.
    fn remember(&mut self, open: Open) -> bool;
    fn forget(&mut self, luid: u64);
    /// Staat internet delen aan, of was dat zo toen het hulpdeel wegviel? Windows bewaart de regel
    /// zelf, ook na een herstart van de pc.
    fn sharing(&self) -> bool;
    /// `false` als opschrijven niet lukte.
    fn note_sharing(&mut self, on: bool) -> bool;
    fn log(&mut self, entry: Entry);
}

/// Een wijziging die nog terug moet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Open {
    pub luid: u64,
    pub id: u128,
    pub was: Config,
    pub now: Config,
    /// `false` zolang het wijzigen bezig is. Blijft dat zo staan, dan ging het halverwege mis en
    /// zegt de stand van de kaart niets.
    pub complete: bool,
}

/// Wie het vroeg; bepaald door het hulpdeel zelf, niet door de vrager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caller {
    pub program: String,
    pub user: String,
}

impl Caller {
    /// Het hulpdeel zelf, bij het opruimen.
    pub fn helper() -> Self {
        Self { program: "T8-Lan-hulp".into(), user: String::new() }
    }
}

/// Een regel in de lijst. Heeft bewust geen plek voor de naam of het wachtwoord van de hotspot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub caller: Caller,
    /// `None` als de vraag zelf niet klopte.
    pub action: Option<Action>,
    pub luid: Option<u64>,
    pub was: Option<Config>,
    pub now: Option<Config>,
    pub result: Result<(), Failed>,
}

impl Entry {
    /// Een regel zonder kaart; wie een kaart raakt, vult `luid`, `was` en `now` zelf in.
    fn new(caller: Caller, action: Option<Action>, result: Result<(), Failed>) -> Self {
        Self { caller, action, luid: None, was: None, now: None, result }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    CardDhcp,
    CardStatic,
    CardRestore,
    RenewAddress,
    HotspotOn,
    HotspotOff,
    ShareOn,
    ShareOff,
}

/// Waarom het niet doorging. Alleen een reden: het venster maakt er tekst van.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failed {
    Refused(Refused),
    /// De vrager is niet T8-Lan, of zit niet achter deze pc.
    Stranger(Stranger),
    /// Te veel vragen in een minuut.
    TooMany,
    /// Zoveel weigeringen kwamen niet apart in de lijst.
    NotListed(u32),
    CardGone,
    /// Een andere kaart heet precies zoals het nummer van deze.
    NameClash,
    /// Er staat meer dan een adres of gateway op de kaart; dat kunnen we niet terugzetten.
    MoreAddresses,
    /// De beheerder van de pc heeft een hotspot of internet delen verboden.
    Forbidden,
    Card(NotAllowed),
    /// De DHCP-server of hotspot gebruikt deze kaart.
    InUse,
    /// Een andere kaart heeft dit adres al.
    AddressTaken,
    /// De kaart heeft een vast adres; dan valt er niets aan te vragen.
    HasFixedAddress,
    /// De oude stand is niet te lezen of niet op te schrijven. Er is niets gewijzigd.
    NotRemembered,
    /// Er staat niets open om terug te zetten of te delen.
    NothingOpen,
    /// Windows deed niet wat er gevraagd is. De oude stand is terug, of komt dat bij de volgende start.
    Windows,
}

pub struct Helper<S, J> {
    pub system: S,
    pub journal: J,
    /// Kaarten die de DHCP-server of hotspot van dit gesprek gebruikt. Alleen in het geheugen: wat
    /// wel in de lijst staat maar niet hier, is een overblijfsel dat niemand meer gebruikt.
    in_use: HashSet<u64>,
    hotspot: bool,
}

impl<S: System, J: Journal> Helper<S, J> {
    pub fn new(system: S, journal: J) -> Self {
        Self { system, journal, in_use: HashSet::new(), hotspot: false }
    }

    /// Moet er iets terug zodra het venster weg is?
    pub fn needs_window(&self) -> bool {
        self.hotspot || !self.in_use.is_empty() || self.journal.sharing()
    }

    /// Zet alles terug wat tijdelijk was: als het venster weg is, en bij de start als het hulpdeel
    /// de vorige keer zelf wegviel. Wat nu niet lukt blijft in de lijst voor de volgende keer.
    pub fn clean_up(&mut self) {
        let caller = Caller::helper();
        if self.journal.sharing() {
            let result = self.stop_sharing();
            self.log(caller.clone(), Action::ShareOff, result);
        }
        for open in self.journal.open() {
            let mut entry = Entry { luid: Some(open.luid), ..Entry::new(caller.clone(), Some(Action::CardRestore), Ok(())) };
            entry.result = self.restore(open.luid, &mut entry);
            // Een kaart die er niet is hoeft niet bij elk gesprek opnieuw in de lijst.
            if entry.result != Err(Failed::CardGone) {
                self.journal.log(entry);
            }
        }
        self.in_use.clear();
        if self.hotspot {
            let result = self.stop_hotspot();
            self.log(caller, Action::HotspotOff, result);
        }
    }

    /// Iemand die niets mag vragen.
    pub fn log_refusal(&mut self, caller: Caller, reason: Failed) {
        self.journal.log(Entry::new(caller, None, Err(reason)));
    }

    fn log(&mut self, caller: Caller, action: Action, result: Result<(), Failed>) {
        self.journal.log(Entry::new(caller, Some(action), result));
    }

    /// De aantekening gaat pas weg als Windows zegt dat delen uit is. Tot die tijd proberen we het
    /// bij elke start en elk gesprek opnieuw.
    fn stop_sharing(&mut self) -> Result<(), Failed> {
        done(self.system.share_off())?;
        // Lukt dit niet, dan zetten we hem de volgende keer nog eens uit. Dat kan geen kwaad.
        let _ = self.journal.note_sharing(false);
        Ok(())
    }

    fn stop_hotspot(&mut self) -> Result<(), Failed> {
        self.hotspot = !self.system.hotspot_off();
        done(!self.hotspot)
    }

    /// Behandel een vraag. Alles komt in de lijst, ook een weigering.
    pub fn handle(&mut self, raw: &[u8], caller: Caller, way: Way) -> Result<(), Failed> {
        let mut entry = Entry::new(caller, None, Ok(()));
        entry.result = match Request::decode(raw) {
            Ok(request) => self.perform(&request, way, &mut entry),
            Err(reason) => Err(Failed::Refused(reason)),
        };
        let result = entry.result;
        self.journal.log(entry);
        result
    }

    fn perform(&mut self, request: &Request, way: Way, entry: &mut Entry) -> Result<(), Failed> {
        let (action, luid) = request.action();
        (entry.action, entry.luid) = (Some(action), luid);
        match request {
            Request::CardDhcp { luid, dns } => {
                let card = self.allowed(*luid, Purpose::Lasting, way)?;
                self.change(&card, Purpose::Lasting, way, |now| Config { fixed: None, dns: wanted(*dns, now) }, entry)
            }
            Request::CardStatic(c) => {
                let purpose = if c.until_window_closes { Purpose::Temporary } else { Purpose::Lasting };
                let card = self.allowed(c.luid, purpose, way)?;
                self.make_free(c.ip, &card, &entry.caller)?;
                let fixed = Some(Fixed { ip: c.ip, mask: c.mask, gateway: c.gateway, more: false });
                self.change(&card, purpose, way, |now| Config { fixed, dns: wanted(c.dns, now) }, entry)
            }
            Request::CardRestore { luid } => self.restore(*luid, entry),
            Request::RenewAddress { luid } => {
                let card = self.allowed(*luid, Purpose::Lasting, way)?;
                match self.system.config(&card) {
                    Some(Config { fixed: None, .. }) => done(self.system.renew(&card)),
                    Some(_) => Err(Failed::HasFixedAddress),
                    None => Err(Failed::CardGone),
                }
            }
            Request::HotspotOn { ssid, passphrase } => {
                self.sharing_allowed()?;
                // Vooraf, want ook een half gelukte start moet straks uit.
                self.hotspot = true;
                self.system.hotspot_on(ssid, passphrase)
            }
            Request::HotspotOff => self.stop_hotspot(),
            Request::ShareOn { server, mask } => {
                self.sharing_allowed()?;
                // Alleen voor een netwerk dat het hulpdeel zelf net heeft gemaakt.
                let ours = |o: &Open| o.complete && o.now.fixed.is_some_and(|f| (f.ip, f.mask) == (*server, *mask));
                if !self.journal.open().iter().any(ours) {
                    return Err(Failed::NothingOpen);
                }
                // Vooraf opschrijven, net als bij een kaart: zonder dat blijft de regel in Windows staan
                // als het hulpdeel wegvalt.
                if !self.journal.note_sharing(true) {
                    return Err(Failed::NotRemembered);
                }
                let on = self.system.share_on(*server, *mask);
                if !on {
                    let _ = self.stop_sharing();
                }
                done(on)
            }
            Request::ShareOff => self.stop_sharing(),
        }
    }

    fn allowed(&self, luid: u64, purpose: Purpose, way: Way) -> Result<Card, Failed> {
        let card = self.find(luid)?;
        card.check(purpose, way).map_err(Failed::Card)?;
        Ok(card)
    }

    fn find(&self, luid: u64) -> Result<Card, Failed> {
        let card = self.system.card(luid).ok_or(Failed::CardGone)?;
        if self.system.name_clash(&card) {
            return Err(Failed::NameClash);
        }
        Ok(card)
    }

    fn sharing_allowed(&self) -> Result<(), Failed> {
        if self.system.sharing_forbidden() { Err(Failed::Forbidden) } else { Ok(()) }
    }

    fn open_on(&self, card: &Card) -> Option<Open> {
        self.journal.open().into_iter().find(|o| (o.luid, o.id) == (card.luid, card.id))
    }

    fn change(
        &mut self,
        card: &Card,
        purpose: Purpose,
        way: Way,
        target: impl FnOnce(&Config) -> Config,
        entry: &mut Entry,
    ) -> Result<(), Failed> {
        let before = self.open_on(card);
        // Na de beheerdersvraag draaien we los van de dienst en weten we niet wat die gebruikt.
        let used = way == Way::Asked || self.in_use.contains(&card.luid);
        if purpose == Purpose::Lasting && before.is_some() && used {
            return Err(Failed::InUse);
        }
        let found = self.system.config(card).ok_or(Failed::NotRemembered)?;
        if found.fixed.is_some_and(|f| f.more) {
            return Err(Failed::MoreAddresses);
        }
        let target = target(&found);
        (entry.was, entry.now) = (Some(found.clone()), Some(target.clone()));
        // Een tweede tijdelijk adres op dezelfde kaart gaat straks terug naar de stand van voor
        // het eerste.
        let was = before.as_ref().map_or_else(|| found.clone(), |o| o.was.clone());
        let mut open = Open { luid: card.luid, id: card.id, was, now: target.clone(), complete: false };
        if !self.journal.remember(open.clone()) {
            return Err(Failed::NotRemembered);
        }
        if !self.set(card, &target) {
            if self.set(card, &found) {
                match before {
                    Some(earlier) => _ = self.journal.remember(earlier),
                    None => self.journal.forget(card.luid),
                }
            }
            return Err(Failed::Windows);
        }
        if purpose == Purpose::Lasting {
            self.journal.forget(card.luid);
        } else {
            self.in_use.insert(card.luid);
            open.complete = true;
            // Lukt dit niet, dan gaat de kaart later hoe dan ook terug. Dat is de veilige kant.
            let _ = self.journal.remember(open);
        }
        Ok(())
    }

    /// Instellen en teruglezen: Windows meldt ook "gelukt" als er iets anders staat.
    fn set(&self, card: &Card, config: &Config) -> bool {
        self.system.apply(card, config) && self.system.config(card).as_ref() == Some(config)
    }

    /// Zet een kaart terug zoals hij was voor de tijdelijke wijziging. Heeft de gebruiker hem
    /// intussen zelf anders ingesteld, dan blijven we eraf.
    pub fn restore(&mut self, luid: u64, entry: &mut Entry) -> Result<(), Failed> {
        let open = self.journal.open().into_iter().find(|o| o.luid == luid).ok_or(Failed::NothingOpen)?;
        // Wie hierom vraagt is klaar met de kaart, ook als terugzetten nu niet lukt.
        self.in_use.remove(&luid);
        // Kaart eruit: laten staan, want hij kan terugkomen.
        let card = self.find(luid)?;
        if card.id != open.id {
            // Een andere kaart met hetzelfde nummer; die hebben we nooit aangeraakt.
            self.journal.forget(luid);
            return Err(Failed::NothingOpen);
        }
        let found = self.system.config(&card);
        entry.was = found.clone();
        let changed_by_user = open.complete && found.is_some_and(|f| f != open.now);
        if !changed_by_user {
            entry.now = Some(open.was.clone());
            if !self.set(&card, &open.was) {
                return Err(Failed::Windows);
            }
        }
        self.journal.forget(luid);
        Ok(())
    }

    /// Windows weigert een adres dat nog op een andere kaart staat, ook als die uit is. Dat
    /// gebeurt na een harde stop met de hotspotkaart; alleen die maken we vrij. Staat er voor die
    /// kaart nog een wijziging open, dan gaat hij terug naar hoe hij was.
    fn make_free(&mut self, ip: Ipv4Addr, wanted_by: &Card, caller: &Caller) -> Result<(), Failed> {
        for other in self.system.cards().into_iter().filter(|c| c.luid != wanted_by.luid) {
            let Some(config) = self.system.config(&other).filter(|c| c.fixed.is_some_and(|f| f.ip == ip)) else {
                continue;
            };
            let (action, free) = match self.open_on(&other) {
                Some(open) => (Action::CardRestore, open.was),
                None => (Action::CardDhcp, Config { fixed: None, ..config.clone() }),
            };
            // Zonder open wijziging weten we niet wat er stond; meer adressen zijn dan niet van ons.
            let ours = other.kind == Kind::Hotspot && !config.fixed.is_some_and(|f| f.more);
            let helps = !free.fixed.is_some_and(|f| f.ip == ip);
            if other.is_up || !ours || !helps || self.system.name_clash(&other) || !self.set(&other, &free) {
                return Err(Failed::AddressTaken);
            }
            self.journal.forget(other.luid);
            let entry = Entry::new(caller.clone(), Some(action), Ok(()));
            self.journal.log(Entry { luid: Some(other.luid), was: Some(config), now: Some(free), ..entry });
        }
        Ok(())
    }
}

/// Staan er geen DNS-servers in de vraag, dan blijven ze zoals ze zijn.
fn wanted(dns: Option<Servers>, now: &Config) -> Vec<Ipv4Addr> {
    dns.map_or_else(|| now.dns.clone(), |servers| servers.into_iter().flatten().collect())
}

fn done(ok: bool) -> Result<(), Failed> {
    if ok { Ok(()) } else { Err(Failed::Windows) }
}

#[cfg(test)]
#[path = "work_tests.rs"]
pub mod tests;
