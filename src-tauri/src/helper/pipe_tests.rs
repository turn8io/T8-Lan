//! Over een echte pipe van Windows, met een eigen naam per proef. Zonder beheerdersrechten.

use super::super::line::tests::{call, call_from_elsewhere, wire};
use super::super::line::{NoLine, Trouble};
use super::super::request::Request;
use super::super::service::Service;
use super::super::who::Stranger;
use super::super::work::tests::{to_dhcp, helper, REAL};
use super::*;
use crate::recovery::rights;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
use windows::Win32::Security::{RevertToSelf, TOKEN_QUERY};
use windows::Win32::Security::Authorization::SE_KERNEL_OBJECT;
use windows::Win32::System::Pipes::ImpersonateNamedPipeClient;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, OpenProcess, OpenThreadToken, PROCESS_DUP_HANDLE};

const SOON: Option<Duration> = Some(Duration::from_secs(10));
/// Hiermee weet de proef hieronder welke pipe het andere programma moet bellen.
const PIPE_FOR_CHILD: &str = "T8_LAN_PROEF_PIPE";

fn name() -> String {
    format!(r"\\.\pipe\T8-Lan-proef-{}", crate::util::pseudo_uuid())
}

fn own_program() -> String {
    std::env::current_exe().unwrap().to_string_lossy().into_owned()
}

/// Een deur op een eigen draad. Komt terug zodra hij open is.
fn door<T: Send + 'static>(name: &str, work: impl FnOnce(&mut Door) -> T + Send + 'static) -> JoinHandle<T> {
    let (tell, open) = mpsc::channel();
    let name = name.to_string();
    let thread = thread::spawn(move || {
        let mut door = Door::open(&name).unwrap();
        let _ = tell.send(());
        work(&mut door)
    });
    open.recv().unwrap();
    thread
}

/// Een beller die verder klopt: een proef is niet getekend, en draait soms niet aan het scherm.
struct Trusted<'a>(Call<'a>);

impl Link for Trusted<'_> {
    fn visitor(&self) -> Option<Visitor> {
        self.0.visitor().map(|v| Visitor { signed: true, at_screen: true, remote: false, ..v })
    }
    fn receive(&mut self, patience: Option<Duration>) -> Option<Vec<u8>> {
        self.0.receive(patience)
    }
    fn answer(&mut self, result: Result<(), Failed>) -> bool {
        self.0.answer(result)
    }
}

#[test]
fn a_whole_conversation() {
    let name = name();
    let served = door(&name, |door| {
        let mut service = Service::start(helper(), own_program(), Arc::default());
        service.serve(&mut Trusted(door.wait(SOON).unwrap()));
        service.helper.calls()
    });
    let mut line = call(&name, true).unwrap();
    assert_eq!(line.ask(&to_dhcp(REAL)), Ok(()));
    assert_eq!(line.ask(&to_dhcp(999)), Err(Trouble::Failed(Failed::CardGone)));
    assert_eq!(line.ask(&Request::ShareOff), Ok(()));
    drop(line);
    assert!(served.join().unwrap() > 0);
}

/// Deze proef is niet getekend, dus zoals hij is komt hij er niet in: geen antwoord, wel een regel.
#[test]
fn a_stranger_is_hung_up_on() {
    let name = name();
    let served = door(&name, |door| {
        let mut service = Service::start(helper(), own_program(), Arc::default());
        service.serve(&mut door.wait(SOON).unwrap());
        (service.helper.calls(), service.helper.journal.log.last().map(|e| e.result))
    });
    let mut line = call(&name, true).unwrap();
    assert_eq!(line.ask(&to_dhcp(REAL)), Err(Trouble::Lost));
    assert_eq!(line.ask(&to_dhcp(REAL)), Err(Trouble::Lost));
    let (calls, last) = served.join().unwrap();
    assert_eq!(calls, 0);
    assert!(matches!(last, Some(Err(Failed::Stranger(Stranger::NotSigned | Stranger::NotAtScreen | Stranger::Remote)))), "{last:?}");
}

/// Zolang de DHCP-server of hotspot iets gebruikt, kijkt het venster hiermee of het hulpdeel er nog is.
#[test]
fn the_window_notices_when_the_helper_is_gone() {
    let name = name();
    let (hang_up, wait) = mpsc::channel::<()>();
    let served = door(&name, move |door| {
        let call = door.wait(SOON).unwrap();
        let _ = wait.recv();
        drop(call);
    });
    let line = call(&name, true).unwrap();
    assert!(line.alive());
    hang_up.send(()).unwrap();
    served.join().unwrap();
    assert!(!line.alive());
}

/// Wie er belt komt van Windows. Er is dan nog niets gelezen, en er is ook niets verstuurd.
#[test]
fn windows_says_who_is_calling() {
    let name = name();
    let seen = door(&name, |door| {
        let call = door.wait(SOON).unwrap();
        // Had het bellen voor de start van dit programma plaatsgevonden, dan klopt het niet.
        let too_early = process::visitor(call.wire.pipe.0, call.process.as_ref().unwrap(), 0);
        (call.visitor(), too_early)
    });
    let line = call(&name, true).unwrap();
    let (visitor, too_early) = seen.join().unwrap();
    drop(line);
    let visitor = visitor.expect("Windows zegt niet wie het is");
    assert!(visitor.caller.program.eq_ignore_ascii_case(&own_program()), "{}", visitor.caller.program);
    let user = std::env::var("USERNAME").unwrap().to_lowercase();
    assert!(visitor.caller.user.to_lowercase().ends_with(&format!("\\{user}")), "{}", visitor.caller.user);
    assert!(!visitor.signed);
    assert_eq!(too_early, None);
}

#[test]
fn only_people_at_this_pc_may_knock() {
    let door = Door::open(&name()).unwrap();
    let text = rights::of(door.wire.pipe.0, SE_KERNEL_OBJECT).unwrap();
    let list = &text[text.find("D:").unwrap()..];
    assert!(list.starts_with("D:P") && list.matches('(').count() == 3, "{text}");
    for rule in ["(D;;FA;;;NU)", "(A;;FA;;;SY)", "(A;;0x12018b;;;IU)"] {
        assert!(list.contains(rule), "{rule} niet in {text}");
    }
    // Dit is van buiten niet terug te lezen; via het netwerk bellen proberen we op de test-pc.
    assert_ne!(MODE.0 & PIPE_REJECT_REMOTE_CLIENTS.0, 0);
}

/// Een ander was eerder met onze naam en laat er meer toe. Dan niet meedoen, anders krijgen
/// sommige bellers hem aan de lijn.
#[test]
fn a_taken_name_is_not_shared() {
    let name = name();
    // SAFETY: gewone aanroep; `Held` ruimt hem op.
    let other = unsafe {
        CreateNamedPipeW(&HSTRING::from(&name), PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE, 255, BUFFER, BUFFER, 0, None)
    };
    assert!(!other.is_invalid());
    let other = Held(other);
    assert_eq!(Door::open(&name).err(), Some(Closed::Taken));
    drop(other);
    let first = Door::open(&name).unwrap();
    assert_eq!(Door::open(&name).err(), Some(Closed::Taken));
    drop(first);
}

#[test]
fn a_fake_service_gets_nothing() {
    let name = name();
    // Soms is de beller al weg voordat de deur hem ziet; dan is er ook niets gehoord.
    let heard = door(&name, |door| door.wait(SOON).ok().and_then(|mut call| call.receive(SOON)));
    assert_eq!(call(&name, false).err(), Some(NoLine::NotOurs));
    assert_eq!(heard.join().unwrap(), None);
}

/// Wie opneemt mag de gebruiker niet kunnen nadoen, ook niet na het lezen van een bericht.
#[test]
fn whoever_answers_cannot_act_as_the_user() {
    let name = name();
    let acted = door(&name, |door| {
        let mut call = door.wait(SOON).unwrap();
        assert!(call.receive(SOON).is_some());
        let mut token = HANDLE::default();
        // SAFETY: deze draad doet daarna niets meer als de beller.
        unsafe {
            let became = ImpersonateNamedPipeClient(call.wire.pipe.0).is_ok();
            let known = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token).is_ok();
            RevertToSelf().unwrap();
            if known {
                drop(Held(token));
            }
            became && known
        }
    });
    let line = call(&name, true).unwrap();
    wire(&line).write(b"hallo", ANSWER_LIMIT).unwrap();
    assert!(!acted.join().unwrap(), "de ander kon zien wie de gebruiker is");
}

#[test]
fn a_message_arrives_whole_or_ends_the_call() {
    let name = name();
    let heard = door(&name, |door| {
        let mut call = door.wait(SOON).unwrap();
        [call.receive(SOON), call.receive(SOON), call.receive(SOON)].map(|raw| raw.map(|r| r.len()))
    });
    let line = call(&name, true).unwrap();
    // Een half bericht houdt niemand op, en het volgende plakt er niet aan vast.
    wire(&line).write(&[1; 5], ANSWER_LIMIT).unwrap();
    // Het lange bericht is pas klaar als de deur ophangt. Wie het na ANSWER_LIMIT afbreekt, haalt het
    // weg voordat een trage deur het zag (wedloop 27-12, onder last); dus wachten in een eigen draad.
    let long = thread::spawn(move || {
        let _ = wire(&line).write(&[1; 4000], SOON.unwrap());
    });
    assert_eq!(heard.join().unwrap(), [Some(5), Some(request::LEN + 1), None]);
    long.join().unwrap();
}

#[test]
fn silence_and_goodbye_both_end_the_call() {
    let name = name();
    let (tell, quiet) = mpsc::channel();
    let heard = door(&name, move |door| {
        let mut call = door.wait(SOON).unwrap();
        let start = Instant::now();
        assert_eq!(call.receive(Some(Duration::from_millis(300))), None);
        tell.send(start.elapsed()).unwrap();
        // Zonder grens: dit komt alleen terug omdat de beller ophangt.
        call.receive(None)
    });
    let line = call(&name, true).unwrap();
    let waited = quiet.recv().unwrap();
    assert!(waited >= Duration::from_millis(250) && waited < Duration::from_secs(5), "{waited:?}");
    drop(line);
    assert_eq!(heard.join().unwrap(), None);
}

#[test]
fn one_caller_at_a_time() {
    let name = name();
    let (leave, stay) = mpsc::channel::<()>();
    let served = door(&name, move |door| {
        let first = door.wait(SOON).unwrap();
        let _ = stay.recv();
        drop(first);
        door.wait(SOON).unwrap().visitor().is_some()
    });
    let first = call(&name, true).unwrap();
    assert_eq!(call(&name, true).err(), Some(NoLine::Busy));
    drop(leave);
    // Opgehangen is de plek vrij, ook al houdt de eerste zijn kant nog vast.
    let second = call(&name, true).unwrap();
    assert!(served.join().unwrap());
    drop((first, second));
}

/// Een programma belt, geeft de verbinding aan een ander door en stopt. Dan is het gesprek voorbij,
/// want de nieuwe eigenaar is nooit nagekeken.
#[test]
fn a_call_ends_with_the_program_that_made_it() {
    let name = name();
    let mut door = Door::open(&name).unwrap();
    let mut child = Command::new(own_program())
        .args(["--exact", "helper::pipe::tests::another_program_calls", "--ignored", "--nocapture"])
        .env(PIPE_FOR_CHILD, &name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = child.stderr.take().unwrap();
    let call = door.wait(Some(Duration::from_secs(30)));
    let line = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .find_map(|l| l.split_once("LIJN ").and_then(|(_, n)| n.trim().parse::<usize>().ok()));
    let kept = line.and_then(|at| take_over(child.id(), HANDLE(at as *mut _)));
    let _ = child.kill();
    let ended = child.wait();

    // Zegt waarom: in de wedloop van 28-12 01:35 faalde dit alleen toen de pc geen geheugen meer had.
    let mut call = call.unwrap_or_else(|e| {
        let mut why = String::new();
        let _ = said.read_to_string(&mut why);
        panic!("geen beller binnen 30 s ({e:?}, kind: {ended:?}): {}", why.trim())
    });
    assert!(call.visitor().is_some());
    let kept = kept.expect("de verbinding is niet overgenomen");
    let start = Instant::now();
    assert_eq!(call.receive(SOON), None);
    assert!(start.elapsed() < Duration::from_secs(3), "bleef luisteren naar wie de lijn overnam");
    drop(kept);
}

/// Neem een open verbinding over van een ander programma van dezelfde gebruiker.
fn take_over(program: u32, line: HANDLE) -> Option<Held> {
    let mut copy = HANDLE::default();
    // SAFETY: `copy` is een geldige plek en wordt van ons.
    unsafe {
        let from = Held(OpenProcess(PROCESS_DUP_HANDLE, false, program).ok()?);
        DuplicateHandle(from.0, line, GetCurrentProcess(), &mut copy, 0, false, DUPLICATE_SAME_ACCESS).ok()?;
    }
    Some(Held(copy))
}

/// Geen proef op zichzelf: dit is het andere programma van de proef hierboven.
#[test]
#[ignore]
fn another_program_calls() {
    let Ok(name) = std::env::var(PIPE_FOR_CHILD) else { return };
    let line = call_from_elsewhere(&name);
    println!("\nLIJN {}", wire(&line).pipe.0.0 as usize);
    thread::sleep(Duration::from_secs(30));
}
