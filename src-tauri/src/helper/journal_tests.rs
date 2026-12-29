//! De lijst op schijf, op een eigen plek van de gebruiker zelf.

use super::super::card::{Config, Way};
use super::super::service::Service;
use super::super::who::tests::WINDOW;
use super::super::work::tests::{dhcp, fixed, helper, static_on, PC, REAL, SERVER};
use super::super::work::{Action, Caller, Failed, Helper, System};
use super::*;
use crate::recovery::store::Place;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use windows::core::HSTRING;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

/// Ruimt de sleutel op, ook als de proef zakt.
struct Own(HSTRING);

impl Own {
    fn new() -> Self {
        Self(HSTRING::from(format!("Software\\T8-Lan-proef-{}", crate::util::pseudo_uuid())))
    }
    fn place(&self) -> Place {
        let rights = w!("D:P(A;;KA;;;SY)(A;;KA;;;BA)(A;;KA;;;BU)");
        Place { root: HKEY_CURRENT_USER, key: PCWSTR(self.0.as_ptr()), rights }
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = self.place().remove();
    }
}

/// Wat de lijst aan Windows vroeg.
#[derive(Clone, Default)]
struct Seen {
    at_boot: Rc<RefCell<Vec<bool>>>,
    told: Rc<RefCell<Vec<String>>>,
    refuses: Rc<Cell<bool>>,
}

impl Seen {
    fn around(&self) -> Around {
        let (boot, tell) = (self.clone(), self.clone());
        Around {
            at_boot: Box::new(move |on| {
                boot.at_boot.borrow_mut().push(on);
                !boot.refuses.get()
            }),
            tell: Box::new(move |text| tell.told.borrow_mut().push(text.into())),
        }
    }
}

fn change(luid: u64) -> Open {
    let was = Config { dns: vec![[9, 9, 9, 9].into()], ..dhcp() };
    Open { luid, id: u128::MAX - u128::from(luid), was, now: fixed(SERVER), complete: true }
}

fn entry(luid: u64) -> Entry {
    let caller = Caller { program: WINDOW.into(), user: r"PC\gebruiker".into() };
    Entry { caller, action: Some(Action::CardStatic), luid: Some(luid), was: Some(dhcp()), now: Some(fixed(PC)), result: Ok(()) }
}

#[test]
fn everything_is_still_there_after_a_restart() {
    let (own, seen) = (Own::new(), Seen::default());
    let mut disk = Disk::read(own.place(), seen.around());
    assert!(disk.open().is_empty() && !disk.sharing());
    assert!(disk.remember(change(u64::MAX)) && disk.remember(change(2)) && disk.note_sharing(true));
    let failed = Entry { result: Err(Failed::NotListed(7)), ..entry(3) };
    disk.log(entry(REAL));
    disk.log(failed.clone());
    drop(disk);

    let mut disk = Disk::read(own.place(), seen.around());
    assert_eq!(disk.open(), [change(u64::MAX), change(2)]);
    assert!(disk.sharing());
    // In deze sleutel kan elk programma schrijven, dus voor het venster telt hij niet.
    assert!(!open_at(own.place()));
    assert_eq!(disk.list.iter().map(|l| l.entry.clone()).collect::<Vec<_>>(), [entry(REAL), failed]);
    assert!(disk.list.iter().all(|l| l.at_ms > 0));
    // Dezelfde kaart staat er nooit twee keer in.
    assert!(disk.remember(change(2)));
    disk.forget(u64::MAX);
    assert_eq!(Disk::read(own.place(), seen.around()).open(), [change(2)]);
}

/// Stroom weg met een open wijziging: de volgende start zet de kaart terug.
#[test]
fn a_change_left_open_goes_back_at_the_next_start() {
    let (own, seen) = (Own::new(), Seen::default());
    let mut first = Helper::new(helper().system, Disk::read(own.place(), seen.around()));
    let caller = Caller { program: WINDOW.into(), user: String::new() };
    let asked = first.handle(&static_on(REAL, SERVER, true).encode(), caller, Way::Service);
    assert_eq!(asked, Ok(()));
    let card = first.system.card(REAL).unwrap();
    assert_eq!(first.system.config(&card), Some(fixed(SERVER)));
    let windows = first.system;

    let again = Helper::new(windows, Disk::read(own.place(), seen.around()));
    let service = Service::start(again, WINDOW.into(), Arc::default());
    assert_eq!(service.helper.system.config(&card), Some(dhcp()));
    assert!(Disk::read(own.place(), seen.around()).open().is_empty());
}

#[test]
fn windows_starts_us_only_while_something_is_open() {
    let (own, seen) = (Own::new(), Seen::default());
    let mut disk = Disk::read(own.place(), seen.around());
    assert!(disk.remember(change(1)) && disk.remember(change(2)) && disk.note_sharing(true));
    assert_eq!(*seen.at_boot.borrow(), [true]);
    disk.forget(1);
    disk.forget(2);
    assert_eq!(*seen.at_boot.borrow(), [true]);
    assert!(disk.note_sharing(false));
    assert_eq!(*seen.at_boot.borrow(), [true, false]);

    // Wil Windows dat niet, dan staat de wijziging er ook niet in en gaat hij niet door.
    seen.refuses.set(true);
    assert!(!disk.remember(change(1)) && !disk.note_sharing(true));
    assert!(disk.open().is_empty() && !disk.sharing());
    assert!(Disk::read(own.place(), seen.around()).open().is_empty());
}

/// Wat een gewoon programma kan schrijven voeren we nooit uit.
#[test]
fn what_an_ordinary_program_can_write_is_thrown_away() {
    let (own, seen) = (Own::new(), Seen::default());
    assert!(Disk::read(own.place(), seen.around()).remember(change(REAL)));
    assert!(Disk::load(own.place(), seen.around()).unwrap().open().is_empty());
    assert_eq!(own.place().read(PENDING), None);
}

#[test]
fn an_ordinary_program_cannot_write_the_real_list() {
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
        eprintln!("overgeslagen: deze proef draait als beheerder");
        return;
    }
    assert!(PLACE.write(w!("Proef"), "x").is_err());
}

#[test]
fn unreadable_is_told_and_not_guessed() {
    let (own, seen) = (Own::new(), Seen::default());
    own.place().write(PENDING, r#"{"open":[{"luid":1}],"sharing":true}"#).unwrap();
    let disk = Disk::read(own.place(), seen.around());
    assert!(disk.open().is_empty() && !disk.sharing());
    assert_eq!(seen.told.borrow().len(), 1);
}

#[test]
fn the_list_keeps_the_newest_and_the_event_log_gets_all() {
    let (own, seen) = (Own::new(), Seen::default());
    let mut disk = Disk::read(own.place(), seen.around());
    let all = KEEP as u64 + 5;
    disk.list = (0..all - 1).map(|luid| Listed { at_ms: 1, entry: entry(luid) }).collect();
    disk.log(entry(all - 1));
    let disk = Disk::read(own.place(), seen.around());
    let luids: Vec<u64> = disk.list.iter().filter_map(|l| l.entry.luid).collect();
    assert_eq!(luids, (5..all).collect::<Vec<_>>());

    let told = seen.told.borrow().concat();
    for part in ["CardStatic: done", WINDOW, r"PC\gebruiker", "before: automatic", "after: 192.168.1.10 mask 255.255.255.0"] {
        assert!(told.contains(part), "{part} niet in {told}");
    }
}
