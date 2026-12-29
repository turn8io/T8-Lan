//! De kant van het venster: het hulpdeel bellen, nakijken of het echt is, en iets vragen.

use super::{reply, scm, SERVICE};
use super::request::Request;
use super::watch;
use super::wire::{is, Held, Wire};
use super::work::Failed;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_SHARE_NONE,
    FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, OPEN_EXISTING, SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe, SetNamedPipeHandleState, WaitNamedPipeW, PIPE_READMODE_MESSAGE};

/// Precies wat de deur aan een aangemelde gebruiker geeft.
const ACCESS: u32 = FILE_GENERIC_READ.0 | FILE_WRITE_DATA.0 | FILE_WRITE_ATTRIBUTES.0;
/// Anoniem: wie er ook opneemt, hij kan zich niet voordoen als de gebruiker. Het hulpdeel heeft dat
/// niet nodig, want dat vraagt Windows welk programma er belt.
const HOW: FILE_FLAGS_AND_ATTRIBUTES =
    FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED.0 | SECURITY_SQOS_PRESENT.0 | SECURITY_ANONYMOUS.0);

/// Zo lang wachten we als een ander in gesprek is.
const BUSY_LIMIT_MS: u32 = 2000;
/// Zo lang krijgt de dienst om te starten en eerst op te ruimen wat er nog openstond.
const START_LIMIT: Duration = watch::LIMIT;
const SEND_LIMIT: Duration = Duration::from_secs(5);
/// Iets langer dan het hulpdeel zelf over een opdracht mag doen.
const ANSWER_LIMIT: Duration = watch::LIMIT.saturating_add(Duration::from_secs(10));

#[derive(Debug, PartialEq, Eq)]
pub enum NoLine {
    /// Er luistert niemand: de dienst staat er niet of draait niet.
    Absent,
    Busy,
    /// Er luistert iets, maar niet onze dienst. Er is niets verstuurd.
    NotOurs,
    Windows(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    Failed(Failed),
    /// De verbinding is weg of het antwoord klopt niet. Of het gelukt is, is niet bekend: opnieuw
    /// bellen en naar de kaart kijken.
    Lost,
}

pub struct Line {
    wire: Wire,
    lost: bool,
}

impl Line {
    /// Bel de dienst van T8-Lan. Rust hij, dan starten we hem eerst.
    pub fn to_service() -> Result<Self, NoLine> {
        let call = || Self::open(super::pipe::NAME, |id| scm::running(SERVICE) == Some(id));
        after_start(call, || scm::start(SERVICE).is_ok(), START_LIMIT)
    }

    /// `ours` krijgt het nummer van het programma dat opneemt. Zegt die nee, dan sturen we niets.
    fn open(name: &str, ours: impl Fn(u32) -> bool) -> Result<Self, NoLine> {
        let wire = dial(&HSTRING::from(name))?;
        let windows = |e: windows::core::Error| NoLine::Windows(e.message());
        let mut id = 0;
        // SAFETY: twee geldige plekken en een open pipe.
        unsafe {
            GetNamedPipeServerProcessId(wire.pipe.0, &mut id).map_err(windows)?;
            SetNamedPipeHandleState(wire.pipe.0, Some(&PIPE_READMODE_MESSAGE), None, None).map_err(windows)?;
        }
        if ours(id) { Ok(Self { wire, lost: false }) } else { Err(NoLine::NotOurs) }
    }

    /// Is de dienst er nog? Leest en verstuurt niets.
    pub fn alive(&self) -> bool {
        // SAFETY: de pipe is open, en zonder plekken om naar te schrijven kijkt Windows alleen.
        !self.lost && unsafe { PeekNamedPipe(self.wire.pipe.0, None, 0, None, None, None) }.is_ok()
    }

    pub fn ask(&mut self, request: &Request) -> Result<(), Trouble> {
        if self.lost {
            return Err(Trouble::Lost);
        }
        // Tot het tegendeel blijkt: een laat antwoord mag nooit bij een volgende vraag horen.
        self.lost = true;
        self.wire.write(&request.encode(), SEND_LIMIT).map_err(|_| Trouble::Lost)?;
        let raw = self.wire.read(Some(ANSWER_LIMIT), None).map_err(|_| Trouble::Lost)?;
        let answer = reply::decode(&raw).ok_or(Trouble::Lost)?;
        self.lost = false;
        answer.map_err(Trouble::Failed)
    }
}

/// Neemt er niemand op, start hem dan een keer en blijf bellen tot hij er is.
fn after_start<T>(call: impl Fn() -> Result<T, NoLine>, start: impl Fn() -> bool, limit: Duration) -> Result<T, NoLine> {
    let first = call();
    if !matches!(first, Err(NoLine::Absent)) || !start() {
        return first;
    }
    let begun = Instant::now();
    loop {
        match call() {
            Err(NoLine::Absent) if begun.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            answer => return answer,
        }
    }
}

fn dial(name: &HSTRING) -> Result<Wire, NoLine> {
    let call = || {
        // SAFETY: gewone aanroep; de uitkomst is van ons.
        unsafe { CreateFileW(name, ACCESS, FILE_SHARE_NONE, None, OPEN_EXISTING, HOW, None) }
    };
    let pipe = call().or_else(|e| {
        if is(&e, ERROR_PIPE_BUSY) {
            // SAFETY: `name` eindigt op een nul.
            let _ = unsafe { WaitNamedPipeW(name, BUSY_LIMIT_MS) };
            call()
        } else {
            Err(e)
        }
    });
    let failed = |e: windows::core::Error| {
        if is(&e, ERROR_FILE_NOT_FOUND) {
            NoLine::Absent
        } else if is(&e, ERROR_PIPE_BUSY) {
            NoLine::Busy
        } else {
            NoLine::Windows(e.message())
        }
    };
    pipe.and_then(|p| Wire::new(Held(p))).map_err(failed)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Bel een proefdeur; `ours` zegt of we het programma aan de andere kant vertrouwen.
    pub fn call(name: &str, ours: bool) -> Result<Line, NoLine> {
        Line::open(name, |id| ours && id == std::process::id())
    }

    pub fn call_from_elsewhere(name: &str) -> Line {
        Line::open(name, |_| true).unwrap()
    }

    pub fn wire(line: &Line) -> &Wire {
        &line.wire
    }

    #[test]
    fn a_resting_service_is_started_once() {
        let (calls, starts) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let call = |answers_at: i32, no: fn() -> NoLine| {
            calls.set(0);
            starts.set(0);
            let call = || {
                calls.set(calls.get() + 1);
                if calls.get() >= answers_at { Ok(()) } else { Err(no()) }
            };
            let start = || {
                starts.set(starts.get() + 1);
                true
            };
            after_start(call, start, Duration::from_millis(500))
        };
        assert_eq!((call(1, || NoLine::Absent), starts.get()), (Ok(()), 0));
        assert_eq!((call(4, || NoLine::Absent), starts.get()), (Ok(()), 1));
        assert_eq!((call(99, || NoLine::Absent), starts.get()), (Err(NoLine::Absent), 1));
        // Luistert er een vreemde, dan helpt starten niet.
        assert_eq!((call(99, || NoLine::NotOurs), starts.get()), (Err(NoLine::NotOurs), 0));
        // Lukt starten niet, dan wachten we ook niet.
        let begun = Instant::now();
        assert_eq!(after_start(|| Err::<(), _>(NoLine::Absent), || false, START_LIMIT), Err(NoLine::Absent));
        assert!(begun.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn without_a_listener_there_is_no_line() {
        assert_eq!(call(r"\\.\pipe\T8-Lan-bestaat-niet", true).err(), Some(NoLine::Absent));
    }
}
