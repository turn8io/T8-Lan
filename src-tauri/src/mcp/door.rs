//! De MCP-pipe in het venster. Wie er binnenkomt, zegt Windows, niet de beller:
//! - alleen deze gebruiker (de rechten op de pipe), niet via het netwerk;
//! - alleen het eigen T8-Lan-bestand (`T8-Lan.exe mcp`), in deze sessie, achter het scherm.
//!
//! Staat MCP uit in het venster, dan komt er wel antwoord, maar alleen dat het uit staat. Zo weet
//! de assistent wat de gebruiker moet doen.

use super::lan::{App, Refuse};
use super::{pipe_name, protocol, talk, MAX};
use crate::helper::process::{self, Process};
use crate::helper::wire::Held;
use crate::recovery::rights::Rights;
use crate::{settings, util};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{LocalFree, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, HWND, LPARAM, WPARAM};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, NAMED_PIPE_MODE, PIPE_READMODE_MESSAGE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, KillTimer, MessageBoxW, PostMessageW, SetTimer, IDNO, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION,
    MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, WM_COMMAND,
};

/// Zoveel assistenten tegelijk.
const PLACES: u32 = 4;
const MODE: NAMED_PIPE_MODE =
    NAMED_PIPE_MODE(PIPE_TYPE_MESSAGE.0 | PIPE_READMODE_MESSAGE.0 | PIPE_REJECT_REMOTE_CLIENTS.0 | PIPE_WAIT.0);
/// Meer aanroepen per minuut is geen mens die iets vraagt maar een lus (Adviseur L6).
const PER_MINUTE: usize = 120;
/// Na zoveel geweigerde bellers een regel in het logboek, en daarna elke keer weer zoveel.
const REFUSED_NOTE: u32 = 10;

/// Zo lang staat de vraag open. Daarna is het nee: een ja van een uur later hoort niet meer bij wat er
/// toen gevraagd werd.
const ANSWER_TIME: Duration = Duration::from_secs(120);

static RECENT: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// Open de deur. Lukt het niet (de naam is van een ander), dan is er gewoon geen MCP.
pub fn open(app: AppHandle) {
    std::thread::spawn(move || {
        if let Err(e) = listen(&app) {
            crate::helper::eventlog::trouble(&format!("MCP: de pipe gaat niet open ({e})"));
        }
    });
}

fn listen(app: &AppHandle) -> Result<(), String> {
    let name = HSTRING::from(pipe_name(process::session_of(std::process::id()).ok_or("sessie onbekend")?));
    let rights = only_for(&own_sid()?)?;
    let (mut first, mut waits) = (true, 0u32);
    loop {
        let pipe = match make(&name, &rights, first) {
            Ok(pipe) => pipe,
            Err(e) if first => return Err(e),
            // Alle plekken bezet, of een ander probeert de naam: even wachten, en dat melden (Adviseur L-e).
            Err(e) => {
                waits += 1;
                if worth_a_note(waits) {
                    crate::helper::eventlog::trouble(&format!("MCP: geen nieuwe plek aan de pipe ({e}); al {waits} keer"));
                }
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        (first, waits) = (false, 0);
        // SAFETY: de pipe is open; zonder OVERLAPPED wacht dit tot er iemand is.
        let connected = unsafe { ConnectNamedPipe(pipe.0, None) };
        if connected.is_err() && windows::core::Error::from_thread().code() != ERROR_PIPE_CONNECTED.to_hresult() {
            // Blijft dit misgaan, dan niet rondjes draaien op volle kracht.
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let since = process::now();
        let app = app.clone();
        let pipe = Own(pipe);
        std::thread::spawn(move || {
            let pipe = pipe.take();
            if welcome(pipe.0, since) {
                serve(&app, pipe.0);
            }
            // SAFETY: de pipe is van deze draad.
            let _ = unsafe { DisconnectNamedPipe(pipe.0) };
        });
    }
}

/// Alleen deze gebruiker (en Windows zelf); het netwerk nooit. Het label laat een programma met
/// gewone rechten erin, ook als het venster als beheerder draait.
fn only_for(sid: &str) -> Result<Rights, String> {
    let text = HSTRING::from(format!("D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;{sid})S:(ML;;NW;;;ME)"));
    Rights::new(PCWSTR(text.as_ptr()))
}

/// Een plek aan de pipe. Alleen de eerste keer als eerste: daarna is de naam al van ons.
fn make(name: &HSTRING, rights: &Rights, first: bool) -> Result<Held, String> {
    let attributes = rights.attributes();
    let flags = PIPE_ACCESS_DUPLEX.0 | if first { FILE_FLAG_FIRST_PIPE_INSTANCE.0 } else { 0 };
    // SAFETY: `rights` leeft tot na de aanroep; daarna heeft Windows zijn eigen afschrift.
    let pipe = unsafe {
        CreateNamedPipeW(name, FILE_FLAGS_AND_ATTRIBUTES(flags), MODE, PLACES, 64 * 1024, 64 * 1024, 0, Some(&attributes))
    };
    if pipe.is_invalid() {
        return Err(windows::core::Error::from_thread().message());
    }
    Ok(Held(pipe))
}

/// Alleen `T8-Lan.exe mcp` van deze installatie, in deze sessie, van wie er achter het scherm zit.
fn welcome(pipe: HANDLE, since: u64) -> bool {
    let own = std::env::current_exe().ok();
    let fine = Process::of_caller(pipe).is_some_and(|caller| {
        let visitor = process::visitor(pipe, &caller, since);
        visitor.is_some_and(|v| !v.remote && v.at_screen) && own.as_ref().is_some_and(|own| caller.runs(own))
            && caller.session() == process::session_of(std::process::id())
    });
    if !fine {
        let refused = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
        if refused.is_multiple_of(REFUSED_NOTE) {
            crate::helper::eventlog::trouble(&format!("MCP: {refused} keer een ander programma aan de pipe geweigerd"));
        }
    }
    fine
}

fn serve(app: &AppHandle, pipe: HANDLE) {
    while let Ok(message) = talk::receive(pipe) {
        let answer = if let Some(why) = closed(app) {
            protocol::handle(&message, &Refuse(why))
        } else {
            let answer = protocol::handle(&message, &App(app.clone()));
            tell_window(app, &message, answer.as_deref());
            fitting(&message, answer)
        };
        // Op een melding komt geen antwoord; de brug wacht toch, dus een leeg bericht.
        if talk::send(pipe, answer.as_deref().unwrap_or_default()).is_err() {
            return;
        }
    }
}

/// Een antwoord dat niet door de pipe past, wordt een uitleg. Anders valt de lijn weg, en weet de
/// assistent niet of zijn opdracht is uitgevoerd.
fn fitting(message: &[u8], answer: Option<Vec<u8>>) -> Option<Vec<u8>> {
    if answer.as_ref().is_none_or(|a| a.len() <= MAX) {
        return answer;
    }
    protocol::handle(message, &Refuse(say!(
        "Het antwoord is te groot om door te geven. De opdracht zelf is wel uitgevoerd. Vraag minder in een keer.",
        "The answer is too large to pass on. The command itself was carried out. Ask for less at once."
    )))
}

/// Waarom er nu niets mag, of `None`.
fn closed(app: &AppHandle) -> Option<String> {
    let enabled = settings::load(app).is_ok_and(|s| s.mcp_enabled);
    refusal(enabled, crate::elevation::is_admin(), in_time())
}

/// Los van Windows, zodat de volgorde te beproeven is: uit gaat voor alles, dan beheerder, dan de grens.
fn refusal(enabled: bool, admin: bool, in_time: bool) -> Option<String> {
    if !enabled {
        return Some(say!(
            "MCP staat uit. De gebruiker zet het aan in het venster van T8-Lan, tab Instellingen, onder Assistent (MCP).",
            "MCP is off. The user turns it on in the T8-Lan window, Settings tab, under Assistant (MCP)."
        ));
    }
    // Draait het venster als beheerder (zonder hulpdeel), dan zou een gewoon programma via MCP iets met
    // beheerdersrechten doen (Adviseur L-d). Dan alleen het venster zelf.
    if admin {
        return Some(say!(
            "T8-Lan draait nu als beheerder; dan kan het niet via MCP. Dat kan als T8-Lan met zijn hulpdeel draait, zoals na een gewone installatie.",
            "T8-Lan is running as administrator; MCP is not available then. It is when T8-Lan runs with its helper, as after a normal install."
        ));
    }
    (!in_time).then(|| say!(
        "Meer dan {PER_MINUTE} aanroepen in een minuut. Wacht even en vraag meer in een keer (lan_lees neemt een rij paden).",
        "More than {PER_MINUTE} calls in a minute. Wait a moment and ask for more at once (lan_lees takes a list of paths)."
    ))
}

/// De eerste keer dat de pipe geen plek krijgt, en daarna elke tien minuten (een poging per seconde).
fn worth_a_note(waits: u32) -> bool {
    waits == 1 || waits.is_multiple_of(600)
}

/// Een pipe die naar zijn eigen draad gaat; daar heeft hij een eigenaar.
struct Own(Held);
// SAFETY: een verwijzing van Windows die elke draad mag gebruiken, en hierna alleen door die draad.
unsafe impl Send for Own {}

impl Own {
    /// Als methode, zodat de draad de hele `Own` meeneemt en niet alleen de verwijzing erin.
    fn take(self) -> Held {
        self.0
    }
}

fn in_time() -> bool {
    let Ok(mut recent) = RECENT.lock() else { return false };
    let now = Instant::now();
    while recent.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
        recent.pop_front();
    }
    recent.push_back(now);
    recent.len() <= PER_MINUTE
}

/// Het venster laat zien dat er een assistent bezig is, en leest daarna de stand opnieuw.
fn tell_window(app: &AppHandle, message: &[u8], answer: Option<&[u8]>) {
    let Ok(asked) = serde_json::from_slice::<Value>(message) else { return };
    if asked.get("method").and_then(Value::as_str) != Some("tools/call") {
        return;
    }
    let tool = asked.pointer("/params/name").and_then(Value::as_str).unwrap_or_default();
    let failed = answer
        .and_then(|a| serde_json::from_slice::<Value>(a).ok())
        .is_none_or(|a| a.pointer("/result/isError").and_then(Value::as_bool) != Some(false));
    // Adviseur L5: het venster toont de laatste aanroep.
    let _ = app.emit("mcp-call", json!({ "tool": tool, "fout": failed, "om": util::now_ms() }));
}

/// Vraag de gebruiker in het venster (Adviseur M1). Uit te zetten, maar alleen in het venster.
pub fn ask(app: &AppHandle, what: &str) -> bool {
    if settings::load(app).is_ok_and(|s| !s.mcp_ask) {
        return true;
    }
    let text = say!(
        "Een assistent (MCP) wil in T8-Lan:\n\n{what}\n\nMag dat?",
        "An assistant (MCP) wants to do this in T8-Lan:\n\n{what}\n\nAllow it?",
        what = what
    );
    said_yes(&text, ANSWER_TIME)
}

fn said_yes(text: &str, limit: Duration) -> bool {
    let (text, title) = (HSTRING::from(text), HSTRING::from("T8-Lan"));
    // Nee is de standaard: een Enter die voor iets anders bedoeld was, zegt geen ja.
    let style = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND;
    // SAFETY: de klok hoort bij deze draad en gaat hierna weg; beide teksten leven tot na de aanroep.
    unsafe {
        let clock = SetTimer(None, 0, limit.as_millis() as u32, Some(too_late));
        // Zonder klok geen vraag: die zou eindeloos open kunnen staan.
        let yes = clock != 0 && MessageBoxW(None, &text, &title, style) == IDYES;
        let _ = KillTimer(None, clock);
        yes
    }
}

/// De tijd is om. Deze draad heeft maar een venster: de vraag.
unsafe extern "system" fn too_late(_: HWND, _: u32, _: usize, _: u32) {
    // SAFETY: `press_no` is geldig zolang dit programma draait.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(press_no), LPARAM(0)) };
}

unsafe extern "system" fn press_no(window: HWND, _: LPARAM) -> BOOL {
    // SAFETY: gewone aanroep; is het venster al weg, dan gebeurt er niets.
    let _ = unsafe { PostMessageW(Some(window), WM_COMMAND, WPARAM(IDNO.0 as usize), LPARAM(0)) };
    true.into()
}

/// De SID van deze gebruiker als tekst, voor de rechten op de pipe.
fn own_sid() -> Result<String, String> {
    let mut token = HANDLE::default();
    let mut room = [0u64; 16];
    let mut used = 0;
    // SAFETY: elke lengte hoort bij zijn plek; wat Windows geeft, geven we terug.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(|e| e.message())?;
        let token = Held(token);
        GetTokenInformation(token.0, TokenUser, Some(room.as_mut_ptr().cast()), size_of_val(&room) as u32, &mut used)
            .map_err(|e| e.message())?;
        let sid = (*room.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).map_err(|e| e.message())?;
        let out = text.to_string().map_err(|e| e.to_string());
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING};

    fn open(name: &HSTRING) -> windows::core::Result<Held> {
        // SAFETY: gewone aanroep; de uitkomst is van ons.
        unsafe { CreateFileW(name, (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }
            .map(Held)
    }

    /// De rechten op de pipe laten deze gebruiker erin, en een andere gebruiker niet. De andere gebruiker
    /// is hier een SID die niet van ons is: dan staan wij aan de verkeerde kant, precies als een ander.
    #[test]
    fn only_the_same_user_gets_through_the_door() {
        let me = own_sid().unwrap();
        if me == "S-1-5-18" {
            eprintln!("overgeslagen: als Windows zelf (SY) mag je overal in");
            return;
        }
        let name = |who: &str| HSTRING::from(format!(r"\\.\pipe\T8-Lan-mcp-proef-{who}-{}", std::process::id()));
        let mine = name("ik");
        let _door = make(&mine, &only_for(&me).unwrap(), true).unwrap();
        assert!(open(&mine).is_ok(), "deze gebruiker hoort erin");

        let theirs = name("ander");
        let _door = make(&theirs, &only_for("S-1-5-21-1000000000-2000000000-300000000-1001").unwrap(), true).unwrap();
        let refused = open(&theirs).err().expect("een andere gebruiker komt er niet in");
        assert_eq!(refused.code(), ERROR_ACCESS_DENIED.to_hresult());
    }

    #[link(name = "user32")]
    extern "system" {
        fn CreateDesktopW(name: PCWSTR, device: usize, mode: usize, flags: u32, access: u32, rights: usize) -> isize;
        fn SetThreadDesktop(desktop: isize) -> i32;
        fn CloseDesktop(desktop: isize) -> i32;
    }

    /// Op een eigen bureaublad, zodat niemand de vraag ziet of er per ongeluk op klikt.
    #[test]
    fn a_question_without_an_answer_becomes_no() {
        let name = HSTRING::from(format!("T8-Lan-proef-{}", std::process::id()));
        // SAFETY: gewone aanroepen; de naam leeft tot na de aanroep. GENERIC_ALL op een eigen bureaublad.
        let desktop = unsafe { CreateDesktopW(PCWSTR(name.as_ptr()), 0, 0, 0, 0x1000_0000, 0) };
        assert_ne!(desktop, 0);
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: deze draad heeft nog geen vensters.
            assert_ne!(unsafe { SetThreadDesktop(desktop) }, 0);
            let since = Instant::now();
            tell.send((said_yes("proef", Duration::from_millis(300)), since.elapsed())).unwrap();
        });
        let (yes, took) = told.recv_timeout(Duration::from_secs(20)).expect("de vraag blijft staan");
        assert!(!yes && took >= Duration::from_millis(250), "{took:?}");
        // SAFETY: van ons, en hierna niet meer gebruikt.
        unsafe { CloseDesktop(desktop) };
    }

    /// Adviseur L-d: als beheerder nooit bediening via MCP, ook als MCP aan staat.
    #[test]
    fn as_administrator_mcp_refuses() {
        assert!(refusal(true, false, true).is_none());
        assert!(refusal(true, true, true).is_some_and(|w| w.contains("beheerder") || w.contains("administrator")));
        assert!(refusal(false, false, true).is_some_and(|w| w.contains("MCP")));
        assert!(refusal(true, false, false).is_some());
    }

    #[test]
    fn an_answer_that_is_too_large_becomes_an_explanation() {
        let ask = br#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"lan_lees","arguments":{"paden":["kaarten"]}}}"#;
        assert_eq!(fitting(ask, Some(vec![b' '; MAX])).map(|a| a.len()), Some(MAX));
        assert_eq!(fitting(ask, None), None);
        let answer = fitting(ask, Some(vec![b' '; MAX + 1])).unwrap();
        assert!(answer.len() < MAX);
        let answer: Value = serde_json::from_slice(&answer).unwrap();
        assert_eq!(answer["id"], 7);
        assert!(answer.to_string().contains("te groot") || answer.to_string().contains("too large"), "{answer}");
    }

    /// Adviseur L-e: een bezette pipe komt in het logboek, maar niet elke seconde.
    #[test]
    fn a_taken_pipe_is_noted_but_not_every_second() {
        let notes: Vec<u32> = (1..=1800).filter(|w| worth_a_note(*w)).collect();
        assert_eq!(notes, [1, 600, 1200, 1800]);
    }

    /// Wie de naam al heeft, houdt hem: een tweede eerste plek gaat niet open.
    #[test]
    fn the_name_stays_with_who_took_it_first() {
        let rights = only_for(&own_sid().unwrap()).unwrap();
        let name = HSTRING::from(format!(r"\\.\pipe\T8-Lan-mcp-proef-eerst-{}", std::process::id()));
        let _first = make(&name, &rights, true).unwrap();
        assert!(make(&name, &rights, true).is_err());
    }
}
