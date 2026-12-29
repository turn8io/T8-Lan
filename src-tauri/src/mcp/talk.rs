//! Een bericht over de MCP-pipe lezen of schrijven. Beide kanten gebruiken dit; de pipe staat op
//! berichten, dus een bericht komt heel aan of niet.

use super::MAX;
use windows::Win32::Foundation::{ERROR_MORE_DATA, HANDLE};
use windows::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile};

pub fn send(pipe: HANDLE, message: &[u8]) -> Result<(), ()> {
    if message.len() > MAX {
        return Err(());
    }
    let mut written = 0;
    // SAFETY: `message` leeft tot na de aanroep; de pipe is open en zonder OVERLAPPED.
    unsafe { WriteFile(pipe, Some(message), Some(&mut written), None) }.map_err(|_| ())?;
    if written as usize != message.len() {
        return Err(());
    }
    // SAFETY: idem.
    let _ = unsafe { FlushFileBuffers(pipe) };
    Ok(())
}

/// Het volgende bericht. `Err` als de ander weg is of het bericht groter is dan [`MAX`].
pub fn receive(pipe: HANDLE) -> Result<Vec<u8>, ()> {
    let mut all = Vec::new();
    let mut room = vec![0u8; 16 * 1024];
    loop {
        let mut got = 0;
        // SAFETY: Windows schrijft hooguit `room.len()` bytes in `room`.
        let read = unsafe { ReadFile(pipe, Some(&mut room), Some(&mut got), None) };
        all.extend_from_slice(&room[..got as usize]);
        if all.len() > MAX {
            return Err(());
        }
        match read {
            Ok(()) => return Ok(all),
            Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() => continue,
            Err(_) => return Err(()),
        }
    }
}
