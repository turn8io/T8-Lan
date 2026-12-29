//! De volgorde van het hulpdeel, met een nagebootst Windows en een nagebootste lijst.

use super::super::card::tests::card;
use super::super::hosted::tests::STRANGE;
use super::super::request::CardStatic;
use super::*;
use std::cell::{Cell, RefCell};

pub const REAL: u64 = 1;
pub const HOTSPOT: u64 = 2;
const HYPER_V: u64 = 3;
const VPN: u64 = 4;
pub const SERVER: Ipv4Addr = Ipv4Addr::new(192, 168, 8, 8);
pub const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);
const OWN_DNS: Ipv4Addr = Ipv4Addr::new(9, 9, 9, 9);

/// Wat Windows doet met een instelling.
#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    Normal,
    /// Zegt "gelukt", maar laat de kaart half ingesteld achter.
    Lies,
    /// Weigert, of komt niet op tijd terug.
    Refuses,
    /// Laat de kaart half ingesteld achter, en het hulpdeel valt weg.
    Dies,
}

pub struct FakeWindows {
    pub cards: RefCell<Vec<(Card, Config)>>,
    /// Eerst deze, daarna gewoon.
    pub moods: RefCell<Vec<Mood>>,
    calls: RefCell<Vec<String>>,
    pub hotspot: RefCell<Option<(String, String)>>,
    pub sharing: Cell<bool>,
    /// Hotspot en delen gaan niet uit, hoe vaak we het ook vragen.
    pub stays_on: Cell<bool>,
    fails: Cell<bool>,
    /// Zo heet een andere kaart.
    other_name: Cell<Option<u32>>,
    forbidden: Cell<bool>,
}

impl FakeWindows {
    pub fn change(&self, luid: u64, change: impl FnOnce(&mut (Card, Config))) {
        change(self.cards.borrow_mut().iter_mut().find(|(c, _)| c.luid == luid).unwrap());
    }
}

impl System for FakeWindows {
    fn card(&self, luid: u64) -> Option<Card> {
        self.cards().into_iter().find(|c| c.luid == luid)
    }
    fn cards(&self) -> Vec<Card> {
        self.cards.borrow().iter().map(|(c, _)| c.clone()).collect()
    }
    fn config(&self, card: &Card) -> Option<Config> {
        self.cards.borrow().iter().find(|(c, _)| c == card).map(|(_, config)| config.clone())
    }
    fn apply(&self, card: &Card, config: &Config) -> bool {
        self.calls.borrow_mut().push(format!("kaart {}", card.luid));
        let mood = if self.moods.borrow().is_empty() { Mood::Normal } else { self.moods.borrow_mut().remove(0) };
        match mood {
            Mood::Normal => self.change(card.luid, |c| c.1 = config.clone()),
            Mood::Lies => self.change(card.luid, |c| c.1.fixed = None),
            Mood::Refuses => return false,
            Mood::Dies => {
                self.change(card.luid, |c| c.1.fixed = None);
                panic!("nagebootst: het hulpdeel valt weg");
            }
        }
        true
    }
    fn renew(&self, card: &Card) -> bool {
        self.calls.borrow_mut().push(format!("nieuw adres {}", card.luid));
        !self.fails.get()
    }
    fn name_clash(&self, card: &Card) -> bool {
        self.other_name.get() == Some(card.index)
    }
    fn sharing_forbidden(&self) -> bool {
        self.forbidden.get()
    }
    fn hotspot_on(&self, ssid: &str, passphrase: &str) -> Result<(), Failed> {
        *self.hotspot.borrow_mut() = Some((ssid.into(), passphrase.into()));
        done(!self.fails.get())
    }
    fn hotspot_off(&self) -> bool {
        if !self.stays_on.get() {
            *self.hotspot.borrow_mut() = None;
        }
        self.hotspot.borrow().is_none()
    }
    fn share_on(&self, server: Ipv4Addr, _: Ipv4Addr) -> bool {
        self.calls.borrow_mut().push(format!("delen {server}"));
        self.sharing.set(true);
        !self.fails.get()
    }
    fn share_off(&self) -> bool {
        self.calls.borrow_mut().push("delen uit".into());
        self.sharing.set(self.sharing.get() && self.stays_on.get());
        !self.sharing.get()
    }
}

#[derive(Default)]
pub struct FakeJournal {
    pub open: Vec<Open>,
    pub log: Vec<Entry>,
    pub sharing: bool,
    full: bool,
}

impl Journal for FakeJournal {
    fn open(&self) -> Vec<Open> {
        self.open.clone()
    }
    fn remember(&mut self, open: Open) -> bool {
        if !self.full {
            self.forget(open.luid);
            self.open.push(open);
        }
        !self.full
    }
    fn forget(&mut self, luid: u64) {
        self.open.retain(|o| o.luid != luid);
    }
    fn sharing(&self) -> bool {
        self.sharing
    }
    fn note_sharing(&mut self, on: bool) -> bool {
        if !self.full {
            self.sharing = on;
        }
        !self.full
    }
    fn log(&mut self, entry: Entry) {
        self.log.push(entry);
    }
}

pub type Fake = Helper<FakeWindows, FakeJournal>;

pub fn dhcp() -> Config {
    Config { fixed: None, dns: vec![] }
}

pub fn fixed(ip: Ipv4Addr) -> Config {
    Config { fixed: Some(Fixed { ip, mask: MASK, gateway: None, more: false }), dns: vec![] }
}

pub fn helper() -> Fake {
    let cards = [(REAL, Kind::Real), (HOTSPOT, Kind::Hotspot), (HYPER_V, Kind::Virtual), (VPN, Kind::Other)];
    let system = FakeWindows {
        cards: RefCell::new(cards.map(|(luid, kind)| (card(luid, kind), dhcp())).to_vec()),
        moods: RefCell::default(),
        calls: RefCell::default(),
        hotspot: RefCell::default(),
        sharing: Cell::new(false),
        stays_on: Cell::new(false),
        fails: Cell::new(false),
        other_name: Cell::default(),
        forbidden: Cell::new(false),
    };
    Helper::new(system, FakeJournal::default())
}

fn caller() -> Caller {
    Caller { program: r"C:\Program Files\T8-Lan\T8-Lan.exe".into(), user: "gebruiker".into() }
}

/// Adres en DNS-servers van het netwerk.
pub fn to_dhcp(luid: u64) -> Request {
    Request::CardDhcp { luid, dns: Some([None; 2]) }
}

pub fn static_on(luid: u64, ip: Ipv4Addr, until_window_closes: bool) -> Request {
    Request::CardStatic(CardStatic { luid, ip, mask: MASK, gateway: None, dns: None, until_window_closes })
}

impl Fake {
    pub fn ask(&mut self, request: Request) -> Result<(), Failed> {
        self.handle(&request.encode(), caller(), Way::Service)
    }
    pub fn config(&self, luid: u64) -> Config {
        self.system.config(&self.system.card(luid).unwrap()).unwrap()
    }
    pub fn calls(&self) -> usize {
        self.system.calls.borrow().len()
    }
}

pub const PC: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 10);

#[test]
fn a_chosen_address_stays_and_leaves_nothing_open() {
    let mut h = helper();
    assert_eq!(h.ask(static_on(REAL, PC, false)), Ok(()));
    assert_eq!(h.config(REAL), fixed(PC));
    assert!(h.journal.open.is_empty());
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Err(Failed::NothingOpen));
    assert_eq!(h.config(REAL), fixed(PC));
    assert_eq!(h.ask(to_dhcp(REAL)), Ok(()));
    assert_eq!(h.config(REAL), dhcp());
}

/// Ongedaan maken: het venster stuurt de oude DNS-servers mee, of zegt dat ze mogen blijven.
#[test]
fn dns_servers_are_set_cleared_or_left_alone() {
    let (one, two) = (OWN_DNS, Ipv4Addr::new(1, 1, 1, 1));
    let chosen = |dns| Request::CardStatic(CardStatic { luid: REAL, ip: PC, mask: MASK, gateway: None, dns, until_window_closes: false });
    for (dns, after) in [(None, vec![one]), (Some([None; 2]), vec![]), (Some([Some(two), Some(one)]), vec![two, one])] {
        for request in [Request::CardDhcp { luid: REAL, dns }, chosen(dns)] {
            let mut h = helper();
            h.system.change(REAL, |c| c.1.dns = vec![one]);
            assert_eq!(h.ask(request), Ok(()));
            assert_eq!(h.config(REAL).dns, after);
        }
    }
}

/// Ook de eigen DNS-servers op een kaart met automatisch adres; die raakten eerst kwijt.
#[test]
fn a_temporary_address_goes_back_with_the_dns_servers() {
    let mut h = helper();
    let before = Config { fixed: None, dns: vec![OWN_DNS] };
    h.system.change(REAL, |c| c.1 = before.clone());
    assert_eq!(h.ask(static_on(REAL, SERVER, true)), Ok(()));
    assert_eq!(h.config(REAL), Config { dns: vec![OWN_DNS], ..fixed(SERVER) });
    // Een ander tijdelijk adres verandert niet waar we naar teruggaan.
    assert_eq!(h.ask(static_on(REAL, Ipv4Addr::new(10, 0, 0, 1), true)), Ok(()));
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Ok(()));
    assert_eq!(h.config(REAL), before);
    assert!(h.journal.open.is_empty());
}

#[test]
fn cards_that_may_not_change_are_left_alone() {
    let mut h = helper();
    let never = Err(Failed::Card(NotAllowed::Never));
    assert_eq!(h.ask(static_on(VPN, PC, false)), never);
    assert_eq!(h.ask(Request::RenewAddress { luid: VPN }), never);
    assert_eq!(h.ask(static_on(HOTSPOT, PC, false)), never);
    assert_eq!(h.ask(to_dhcp(HYPER_V)), Err(Failed::Card(NotAllowed::AskFirst)));
    assert_eq!(h.ask(static_on(99, PC, false)), Err(Failed::CardGone));
    assert_eq!(h.calls(), 0);
    // Na de beheerdersvraag van Windows mag de Hyper-V-kaart wel, en komt het net zo in de lijst.
    let hyper_v = static_on(HYPER_V, PC, false).encode();
    assert_eq!(h.handle(&hyper_v, caller(), Way::Asked), Ok(()));
    assert_eq!(h.journal.log.last().unwrap().now, Some(fixed(PC)));
}

#[test]
fn without_a_note_nothing_changes() {
    let mut h = helper();
    h.journal.full = true;
    assert_eq!(h.ask(static_on(REAL, PC, false)), Err(Failed::NotRemembered));
    assert_eq!((h.calls(), h.config(REAL)), (0, dhcp()));
}

#[test]
fn when_windows_does_something_else_the_old_setting_returns() {
    for mood in [Mood::Lies, Mood::Refuses] {
        let mut h = helper();
        let before = Config { dns: vec![OWN_DNS], ..fixed(PC) };
        h.system.change(REAL, |c| c.1 = before.clone());
        h.system.moods.replace(vec![mood]);
        assert_eq!(h.ask(static_on(REAL, SERVER, true)), Err(Failed::Windows));
        assert_eq!(h.config(REAL), before);
        assert!(h.journal.open.is_empty());
        // De volgende vraag werkt gewoon.
        assert_eq!(h.ask(static_on(REAL, SERVER, true)), Ok(()));
    }
}

/// Mislukt ook het terugzetten, dan blijft het open staan en lukt het later alsnog, hoe de
/// kaart er dan ook bij staat.
#[test]
fn a_half_changed_card_stays_on_the_list() {
    let mut h = helper();
    h.system.change(REAL, |c| c.1 = fixed(PC));
    h.system.moods.replace(vec![Mood::Lies, Mood::Refuses, Mood::Refuses]);
    assert_eq!(h.ask(static_on(REAL, SERVER, false)), Err(Failed::Windows));
    assert_eq!(h.config(REAL), dhcp());
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Err(Failed::Windows));
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Ok(()));
    assert_eq!(h.config(REAL), fixed(PC));
}

#[test]
fn a_card_the_user_changed_himself_is_left_alone() {
    let mut h = helper();
    h.ask(static_on(REAL, SERVER, true)).unwrap();
    h.system.change(REAL, |c| c.1 = fixed(PC));
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Ok(()));
    assert_eq!(h.config(REAL), fixed(PC));
    assert!(h.journal.open.is_empty());
}

#[test]
fn a_card_that_is_gone_or_replaced() {
    let mut h = helper();
    h.ask(static_on(REAL, SERVER, true)).unwrap();
    let pulled_out = h.system.cards.borrow_mut().remove(0);
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Err(Failed::CardGone));
    assert_eq!(h.journal.open.len(), 1);
    // Een andere kaart kreeg hetzelfde nummer.
    h.system.cards.borrow_mut().push((Card { id: 77, ..pulled_out.0 }, pulled_out.1));
    let calls = h.calls();
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Err(Failed::NothingOpen));
    assert_eq!(h.calls(), calls);
    assert!(h.journal.open.is_empty());
}

#[test]
fn a_card_in_use_by_the_server_keeps_its_address() {
    let mut h = helper();
    h.ask(static_on(REAL, SERVER, true)).unwrap();
    assert_eq!(h.ask(static_on(REAL, PC, false)), Err(Failed::InUse));
    assert_eq!(h.ask(to_dhcp(REAL)), Err(Failed::InUse));
    assert_eq!(h.config(REAL), fixed(SERVER));
}

#[test]
fn an_address_is_only_taken_from_a_sleeping_hotspot_card() {
    let mut h = helper();
    h.system.change(HOTSPOT, |c| (c.0.is_up, c.1) = (false, fixed(SERVER)));
    assert_eq!(h.ask(static_on(REAL, SERVER, true)), Ok(()));
    assert_eq!(h.config(HOTSPOT), dhcp());
    // Ook die andere kaart staat in de lijst.
    assert_eq!(h.journal.log.iter().map(|e| e.luid).collect::<Vec<_>>(), [Some(HOTSPOT), Some(REAL)]);

    for (luid, is_up) in [(HOTSPOT, true), (HYPER_V, false)] {
        let mut h = helper();
        h.system.change(luid, |c| (c.0.is_up, c.1) = (is_up, fixed(SERVER)));
        assert_eq!(h.ask(static_on(REAL, SERVER, true)), Err(Failed::AddressTaken));
        assert_eq!((h.calls(), h.config(luid)), (0, fixed(SERVER)));
    }
}

/// Na een harde stop: de hotspotkaart stond op een eigen instelling, en die komt terug.
#[test]
fn a_sleeping_card_with_an_open_change_goes_back_to_what_it_was() {
    let mut h = helper();
    let before = Config { dns: vec![OWN_DNS], ..fixed(PC) };
    h.system.change(HOTSPOT, |c| c.1 = before.clone());
    h.ask(static_on(HOTSPOT, SERVER, true)).unwrap();
    h.system.change(HOTSPOT, |c| c.0.is_up = false);
    assert_eq!(h.ask(static_on(REAL, SERVER, true)), Ok(()));
    assert_eq!(h.config(HOTSPOT), before);
    assert_eq!(h.journal.open.iter().map(|o| o.luid).collect::<Vec<_>>(), [REAL]);
    // Stond het gevraagde adres er van tevoren al op, dan maakt terugzetten het niet vrij.
    h.ask(static_on(HOTSPOT, Ipv4Addr::new(10, 0, 0, 1), true)).unwrap();
    h.system.change(HOTSPOT, |c| c.1 = before.clone());
    let calls = h.calls();
    assert_eq!(h.ask(static_on(REAL, PC, true)), Err(Failed::AddressTaken));
    assert_eq!((h.calls(), h.config(HOTSPOT)), (calls, before));
}

/// We kunnen er maar een terugzetten, dus we beginnen er niet aan.
#[test]
fn a_card_with_more_addresses_is_left_alone() {
    let mut h = helper();
    let two = Config { fixed: fixed(PC).fixed.map(|f| Fixed { more: true, ..f }), dns: vec![] };
    h.system.change(REAL, |c| c.1 = two.clone());
    for request in [static_on(REAL, SERVER, true), static_on(REAL, SERVER, false), to_dhcp(REAL)] {
        assert_eq!(h.ask(request), Err(Failed::MoreAddresses));
    }
    assert_eq!((h.calls(), h.config(REAL)), (0, two.clone()));
    assert!(h.journal.open.is_empty());
    // Zette de gebruiker er later een adres bij, dan blijven we er bij het terugzetten ook af.
    let mut h = helper();
    h.ask(static_on(REAL, PC, true)).unwrap();
    h.system.change(REAL, |c| c.1 = two.clone());
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Ok(()));
    assert_eq!(h.config(REAL), two);
}

#[test]
fn a_card_named_like_our_number_stops_everything() {
    let mut h = helper();
    h.ask(static_on(REAL, SERVER, true)).unwrap();
    let calls = h.calls();
    h.system.other_name.set(Some(h.system.card(REAL).unwrap().index));
    assert_eq!(h.ask(static_on(REAL, PC, true)), Err(Failed::NameClash));
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Err(Failed::NameClash));
    // Niets gewijzigd en niets vergeten: na het hernoemen lukt het terugzetten alsnog.
    assert_eq!((h.calls(), h.journal.open.len()), (calls, 1));
    h.system.other_name.set(None);
    assert_eq!(h.ask(Request::CardRestore { luid: REAL }), Ok(()));
    assert_eq!(h.config(REAL), dhcp());
}

#[test]
fn a_ban_on_sharing_is_respected() {
    let mut h = helper();
    h.ask(static_on(HOTSPOT, SERVER, true)).unwrap();
    let calls = h.calls();
    h.system.forbidden.set(true);
    let hotspot = Request::HotspotOn { ssid: "T8-Lan".into(), passphrase: "geheim-woord".into() };
    assert_eq!(h.ask(hotspot), Err(Failed::Forbidden));
    assert_eq!(h.ask(Request::ShareOn { server: SERVER, mask: MASK }), Err(Failed::Forbidden));
    assert_eq!((h.calls(), h.system.hotspot.borrow().is_none()), (calls, true));
    assert_eq!(h.journal.log.last().unwrap().result, Err(Failed::Forbidden));
    // Uitzetten mag altijd.
    assert_eq!(h.ask(Request::HotspotOff), Ok(()));
    assert_eq!(h.ask(Request::ShareOff), Ok(()));
}

#[test]
fn a_new_address_is_only_asked_without_a_fixed_one() {
    let mut h = helper();
    assert_eq!(h.ask(Request::RenewAddress { luid: REAL }), Ok(()));
    h.system.fails.set(true);
    assert_eq!(h.ask(Request::RenewAddress { luid: REAL }), Err(Failed::Windows));
    h.system.change(REAL, |c| c.1 = fixed(PC));
    assert_eq!(h.ask(Request::RenewAddress { luid: REAL }), Err(Failed::HasFixedAddress));
    assert_eq!(h.calls(), 2);
}

#[test]
fn internet_is_only_shared_with_our_own_network() {
    let mut h = helper();
    let share = |server| Request::ShareOn { server, mask: MASK };
    assert_eq!(h.ask(share(SERVER)), Err(Failed::NothingOpen));
    // Een blijvend adres is geen netwerk van T8-Lan.
    h.ask(static_on(REAL, PC, false)).unwrap();
    assert_eq!(h.ask(share(PC)), Err(Failed::NothingOpen));
    h.ask(static_on(HOTSPOT, SERVER, true)).unwrap();
    assert_eq!(h.ask(share(Ipv4Addr::new(192, 168, 9, 1))), Err(Failed::NothingOpen));
    assert_eq!(h.ask(share(SERVER)), Ok(()));
    assert_eq!(h.system.calls.borrow().iter().filter(|c| c.starts_with("delen")).count(), 1);
}

/// Windows bewaart de regel zelf. Zonder aantekening zou hij blijven staan als het hulpdeel wegvalt.
#[test]
fn internet_is_not_shared_without_a_note() {
    let mut h = helper();
    h.ask(static_on(HOTSPOT, SERVER, true)).unwrap();
    let share = || Request::ShareOn { server: SERVER, mask: MASK };
    h.journal.full = true;
    assert_eq!(h.ask(share()), Err(Failed::NotRemembered));
    assert!(!h.system.sharing.get());
    // Lukt het half, dan gaat het meteen weer uit.
    h.journal.full = false;
    h.system.fails.set(true);
    assert_eq!(h.ask(share()), Err(Failed::Windows));
    assert!(!h.system.sharing.get() && !h.journal.sharing);
}

/// Na de beheerdersvraag van Windows draait er een los hulpdeel. Dat kent de dienst niet, en moet
/// dus van elke open wijziging afblijven.
#[test]
fn after_the_question_an_open_change_counts_as_in_use() {
    let mut h = helper();
    h.ask(static_on(REAL, SERVER, true)).unwrap();
    let mut apart = Helper::new(h.system, h.journal);
    let request = static_on(REAL, PC, false).encode();
    assert_eq!(apart.handle(&request, caller(), Way::Asked), Err(Failed::InUse));
    assert_eq!(apart.config(REAL), fixed(SERVER));
}

/// Naam en wachtwoord komen heel aan, geven geen enkele andere opdracht en staan nergens in de lijst.
#[test]
fn hotspot_text_arrives_whole_and_is_not_logged() {
    for text in STRANGE {
        let mut h = helper();
        assert_eq!(h.ask(Request::HotspotOn { ssid: text.into(), passphrase: text.into() }), Ok(()), "{text}");
        assert_eq!(*h.system.hotspot.borrow(), Some((text.into(), text.into())));
        assert_eq!(h.calls(), 0);
    }
    let mut h = helper();
    h.ask(Request::HotspotOn { ssid: "Geheime naam".into(), passphrase: "geheim-woord".into() }).unwrap();
    assert!(!format!("{:?}", h.journal.log).to_lowercase().contains("gehei"));
}

#[test]
fn everything_is_logged_also_a_refusal() {
    let mut h = helper();
    assert_eq!(h.handle(b"rommel", caller(), Way::Service), Err(Failed::Refused(Refused::Malformed)));
    let _ = h.ask(static_on(VPN, PC, false));
    h.ask(static_on(REAL, PC, false)).unwrap();
    let log = &h.journal.log;
    assert!(log.iter().all(|e| e.caller == caller()));
    assert_eq!(log.iter().map(|e| e.action).collect::<Vec<_>>(), [None, Some(Action::CardStatic), Some(Action::CardStatic)]);
    assert_eq!(log[1].result, Err(Failed::Card(NotAllowed::Never)));
    assert_eq!((&log[2].was, &log[2].now, log[2].result), (&Some(dhcp()), &Some(fixed(PC)), Ok(())));
}
