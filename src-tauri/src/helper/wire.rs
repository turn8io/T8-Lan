//! Berichten over een pipe, met een grens aan het wachten. Gebruikt door beide kanten.
//!
//! Een bericht komt als geheel aan of niet: Windows bewaart de grenzen. Een half bericht laat dus
//! niemand wachten op de rest.

use std::time::Duration;
use windows::core::{Error, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_MORE_DATA, ERROR_PIPE_CONNECTED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Pipes::ConnectNamedPipe;
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, WaitForSingleObject, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// Een byte meer dan de langste vraag: zo is te zien dat een bericht te lang was.
const ROOM: usize = super::request::LEN + 1;

/// Een verwijzing van Windows die vanzelf dichtgaat.
pub struct Held(pub HANDLE);

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: de verwijzing is van ons en wordt hierna niet meer gebruikt.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Silence {
    /// De ander is weg.
    Gone,
    /// De ander zei te lang niets.
    TooLong,
}

pub struct Wire {
    pub pipe: Held,
    ready: Held,
    /// Gaat dit sein af, dan houdt elk wachten op en begint er geen nieuw. Leeft langer dan wij.
    stop: Option<HANDLE>,
}

// SAFETY: verwijzingen van Windows die elke draad mag gebruiken; er is steeds een eigenaar.
unsafe impl Send for Wire {}

impl Wire {
    /// De pipe moet open zijn met `FILE_FLAG_OVERLAPPED`; anders werkt geen enkele grens.
    pub fn new(pipe: Held) -> windows::core::Result<Self> {
        // SAFETY: zonder naam en zonder eigen rechten; de uitkomst is van ons.
        let ready = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }?;
        Ok(Self { pipe, ready: Held(ready), stop: None })
    }

    /// Het sein moet langer leven dan deze verbinding.
    pub fn stop_on(&mut self, stop: HANDLE) {
        self.stop = Some(stop);
    }

    pub fn must_stop(&self) -> bool {
        // SAFETY: het sein is open zolang deze verbinding bestaat.
        self.stop.is_some_and(|stop| unsafe { WaitForSingleObject(stop, 0) } == WAIT_OBJECT_0)
    }

    /// Wacht op wie de pipe opent.
    pub fn connect(&self, patience: Option<Duration>) -> Result<(), Silence> {
        // SAFETY: `finish` wacht tot Windows klaar is met `over`.
        self.finish(patience, None, |pipe, over| unsafe { ConnectNamedPipe(pipe, Some(over)) }).map(|_| ())
    }

    /// Het volgende bericht, hooguit [`ROOM`] bytes ervan. Stopt ook als `other` eindigt.
    pub fn read(&self, patience: Option<Duration>, other: Option<HANDLE>) -> Result<Vec<u8>, Silence> {
        let mut room = [0u8; ROOM];
        // SAFETY: `finish` wacht tot Windows klaar is met `room` en `over`.
        let len = self.finish(patience, other, |pipe, over| unsafe { ReadFile(pipe, Some(&mut room), None, Some(over)) })?;
        Ok(room[..len.min(ROOM)].to_vec())
    }

    pub fn write(&self, message: &[u8], patience: Duration) -> Result<(), Silence> {
        // SAFETY: `finish` wacht tot Windows klaar is met `message` en `over`.
        let len = self.finish(Some(patience), None, |pipe, over| unsafe { WriteFile(pipe, Some(message), None, Some(over)) })?;
        if len == message.len() { Ok(()) } else { Err(Silence::Gone) }
    }

    /// Start iets en wacht tot het klaar is. Duurt het te lang, dan breekt dit het af en wacht tot
    /// Windows er echt van af is: daarna mag het geheugen weg.
    fn finish(
        &self,
        patience: Option<Duration>,
        other: Option<HANDLE>,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> Result<usize, Silence> {
        // Vooraf, want wie blijft praten is altijd eerder klaar dan het sein.
        if self.must_stop() {
            return Err(Silence::Gone);
        }
        let mut over = OVERLAPPED { hEvent: self.ready.0, ..Default::default() };
        let over = &raw mut over;
        if let Err(e) = start(self.pipe.0, over) {
            // Hij was er al voordat we gingen wachten.
            if is(&e, ERROR_PIPE_CONNECTED) {
                return Ok(0);
            }
            if !is(&e, ERROR_IO_PENDING) && !is(&e, ERROR_MORE_DATA) {
                return Err(Silence::Gone);
            }
        }
        let limit = patience.map_or(INFINITE, |p| u32::try_from(p.as_millis()).unwrap_or(INFINITE - 1));
        let ends: Vec<HANDLE> = std::iter::once(self.ready.0).chain(other).chain(self.stop).collect();
        let mut bytes = 0;
        // SAFETY: alle verwijzingen zijn open, en `over` leeft tot na `GetOverlappedResult`.
        let (woke, result) = unsafe {
            let woke = WaitForMultipleObjects(&ends, false, limit);
            if woke != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.pipe.0, Some(over.cast_const()));
            }
            (woke, GetOverlappedResult(self.pipe.0, over.cast_const(), &mut bytes, true))
        };
        match result {
            Ok(()) => Ok(bytes as usize),
            Err(e) if is(&e, ERROR_MORE_DATA) => Ok(bytes as usize),
            Err(_) if woke == WAIT_TIMEOUT => Err(Silence::TooLong),
            Err(_) => Err(Silence::Gone),
        }
    }
}

pub fn is(error: &Error, code: WIN32_ERROR) -> bool {
    error.code() == code.to_hresult()
}
