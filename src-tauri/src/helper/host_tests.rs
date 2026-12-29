//! De deur openhouden, op een echte pipe met een eigen naam. De dienst zelf draait alleen op de
//! test-pc.

use super::super::line::tests::call;
use super::super::line::{NoLine, Trouble};
use super::super::service::Link;
use super::super::work::tests::{to_dhcp, helper, REAL};
use super::*;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

/// Houd een deur open op een eigen draad. Geeft de draad terug zodra er gebeld kan worden.
fn host(name: &str, rest: Duration, stop: Stop) -> thread::JoinHandle<Duration> {
    let (tell, open) = mpsc::channel();
    let name = name.to_string();
    let thread = thread::spawn(move || {
        let mut service = Service::start(helper(), "niemand".into(), Arc::default());
        let mut door = Door::open(&name).unwrap();
        door.stop_on(stop.signal());
        let _ = tell.send(());
        let start = Instant::now();
        keep_open(&mut door, &mut service, rest);
        start.elapsed()
    });
    open.recv().unwrap();
    thread
}

fn name() -> String {
    format!(r"\\.\pipe\T8-Lan-proef-{}", crate::util::pseudo_uuid())
}

const LONG: Duration = Duration::from_secs(60);

#[test]
fn it_stops_after_a_rest_and_a_caller_starts_the_rest_again() {
    let (name, rest) = (name(), Duration::from_millis(800));
    let open = host(&name, rest, Stop::new().unwrap());
    thread::sleep(Duration::from_millis(500));
    // Een vreemde: er wordt opgehangen, en de deur blijft daarna gewoon open. Ophangen kan zo snel
    // gaan dat de beller nog bezig was zijn kant in te stellen (wedloop 27-12, 8 draden): dan
    // ziet hij een gesloten pipe in plaats van een verloren vraag. Opgehangen is het allebei.
    match call(&name, true) {
        Ok(mut line) => assert_eq!(line.ask(&to_dhcp(REAL)), Err(Trouble::Lost)),
        Err(NoLine::Windows(_)) => {}
        Err(other) => panic!("de vreemde kwam niet aan de deur: {other:?}"),
    }
    let took = open.join().unwrap();
    assert!(took >= Duration::from_millis(1200) && took < Duration::from_secs(10), "{took:?}");
    assert_eq!(call(&name, true).err(), Some(NoLine::Absent));
}

#[test]
fn it_stops_at_once_when_windows_says_so() {
    let (name, stop) = (name(), Stop::new().unwrap());
    let open = host(&name, LONG, stop);
    stop.now();
    assert!(open.join().unwrap() < Duration::from_secs(5));
    // Een sein van voor het openen telt ook.
    assert!(host(&name, LONG, stop).join().unwrap() < Duration::from_secs(5));
}

/// Ook midden in een gesprek, met een beller die niets zegt en niet ophangt.
#[test]
fn a_silent_caller_cannot_keep_it_from_stopping() {
    let (name, stop) = (name(), Stop::new().unwrap());
    let (tell, open) = mpsc::channel();
    let pipe = name.clone();
    let thread = thread::spawn(move || {
        let mut door = Door::open(&pipe).unwrap();
        door.stop_on(stop.signal());
        tell.send(()).unwrap();
        let mut caller = door.wait(Some(LONG)).unwrap();
        tell.send(()).unwrap();
        let start = Instant::now();
        assert_eq!(caller.receive(Some(LONG)), None);
        // En wie blijft praten krijgt ook niets meer.
        assert_eq!(caller.receive(Some(LONG)), None);
        start.elapsed()
    });
    open.recv().unwrap();
    let line = call(&name, true).unwrap();
    open.recv().unwrap();
    stop.now();
    assert!(thread.join().unwrap() < Duration::from_secs(5));
    drop(line);
}

/// Een ander programma heeft de naam. Een keer melden, en verdergaan zodra hij weg is.
#[test]
fn a_taken_name_is_told_and_tried_again() {
    let (name, stop) = (name(), Stop::new().unwrap());
    let told = std::cell::RefCell::new(Vec::new());
    let tell = |text: &str| told.borrow_mut().push(text.to_string());
    let other = Door::open(&name).unwrap();
    assert!(claim(&name, stop, Duration::from_millis(500), tell).is_err());
    assert_eq!(told.borrow().len(), 1);
    drop(other);

    let (ready, open) = mpsc::channel();
    let pipe = name.clone();
    let thread = thread::spawn(move || {
        let _other = Door::open(&pipe).unwrap();
        ready.send(()).unwrap();
        thread::sleep(Duration::from_millis(700));
    });
    open.recv().unwrap();
    assert!(claim(&name, stop, LONG, tell).is_ok());
    thread.join().unwrap();

    // Moeten we intussen stoppen, dan houdt het proberen op.
    let _other = Door::open(&name).unwrap();
    stop.now();
    let start = Instant::now();
    assert!(claim(&name, stop, LONG, tell).is_err() && start.elapsed() < Duration::from_secs(5));
}

/// Met de hand gestart is het geen dienst: dan doet het niets.
#[test]
fn by_hand_it_does_nothing() {
    assert!(serve().is_err());
    assert!(REPORTS.get().is_none());
}

/// De dienst haalt zichzelf alleen weg als T8-Lan er echt niet meer is en er niets meer terug moet.
#[test]
fn the_service_leaves_when_the_program_is_gone() {
    let here = std::env::current_exe().unwrap();
    let gone = here.with_file_name("T8-Lan-bestaat-niet.exe");
    assert!(left_behind(&gone, false));
    assert!(!left_behind(&gone, true) && !left_behind(&here, false));
}
