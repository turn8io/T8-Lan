//! `T8-Lan.exe mcp`: wat een assistent start (Claude Code: `claude mcp add t8-lan -- "<pad>\T8-Lan.exe" mcp`).
//! Elke regel op stdin is een JSON-RPC-bericht; het gaat over de pipe naar het venster, en het
//! antwoord komt als een regel op stdout. Geen poort, geen sleutel.
//!
//! Voor de pipe kijkt de brug na dat aan de andere kant echt het eigen T8-Lan-bestand draait, in
//! deze sessie. Een ander programma dat de naam eerder pakte, krijgt zo niets te horen.
//! Een verstuurde opdracht gaat nooit nog een keer.
//! Draait het venster niet, dan antwoordt de brug zelf: de tools bestaan, maar zeggen dat.

use super::lan::Refuse;
use super::{pipe_name, protocol, talk, MAX};
use crate::helper::process::{session_of, Process};
use crate::helper::wire::Held;
use std::io::{BufRead, Write};
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, SetNamedPipeHandleState, WaitNamedPipeW, PIPE_READMODE_MESSAGE};

/// Zo lang wachten als alle plekken van het venster bezet zijn.
const WAIT_MS: u32 = 5_000;

pub fn run() -> i32 {
    // De instellingen zijn van het venster; de brug spreekt de taal van Windows.
    crate::text::follow("auto");
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut window: Option<Held> = None;
    for line in stdin.lock().split(b'\n') {
        let Ok(line) = line else { break };
        let line = line.strip_suffix(b"\r").unwrap_or(&line);
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let answer = if line.len() > MAX {
            protocol::handle(b"te lang", &absent())
        } else {
            match through(&mut window, line, connect) {
                Reply::Answer(answer) => Some(answer),
                Reply::Lost => protocol::handle(line, &lost()),
                Reply::Absent => protocol::handle(line, &absent()),
                Reply::Busy => protocol::handle(line, &busy()),
            }
        };
        if let Some(answer) = answer.filter(|a| !a.is_empty()) {
            if stdout.write_all(&answer).and_then(|_| stdout.write_all(b"\n")).and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
    0
}

#[derive(Debug, PartialEq)]
enum Reply {
    Answer(Vec<u8>),
    /// Het venster kreeg de opdracht, maar er kwam geen antwoord.
    Lost,
    /// Het venster kreeg niets.
    Absent,
    /// Het venster draait, maar alle plekken zijn bezet.
    Busy,
}

/// Via het venster. Een verbroken verbinding (het venster ging dicht en weer open) probeert hij een
/// keer opnieuw, maar alleen zolang de opdracht niet verstuurd is: anders gebeurt een wijziging
/// misschien twee keer.
fn through(window: &mut Option<Held>, line: &[u8], connect: impl Fn() -> Result<Held, Reply>) -> Reply {
    for _ in 0..2 {
        let line_open = match window.take().map_or_else(&connect, Ok) {
            Ok(held) => window.insert(held),
            Err(why) => return why,
        };
        let pipe = line_open.0;
        if talk::send(pipe, line).is_ok() {
            return talk::receive(pipe).map_or_else(
                |_| {
                    *window = None;
                    Reply::Lost
                },
                Reply::Answer,
            );
        }
        *window = None;
    }
    Reply::Absent
}

fn connect() -> Result<Held, Reply> {
    let session = session_of(std::process::id()).ok_or(Reply::Absent)?;
    let pipe = open(&HSTRING::from(pipe_name(session)), WAIT_MS)?;
    is_our_window(&pipe, session).then_some(pipe).ok_or(Reply::Absent)
}

fn open(name: &HSTRING, wait_ms: u32) -> Result<Held, Reply> {
    // Alleen identificeren: het venster mag niet als deze brug optreden.
    let flags = FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0);
    let open = || {
        // SAFETY: gewone aanroep; de uitkomst is van ons.
        unsafe { CreateFileW(name, (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) }
    };
    let taken = |e: &windows::core::Error| e.code() == ERROR_PIPE_BUSY.to_hresult();
    let mut pipe = open();
    if pipe.as_ref().is_err_and(taken) {
        // SAFETY: gewone aanroep. Of er plek kwam, zegt de tweede poging.
        let _ = unsafe { WaitNamedPipeW(name, wait_ms) };
        pipe = open();
    }
    let pipe = Held(pipe.map_err(|e| if taken(&e) { Reply::Busy } else { Reply::Absent })?);
    let mode = PIPE_READMODE_MESSAGE;
    // SAFETY: `mode` leeft tot na de aanroep.
    unsafe { SetNamedPipeHandleState(pipe.0, Some(&mode), None, None) }.map_err(|_| Reply::Absent)?;
    Ok(pipe)
}

/// Aan de andere kant draait hetzelfde bestand als deze brug, in dezelfde sessie.
fn is_our_window(pipe: &Held, session: u32) -> bool {
    let mut id = 0;
    // SAFETY: een geldige plek.
    if unsafe { GetNamedPipeServerProcessId(pipe.0, &mut id) }.is_err() {
        return false;
    }
    let (Some(server), Ok(own)) = (Process::open(id), std::env::current_exe()) else { return false };
    server.runs(&own) && server.session() == Some(session)
}

fn lost() -> Refuse {
    Refuse(say!(
        "De verbinding met T8-Lan viel weg voor er antwoord kwam. Het kan zijn dat de opdracht wel is uitgevoerd. Lees eerst de stand (lan_lees) voordat je iets opnieuw doet.",
        "The connection to T8-Lan was lost before it answered. The command may have been carried out. Read the state first (lan_lees) before doing anything again."
    ))
}

fn busy() -> Refuse {
    Refuse(say!(
        "T8-Lan draait, maar er zijn al vier assistenten verbonden. Sluit er een af en probeer het opnieuw.",
        "T8-Lan is running, but four assistants are already connected. Close one and try again."
    ))
}

/// Het venster is er niet (of het is een ander programma).
fn absent() -> Refuse {
    Refuse(say!(
        "T8-Lan draait niet. De gebruiker start T8-Lan en zet in het venster, tab Instellingen, Assistent (MCP) aan.",
        "T8-Lan is not running. The user starts T8-Lan and turns on Assistant (MCP) in the window, Settings tab."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::thread::JoinHandle;
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_MESSAGE};

    fn place(name: &str) -> HSTRING {
        HSTRING::from(format!(r"\\.\pipe\T8-Lan-mcp-proef-{name}-{}", std::process::id()))
    }

    /// Een bezet venster is iets anders dan een venster dat niet draait.
    #[test]
    fn a_full_window_is_not_a_missing_one() {
        assert!(matches!(open(&place("nergens"), 50), Err(Reply::Absent)));
        let (line, heard) = window("vol", true, None);
        assert!(matches!(open(&place("vol"), 50), Err(Reply::Busy)));
        talk::send(line.0, b"klaar").unwrap();
        heard.join().unwrap();
    }

    /// Een venster dat een opdracht leest en dan `answer` geeft, of zonder antwoord dichtgaat. Bij
    /// `reads` false is het al dicht voor de opdracht komt. Geeft de lijn, en straks wat het las.
    fn window(name: &str, reads: bool, answer: Option<&'static [u8]>) -> (Held, JoinHandle<Option<Vec<u8>>>) {
        let name = place(name);
        let (ready, wait) = channel();
        let there = name.clone();
        let heard = std::thread::spawn(move || {
            // SAFETY: gewone aanroep; `Held` ruimt hem op.
            let pipe = Held(unsafe {
                CreateNamedPipeW(&there, PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 4096, 4096, 0, None)
            });
            assert!(!pipe.0.is_invalid());
            ready.send(()).unwrap();
            // SAFETY: de pipe is open. Een fout betekent hier dat de beller er al is.
            let _ = unsafe { ConnectNamedPipe(pipe.0, None) };
            let heard = reads.then(|| talk::receive(pipe.0).unwrap());
            if let Some(answer) = answer {
                talk::send(pipe.0, answer).unwrap();
            }
            heard
        });
        wait.recv().unwrap();
        // SAFETY: gewone aanroepen; `PIPE_READMODE_MESSAGE` leeft tot na de aanroep.
        let line = unsafe {
            let line = CreateFileW(&name, (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None);
            let line = Held(line.unwrap());
            SetNamedPipeHandleState(line.0, Some(&PIPE_READMODE_MESSAGE), None, None).unwrap();
            line
        };
        (line, heard)
    }

    /// Het venster kreeg de opdracht en viel weg: de brug belt niet nog eens, en zegt het eerlijk.
    #[test]
    fn a_command_is_never_sent_twice() {
        let (line, heard) = window("weg", true, None);
        let mut held = Some(line);
        assert_eq!(through(&mut held, b"wissel", || panic!("de brug stuurt de opdracht opnieuw")), Reply::Lost);
        assert!(held.is_none(), "de volgende opdracht krijgt een nieuwe lijn");
        assert_eq!(heard.join().unwrap().as_deref(), Some(&b"wissel"[..]));
    }

    /// Het venster ging dicht en weer open voor de opdracht: dan mag het wel opnieuw.
    #[test]
    fn a_closed_window_is_called_again() {
        let (dead, closed) = window("dicht", false, None);
        closed.join().unwrap();
        let (line, heard) = window("open", true, Some(b"klaar"));
        let again = std::cell::Cell::new(Some(line));
        assert_eq!(through(&mut Some(dead), b"lees", || again.take().ok_or(Reply::Absent)), Reply::Answer(b"klaar".to_vec()));
        assert_eq!(heard.join().unwrap().as_deref(), Some(&b"lees"[..]));
        assert_eq!(through(&mut None, b"lees", || Err(Reply::Absent)), Reply::Absent);
        assert_eq!(through(&mut None, b"lees", || Err(Reply::Busy)), Reply::Busy);
    }

    /// Een ingrijpende stap zonder venster zegt waarom, en niet dat de gebruiker nee zei.
    #[test]
    fn a_refusal_gives_the_real_reason() {
        let ask = br#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lan_doe",
            "arguments":{"stappen":[{"pad":"kaart/Ethernet/dhcp","bevestig":true}]}}}"#;
        for (lan, word) in [(lost(), "lan_lees"), (absent(), "MCP")] {
            let answer = String::from_utf8(protocol::handle(ask, &lan).unwrap()).unwrap();
            assert!(answer.contains(word) && !answer.contains("zei nee"), "{answer}");
        }
    }
}
