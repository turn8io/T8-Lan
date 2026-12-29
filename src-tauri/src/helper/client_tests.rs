//! Het venster met een nagemaakte lijn: wat er gevraagd wordt en wanneer de lijn open blijft.

use super::*;
use std::collections::VecDeque;
use std::sync::Arc;

const CARD: u64 = 7;
const SERVER: Ipv4Addr = Ipv4Addr::new(192, 168, 8, 8);
const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);

#[derive(Default)]
struct Seen {
    dials: usize,
    open: usize,
    asked: Vec<Request>,
    /// Wat het hulpdeel zegt; daarna zegt het steeds dat het gelukt is.
    answers: VecDeque<Result<(), Trouble>>,
    gone: bool,
}

type Shared = Arc<Mutex<Seen>>;

struct Fake(Shared);

impl Talk for Fake {
    fn ask(&mut self, request: &Request) -> Result<(), Trouble> {
        let mut seen = self.0.lock().unwrap();
        seen.asked.push(request.clone());
        seen.answers.pop_front().unwrap_or(Ok(()))
    }
    fn alive(&self) -> bool {
        !self.0.lock().unwrap().gone
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.0.lock().unwrap().open -= 1;
    }
}

fn client(answers: impl IntoIterator<Item = Result<(), Trouble>>) -> (Client<Fake>, Shared) {
    let seen = Arc::new(Mutex::new(Seen { answers: answers.into_iter().collect(), ..Seen::default() }));
    let dialed = Arc::clone(&seen);
    let dial = move || {
        let mut seen = dialed.lock().unwrap();
        (seen.dials, seen.open) = (seen.dials + 1, seen.open + 1);
        Ok(Fake(Arc::clone(&dialed)))
    };
    (Client::new(Box::new(dial)), seen)
}

fn borrow(client: &Client<Fake>) -> Result<(), String> {
    client.borrow_number("Ethernet", CARD, SERVER, MASK)
}

fn lines(seen: &Shared) -> (usize, usize) {
    let seen = seen.lock().unwrap();
    (seen.dials, seen.open)
}

#[test]
fn a_lasting_change_hangs_up_at_once() {
    let (client, seen) = client([]);
    for _ in 0..2 {
        assert_eq!(client.ask(&Request::CardDhcp { luid: CARD, dns: Some([None; 2]) }), Ok(()));
    }
    assert_eq!(lines(&seen), (2, 0));
    assert!(!client.lost());
}

#[test]
fn the_line_stays_open_while_something_is_borrowed() {
    let (client, seen) = client([]);
    borrow(&client).unwrap();
    client.share(SERVER, MASK).unwrap();
    assert_eq!(lines(&seen), (1, 1));
    client.unshare();
    assert_eq!(lines(&seen), (1, 1), "de kaart is nog geleend");
    client.give_back("Ethernet").unwrap();
    assert_eq!(lines(&seen), (1, 0));
    assert_eq!(seen.lock().unwrap().asked.last(), Some(&Request::CardRestore { luid: CARD }));
    assert!(!client.lost());
}

#[test]
fn a_refused_loan_is_not_held() {
    let (client, seen) = client([Err(Trouble::Failed(Failed::AddressTaken))]);
    assert!(borrow(&client).is_err());
    assert_eq!(lines(&seen), (1, 0));
    // Er valt niets terug te geven, dus dat vragen we ook niet.
    assert_eq!(client.give_back("Ethernet"), Ok(()));
    client.unshare();
    client.hotspot_off();
    assert_eq!(seen.lock().unwrap().asked.len(), 1);
}

#[test]
fn a_lost_line_is_told_once() {
    let (client, seen) = client([]);
    borrow(&client).unwrap();
    assert!(!client.lost());
    seen.lock().unwrap().gone = true;
    assert_eq!((client.lost(), client.lost()), (true, false));
    assert_eq!(lines(&seen).1, 0);
}

/// De hotspot staat niet in de lijst van het hulpdeel, dus na een nieuwe start weet het er niets van.
#[test]
fn a_hotspot_is_switched_off_after_the_helper_was_gone() {
    let (client, seen) = client([]);
    client.hotspot_on("T8-Lan", "geheim-woord").unwrap();
    seen.lock().unwrap().gone = true;
    assert!(client.lost());
    client.hotspot_off();
    client.hotspot_off();
    let asked = seen.lock().unwrap().asked.clone();
    assert_eq!(asked.iter().filter(|r| **r == Request::HotspotOff).count(), 1);
    assert_eq!(lines(&seen), (2, 0));
}

/// Na de derde harde stop start de dienst niet meer vanzelf; dan mag het venster niet zeggen dat de
/// kaart terug is.
#[test]
fn recovering_needs_a_helper_that_answers() {
    let (working, seen) = client([]);
    assert!(working.recover());
    assert_eq!(lines(&seen), (1, 0));
    assert!(!Client::<Fake>::new(Box::new(|| Err(NoLine::Absent))).recover());
}

/// Een andere wijziging merkt het eerder dan de wacht. De kaart is dan al terug, dus de DHCP-server
/// moet uit, ook al lukt opnieuw bellen.
#[test]
fn a_line_lost_during_another_change_is_told_too() {
    let (client, _) = client([Ok(()), Err(Trouble::Lost)]);
    borrow(&client).unwrap();
    let other = Request::RenewAddress { luid: 9 };
    assert!(client.ask(&other).is_err());
    assert_eq!(client.ask(&other), Ok(()));
    assert_eq!((client.lost(), client.lost()), (true, false));
}

#[test]
fn giving_back_calls_again_when_the_line_was_gone() {
    let nothing_open = Err(Trouble::Failed(Failed::NothingOpen));
    let (client, seen) = client([Ok(()), Err(Trouble::Lost), nothing_open]);
    borrow(&client).unwrap();
    assert_eq!(client.give_back("Ethernet"), Ok(()), "het hulpdeel had al opgeruimd");
    assert_eq!(lines(&seen), (2, 0));
}

#[test]
fn a_real_failure_to_give_back_is_told() {
    let (client, _) = client([Ok(()), Err(Trouble::Failed(Failed::Windows))]);
    borrow(&client).unwrap();
    assert!(client.give_back("Ethernet").is_err());
}

#[test]
fn sharing_that_windows_refuses_names_what_it_needs() {
    let (client, _) = client([Err(Trouble::Failed(Failed::Windows)), Err(Trouble::Failed(Failed::Forbidden))]);
    assert_eq!(client.share(SERVER, MASK), Err(nat::not_on()));
    assert_ne!(client.share(SERVER, MASK), Err(nat::not_on()), "verboden door de beheerder");
    assert!(nat::not_on().contains("Hyper-V"));
}

#[test]
fn servers_that_do_not_fit_are_left_alone() {
    let (one, two) = (Ipv4Addr::new(9, 9, 9, 9), Ipv4Addr::new(1, 1, 1, 1));
    assert_eq!(servers(None), None);
    assert_eq!(servers(Some(&[])), Some([None, None]));
    assert_eq!(servers(Some(&[one])), Some([Some(one), None]));
    assert_eq!(servers(Some(&[one, two])), Some([Some(one), Some(two)]));
    assert_eq!(servers(Some(&[one, two, one])), None);
    assert_eq!(servers(Some(&[Ipv4Addr::LOCALHOST])), None);
}

#[test]
fn no_helper_is_told_with_a_way_out() {
    let client = Client::<Fake>::new(Box::new(|| Err(NoLine::Windows("reden 5".into()))));
    let told = borrow(&client).unwrap_err();
    assert!(told.contains("reden 5") && told.contains(&as_admin()), "{told}");
    let told = text(&Problem::Trouble(Trouble::Failed(Failed::Card(NotAllowed::AskFirst))));
    assert!(told.contains(&as_admin()), "{told}");
}
