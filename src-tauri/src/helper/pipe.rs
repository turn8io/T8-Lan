//! De deur van het hulpdeel: een afgeschermde pipe, en wie er belt.
//!
//! De volgorde ligt vast: eerst zeggen wie het is, dan pas lezen. Er is een plek, dus niemand komt
//! er tussendoor.

use super::process::{self, Process};
use super::service::Link;
use super::who::Visitor;
use super::wire::{is, Held, Silence, Wire};
use super::work::Failed;
use super::{reply, request};
use crate::recovery::rights::Rights;
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, DisconnectNamedPipe, NAMED_PIPE_MODE, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_MESSAGE,
};

pub const NAME: &str = r"\\.\pipe\T8-Lan-hulp";

/// Het netwerk (NU) niet, Windows zelf (SY) alles, wie op deze pc is aangemeld (IU) praten. Het
/// getal is lezen en schrijven zonder het recht om er zelf zo'n pipe bij te maken.
const RIGHTS: PCWSTR = w!("D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;0x12018b;;;IU)");

/// Alleen als eerste: bestaat de naam al, dan is die van een ander en luisteren we niet.
const OPEN: FILE_FLAGS_AND_ATTRIBUTES =
    FILE_FLAGS_AND_ATTRIBUTES(PIPE_ACCESS_DUPLEX.0 | FILE_FLAG_FIRST_PIPE_INSTANCE.0 | FILE_FLAG_OVERLAPPED.0);
const MODE: NAMED_PIPE_MODE =
    NAMED_PIPE_MODE(PIPE_TYPE_MESSAGE.0 | PIPE_READMODE_MESSAGE.0 | PIPE_REJECT_REMOTE_CLIENTS.0);
const BUFFER: u32 = 512;

/// Zo lang krijgt de ander om een antwoord van twee bytes aan te nemen.
const ANSWER_LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq, Eq)]
pub enum Closed {
    /// Een ander programma gebruikt de naam. Het hulpdeel hoort dan te stoppen en dat te melden.
    Taken,
    Windows(String),
}

pub struct Door {
    wire: Wire,
}

impl Door {
    pub fn open(name: &str) -> Result<Self, Closed> {
        let rights = Rights::new(RIGHTS).map_err(Closed::Windows)?;
        let attributes = rights.attributes();
        // SAFETY: `rights` leeft tot na de aanroep; daarna heeft Windows zijn eigen afschrift.
        let pipe = unsafe {
            CreateNamedPipeW(&HSTRING::from(name), OPEN, MODE, 1, BUFFER, BUFFER, 0, Some(&attributes))
        };
        if pipe.is_invalid() {
            let e = windows::core::Error::from_thread();
            let taken = is(&e, ERROR_ACCESS_DENIED) || is(&e, ERROR_PIPE_BUSY);
            return Err(if taken { Closed::Taken } else { Closed::Windows(e.message()) });
        }
        Wire::new(Held(pipe)).map(|wire| Self { wire }).map_err(|e| Closed::Windows(e.message()))
    }

    /// Houd overal mee op zodra dit sein afgaat. Het moet langer leven dan de deur.
    pub fn stop_on(&mut self, stop: HANDLE) {
        self.wire.stop_on(stop);
    }

    pub fn must_stop(&self) -> bool {
        self.wire.must_stop()
    }

    /// Wacht op de volgende beller. `Gone` als die alweer weg was: gewoon opnieuw wachten.
    pub fn wait(&mut self, patience: Option<Duration>) -> Result<Call<'_>, Silence> {
        // Vanaf hier hangt de `Drop` van `Call` altijd op, ook als er niets van komt.
        let mut call = Call { wire: &self.wire, process: None, visitor: None, over: false };
        self.wire.connect(patience)?;
        let connected = process::now();
        call.process = Process::of_caller(self.wire.pipe.0);
        call.visitor = call.process.as_ref().and_then(|p| process::visitor(self.wire.pipe.0, p, connected));
        Ok(call)
    }
}

/// Een beller. Zodra deze weg is, is er opgehangen en kan de volgende.
pub struct Call<'a> {
    wire: &'a Wire,
    /// Blijft open tot het gesprek voorbij is: zo blijft het nummer van dit programma bezet.
    process: Option<Process>,
    visitor: Option<Visitor>,
    over: bool,
}

impl Link for Call<'_> {
    fn visitor(&self) -> Option<Visitor> {
        self.visitor.clone()
    }

    /// Stopt ook als het programma eindigt: een ander kan zijn kant van de pipe openhouden.
    fn receive(&mut self, patience: Option<Duration>) -> Option<Vec<u8>> {
        if self.over {
            return None;
        }
        let raw = self.wire.read(patience, self.process.as_ref().map(|p| p.handle.0)).ok()?;
        // Te lang: deze ene keer weigeren, en de rest niet meer lezen.
        self.over = raw.len() > request::LEN;
        Some(raw)
    }

    fn answer(&mut self, result: Result<(), Failed>) -> bool {
        self.wire.write(&reply::encode(result), ANSWER_LIMIT).is_ok()
    }
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        // SAFETY: de pipe is open zolang de deur bestaat.
        let _ = unsafe { DisconnectNamedPipe(self.wire.pipe.0) };
    }
}

#[cfg(test)]
#[path = "pipe_tests.rs"]
mod tests;
