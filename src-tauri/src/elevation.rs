//! Draait T8-Lan als beheerder, en zo nee: vraag het aan Windows.

use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{
    IsUserAnAdmin, ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub fn is_admin() -> bool {
    // SAFETY: gewone vraag zonder argumenten.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Start dit programma nog eens, nu als beheerder. Windows stelt de vraag; `false` bij "nee". Met
/// `wait` komt dit pas terug als die tweede klaar is, of de tijd om is.
pub fn run_as_admin(words: &str, wait: Option<Duration>) -> bool {
    let Ok(own) = std::env::current_exe() else { return false };
    let (file, words) = (HSTRING::from(own.as_path()), HSTRING::from(words));
    let mut ask = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // Zonder NOASYNC kan het starten verloren gaan als wij meteen daarna stoppen.
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(words.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: alle teksten eindigen op een nul en leven tot na de aanroep; `hProcess` is van ons.
    unsafe {
        if ShellExecuteExW(&mut ask).is_err() {
            return false;
        }
        if ask.hProcess.is_invalid() {
            return wait.is_none();
        }
        let done = wait.is_none_or(|limit| WaitForSingleObject(ask.hProcess, limit.as_millis() as u32) == WAIT_OBJECT_0);
        let _ = CloseHandle(ask.hProcess);
        done
    }
}
