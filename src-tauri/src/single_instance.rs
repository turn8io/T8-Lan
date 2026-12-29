//! Eén instantie van T8-Lan per sessie, zonder extra crate: een named mutex bepaalt wie
//! de eerste is, een named event laat een tweede start het bestaande venster tonen.
//!
//! Waarom niet de Tauri single-instance plugin: die werkt prima, maar T8-Lan moet klein
//! blijven en de `windows`-crate zit er al in. Dit zijn vier Win32-aanroepen.
//!
//! Gedrag: de tweede instantie (Startmenu-klik terwijl de tray-app al draait, of de
//! Taakplanner-taak naast een handmatige start) zet het event en stopt direct, zónder
//! een tweede tray-icoon. De eerste instantie wacht op dat event en toont zijn venster.

use crate::recovery::rights::Rights;
use crate::tray;
use tauri::AppHandle;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE,
};

/// `Local\`: per aanmeldsessie, zodat een geëleveerde en een gewone start van dezelfde
/// gebruiker elkaar wél zien.
const MUTEX_NAME: &str = "Local\\T8-Lan-SingleInstance";
const SHOW_EVENT_NAME: &str = "Local\\T8-Lan-ShowWindow";
/// Windows (SY) en beheer (BA) alles; wie op deze pc is aangemeld (IU) mag seinen, meer niet.
const SHOW_RIGHTS: PCWSTR = w!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x0002;;;IU)");

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `true` als dit de eerste (en dus de echte) instantie is. Bij `false` is het bestaande
/// venster al gevraagd zichzelf te tonen en hoort de aanroeper meteen te stoppen.
///
/// De mutex-handle wordt bewust nooit gesloten: hij moet precies zo lang leven als het
/// proces.
pub fn claim_primary() -> bool {
    let name = wide(MUTEX_NAME);
    // SAFETY: geldige, nul-getermineerde UTF-16-naam; geen security-attributen nodig.
    let created = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) };
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    match created {
        Ok(_handle) if !already => true,
        // Mutex bestaat al (of kon niet gemaakt worden terwijl hij bestaat): tweede start.
        _ => {
            wake_running();
            false
        }
    }
}

/// Vraag de draaiende instantie om zijn venster te tonen. Faalt stil als er (net) geen
/// draaiende instantie is, en geeft dan `false`.
pub fn wake_running() -> bool {
    let name = wide(SHOW_EVENT_NAME);
    // SAFETY: zie `claim_primary`.
    let Ok(ev) = (unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) }) else { return false };
    let woken = unsafe { SetEvent(ev) }.is_ok();
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(ev) };
    woken
}

/// Start de wachtthread die bij elk show-signaal het hoofdvenster naar voren haalt.
pub fn watch_show_requests(app: AppHandle) {
    let name = wide(SHOW_EVENT_NAME);
    // Auto-reset event: na elke WaitForSingleObject weer "uit", dus één show per signaal.
    // Met eigen rechten: draait dit T8-Lan als beheerder, dan kan een gewone tweede start het
    // anders niet seinen en gebeurt er niets.
    let rights = Rights::new(SHOW_RIGHTS).ok();
    let attributes = rights.as_ref().map(Rights::attributes);
    let attributes = attributes.as_ref().map(std::ptr::from_ref);
    // SAFETY: zie `claim_primary`; de rechten leven tot na de aanroep.
    let Ok(ev) = (unsafe { CreateEventW(attributes, false, false, PCWSTR(name.as_ptr())) }) else {
        return;
    };
    let raw = ev.0 as usize;
    std::thread::Builder::new()
        .name("t8-single-instance".into())
        .spawn(move || {
            let handle = HANDLE(raw as *mut _);
            loop {
                // SAFETY: de handle blijft geldig zolang dit proces leeft (nooit gesloten).
                let _ = unsafe { WaitForSingleObject(handle, INFINITE) };
                tray::show_main(&app, None);
            }
        })
        .ok();
}
