//! Regels in het logboek van Windows (Toepassing, bron "T8-Lan").

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::System::EventLog::{
    DeregisterEventSource, RegisterEventSourceW, ReportEventW, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE,
    REPORT_EVENT_TYPE,
};
use windows::Win32::System::Registry::{RegDeleteKeyW, RegSetKeyValueW, HKEY_LOCAL_MACHINE, REG_EXPAND_SZ};

const SOURCE: PCWSTR = w!("T8-Lan");
const KEY: PCWSTR = w!("SYSTEM\\CurrentControlSet\\Services\\EventLog\\Application\\T8-Lan");
/// Een programma van Windows zelf met voor elk nummer tot 1000 de tekst "%1". Zo hoeven we geen
/// eigen bestand met teksten mee te leveren.
const TEXTS: PCWSTR = w!("%SystemRoot%\\System32\\EventCreate.exe");

pub fn change(text: &str) {
    report(EVENTLOG_INFORMATION_TYPE, 1, text);
}

pub fn trouble(text: &str) {
    report(EVENTLOG_ERROR_TYPE, 2, text);
}

/// Lukt het niet, dan gaat het werk door: de eigen lijst is er ook nog.
fn report(kind: REPORT_EVENT_TYPE, id: u32, text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: `text` leeft tot na de aanroep, en we sluiten het logboek een keer.
    unsafe {
        let Ok(log) = RegisterEventSourceW(PCWSTR::null(), SOURCE) else { return };
        let _ = ReportEventW(log, kind, 0, id, None, 0, Some(&[PCWSTR(text.as_ptr())]), None);
        let _ = DeregisterEventSource(log);
    }
}

/// Bij het installeren: zeg Windows waar de teksten staan.
pub fn register() -> windows::core::Result<()> {
    // SAFETY: een vaste tekst die op een nul eindigt; de lengte is in bytes, met die nul erbij.
    unsafe {
        let size = (TEXTS.as_wide().len() as u32 + 1) * 2;
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, KEY, w!("EventMessageFile"), REG_EXPAND_SZ.0, Some(TEXTS.0.cast()), size).ok()
    }
}

pub fn unregister() -> WIN32_ERROR {
    // SAFETY: gewone aanroep met een vaste sleutel.
    unsafe { RegDeleteKeyW(HKEY_LOCAL_MACHINE, KEY) }
}
