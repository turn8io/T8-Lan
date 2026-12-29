//! Het hulpdeel stopt, hangt, of wordt door een ander aangesproken.

use super::super::request::Request;
use super::super::who::tests::{visitor, WINDOW};
use super::super::who::Stranger;
use super::super::work::tests::*;
use super::super::work::Action;
use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Een beller die deze berichten stuurt en dan ophangt.
struct Call {
    visitor: Option<Visitor>,
    messages: VecDeque<Vec<u8>>,
    answers: Vec<Result<(), Failed>>,
    /// Hoe lang het hulpdeel op elk bericht wilde wachten.
    patience: Vec<Option<Duration>>,
    /// Zoveel antwoorden komen aan; daarna is de beller weg.
    listens: usize,
}

fn call(program: &str, requests: &[Request]) -> Call {
    Call {
        visitor: Some(visitor(program)),
        messages: requests.iter().map(|r| r.encode().to_vec()).collect(),
        answers: Vec::new(),
        patience: Vec::new(),
        listens: usize::MAX,
    }
}

impl Link for Call {
    fn visitor(&self) -> Option<Visitor> {
        self.visitor.clone()
    }
    fn receive(&mut self, patience: Option<Duration>) -> Option<Vec<u8>> {
        self.patience.push(patience);
        self.messages.pop_front()
    }
    fn answer(&mut self, result: Result<(), Failed>) -> bool {
        self.answers.push(result);
        self.answers.len() < self.listens
    }
}

type FakeService = Service<FakeWindows, FakeJournal>;

fn service(helper: Fake) -> FakeService {
    Service::start(helper, WINDOW.into(), Arc::default())
}

/// Het hulpdeel is weg en start opnieuw: Windows en de lijst op schijf bleven, het geheugen niet.
fn restarted(old: Fake) -> FakeService {
    service(Helper::new(old.system, old.journal))
}

fn hotspot_with_internet() -> [Request; 3] {
    [
        Request::HotspotOn { ssid: "T8-Lan".into(), passphrase: "geheim-woord".into() },
        static_on(HOTSPOT, SERVER, true),
        Request::ShareOn { server: SERVER, mask: MASK },
    ]
}

#[test]
fn when_the_window_is_gone_everything_temporary_goes_back() {
    let mut s = service(helper());
    let mut link = call(WINDOW, &hotspot_with_internet());
    s.serve(&mut link);
    assert_eq!(link.answers, [Ok(()); 3]);
    assert!(s.helper.system.hotspot.borrow().is_none());
    assert!(!s.helper.system.sharing.get() && !s.helper.journal.sharing);
    assert_eq!(s.helper.config(HOTSPOT), dhcp());
    assert!(s.helper.journal.open.is_empty());
    // Ook als de beller zijn antwoord niet meer afwacht.
    let mut link = call(WINDOW, &[static_on(REAL, SERVER, true)]);
    link.listens = 1;
    s.serve(&mut link);
    assert_eq!(s.helper.config(REAL), dhcp());
    // Een adres dat de gebruiker zelf koos blijft staan.
    s.serve(&mut call(WINDOW, &[static_on(REAL, PC, false)]));
    assert_eq!(s.helper.config(REAL), fixed(PC));
}

/// Windows zegt niets, maar het staat nog aan. Dan niet "uit" opschrijven, en het blijven proberen.
#[test]
fn what_does_not_go_off_is_not_called_off() {
    let mut s = service(helper());
    s.helper.system.stays_on.set(true);
    let mut requests = hotspot_with_internet().to_vec();
    requests.extend([Request::ShareOff, Request::HotspotOff]);
    let mut link = call(WINDOW, &requests);
    s.serve(&mut link);
    assert_eq!(link.answers[3..], [Err(Failed::Windows); 2]);
    assert!(s.helper.journal.sharing && s.helper.needs_window());
    let results = |s: &FakeService, action| -> Vec<_> {
        s.helper.journal.log.iter().filter(|e| e.action == Some(action)).map(|e| e.result).collect()
    };
    // Een keer op verzoek, een keer bij het opruimen.
    for action in [Action::ShareOff, Action::HotspotOff] {
        assert_eq!(results(&s, action), [Err(Failed::Windows); 2]);
    }
    // Ook na een herstart weten we het nog, en dan lukt het wel.
    s.helper.system.stays_on.set(false);
    let s = restarted(s.helper);
    assert!(!s.helper.system.sharing.get() && !s.helper.journal.sharing);
    assert_eq!(results(&s, Action::ShareOff).last(), Some(&Ok(())));
}

#[test]
fn a_restart_puts_back_what_was_open_before_anyone_calls() {
    let mut h = helper();
    for request in hotspot_with_internet() {
        h.ask(request).unwrap();
    }
    h.ask(static_on(REAL, PC, true)).unwrap();
    let s = restarted(h);
    assert!(!s.helper.system.sharing.get() && !s.helper.journal.sharing);
    assert_eq!((s.helper.config(HOTSPOT), s.helper.config(REAL)), (dhcp(), dhcp()));
    assert!(s.helper.journal.open.is_empty());
    let last = s.helper.journal.log.last().unwrap();
    assert_eq!((last.action, last.result), (Some(Action::CardRestore), Ok(())));
}

/// Drie keer hard gestopt voor er iets terug kon: Windows start de dienst dan niet meer. Start hij
/// later toch, door het venster of met de pc, dan gaat alles alsnog terug.
#[test]
fn after_three_hard_stops_the_next_start_still_puts_everything_back() {
    let mut h = helper();
    for request in hotspot_with_internet() {
        h.ask(request).unwrap();
    }
    h.ask(static_on(REAL, PC, true)).unwrap();
    for _ in 0..3 {
        h = Helper::new(h.system, h.journal);
        assert!(h.journal.sharing && h.journal.open.len() == 2, "nog niets terug");
    }
    let s = restarted(h);
    assert!(!s.helper.system.sharing.get() && !s.helper.journal.sharing && s.helper.journal.open.is_empty());
    assert_eq!((s.helper.config(HOTSPOT), s.helper.config(REAL)), (dhcp(), dhcp()));
}

/// Midden in een wijziging gestopt: de kaart staat half, en ook een blijvende keuze gaat terug.
#[test]
fn a_stop_halfway_leaves_no_half_card() {
    for temporary in [true, false] {
        let mut h = helper();
        h.system.change(REAL, |c| c.1 = fixed(PC));
        h.system.moods.replace(vec![Mood::Dies]);
        let died = catch_unwind(AssertUnwindSafe(|| h.ask(static_on(REAL, SERVER, temporary))));
        assert!(died.is_err());
        assert_eq!(h.config(REAL), dhcp(), "de proef zelf klopt niet");
        assert_eq!(restarted(h).helper.config(REAL), fixed(PC));
    }
}

#[test]
fn a_quiet_start_touches_nothing() {
    let mut s = service(helper());
    s.serve(&mut call(WINDOW, &[]));
    assert_eq!(s.helper.calls(), 0);
    assert!(s.helper.journal.log.is_empty());
}

/// De kaart was er bij de start niet. Zodra hij terug is moet hij goed komen, en mag de gebruiker
/// hem niet voor altijd "in gebruik" zien.
#[test]
fn a_card_that_returns_later_is_put_back_at_the_next_call() {
    let mut h = helper();
    h.ask(static_on(REAL, SERVER, true)).unwrap();
    let pulled_out = h.system.cards.borrow_mut().remove(0);
    let mut s = restarted(h);
    assert_eq!(s.helper.journal.open.len(), 1);
    s.helper.system.cards.borrow_mut().push(pulled_out);
    let mut link = call(WINDOW, &[static_on(REAL, PC, false)]);
    s.serve(&mut link);
    assert_eq!(link.answers, [Ok(())]);
    assert_eq!(s.helper.config(REAL), fixed(PC));
    assert!(s.helper.journal.open.is_empty());
}

/// Een kaart die niet terug wil houdt de andere niet op.
#[test]
fn one_stubborn_card_does_not_stop_the_rest() {
    let mut h = helper();
    h.ask(static_on(REAL, PC, true)).unwrap();
    h.ask(static_on(HOTSPOT, SERVER, true)).unwrap();
    h.system.moods.replace(vec![Mood::Refuses]);
    let mut s = restarted(h);
    assert_eq!((s.helper.config(REAL), s.helper.config(HOTSPOT)), (fixed(PC), dhcp()));
    s.serve(&mut call(WINDOW, &[]));
    assert_eq!(s.helper.config(REAL), dhcp());
}

#[test]
fn a_stranger_gets_nothing_not_even_an_answer() {
    let mut s = service(helper());
    let requests = [static_on(REAL, SERVER, true), Request::HotspotOff];
    let mut link = call(r"D:\kwaad.exe", &requests);
    s.serve(&mut link);
    // Niets gelezen, niets gezegd, niets gedaan, wel opgeschreven.
    assert_eq!((link.messages.len(), link.patience.len(), link.answers.len()), (2, 0, 0));
    assert_eq!(s.helper.calls(), 0);
    let log = &s.helper.journal.log;
    assert_eq!((log.len(), log[0].result), (1, Err(Failed::Stranger(Stranger::OtherProgram))));
    assert_eq!(log[0].caller.program, r"D:\kwaad.exe");

    let mut link = Call { visitor: None, ..call(WINDOW, &requests) };
    s.serve(&mut link);
    assert_eq!((link.messages.len(), s.helper.calls()), (2, 0));
    // Ook wie Windows niet kent laat een spoor na.
    assert_eq!(s.helper.journal.log[1].result, Err(Failed::Stranger(Stranger::Unknown)));
}

/// Blijven bellen mag de lijst niet volschrijven, en het venster moet er daarna gewoon in kunnen.
#[test]
fn a_stranger_that_keeps_calling_cannot_wash_away_the_list() {
    let mut s = service(helper());
    s.serve(&mut call(WINDOW, &[static_on(REAL, PC, false)]));
    for _ in 0..500 {
        s.serve(&mut call("kwaad.exe", &[Request::ShareOff]));
    }
    assert_eq!(s.helper.journal.log.len(), 1 + REFUSALS);
    let mut link = call(WINDOW, &[to_dhcp(REAL)]);
    s.serve(&mut link);
    assert_eq!(link.answers, [Ok(())]);
    // Hoeveel het er waren staat er wel, een keer.
    let rest: Vec<_> = s.helper.journal.log.iter().filter(|e| matches!(e.result, Err(Failed::NotListed(_)))).collect();
    assert_eq!((rest.len(), rest[0].result), (1, Err(Failed::NotListed(500 - REFUSALS as u32))));
}

#[test]
fn a_caller_that_floods_is_slowed_down_and_cleaned_up() {
    let mut s = service(helper());
    let many = vec![static_on(REAL, SERVER, true); REQUESTS + 10];
    let mut link = call(WINDOW, &many);
    s.serve(&mut link);
    assert_eq!(link.answers.iter().filter(|a| **a == Err(Failed::TooMany)).count(), 10);
    assert_eq!(s.helper.config(REAL), dhcp());
    // Opnieuw bellen geeft geen nieuwe ruimte.
    let mut link = call(WINDOW, &[static_on(REAL, PC, false)]);
    s.serve(&mut link);
    assert_eq!((link.answers, s.helper.config(REAL)), (vec![Err(Failed::TooMany)], dhcp()));
}

#[test]
fn the_brake_lets_go_after_a_minute() {
    let (mut brake, start) = (Brake::new(2), Instant::now());
    let at = |seconds| start + Duration::from_secs(seconds);
    assert_eq!([at(0), at(30), at(59)].map(|t| brake.allows(t)), [true, true, false]);
    assert_eq!([at(60), at(61), at(90)].map(|t| brake.allows(t)), [true, false, true]);
}

/// Wie niets doet houdt de enige plek niet bezet; wie een kaart in gebruik heeft wel.
#[test]
fn a_silent_caller_only_keeps_his_place_with_something_open() {
    let mut s = service(helper());
    let mut link = call(WINDOW, &[
        static_on(REAL, PC, false),
        static_on(REAL, SERVER, true),
        Request::CardRestore { luid: REAL },
        Request::HotspotOn { ssid: "T8-Lan".into(), passphrase: "geheim-woord".into() },
        Request::HotspotOff,
    ]);
    s.serve(&mut link);
    assert_eq!(link.answers, [Ok(()); 5]);
    let quiet = Some(QUIET);
    assert_eq!(link.patience, [quiet, quiet, None, quiet, None, quiet]);
}
