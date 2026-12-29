//! Wat Windows zelf over de beller zegt. Niets hiervan komt uit een bericht van de beller.

use super::signature;
use super::who::Visitor;
use super::wire::Held;
use super::work::Caller;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Security::{GetTokenInformation, LookupAccountSidW, TokenUser, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFinalPathNameByHandleW, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING,
    VOLUME_NAME_NT,
};
use windows::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeClientSessionId};
use windows::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTSClientProtocolType, WTSDomainName, WTSFreeMemory, WTSGetActiveConsoleSessionId,
    WTSQuerySessionInformationW, WTSUserName, WTS_INFO_CLASS,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_NAME_NATIVE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

/// Langer dan elk pad dat Windows kent.
const PATH_ROOM: usize = 32_768;
/// Van [`WTSClientProtocolType`]: het beeldscherm van de pc zelf, geen extern bureaublad.
const AT_THE_PC: u16 = 0;

/// Het programma aan de andere kant. Zolang deze bestaat, geeft Windows zijn nummer niet aan een
/// ander programma.
pub struct Process {
    id: u32,
    pub handle: Held,
}

impl Process {
    pub fn open(id: u32) -> Option<Self> {
        // SAFETY: gewone aanroep; de uitkomst is van ons.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, id) }.ok()?;
        Some(Self { id, handle: Held(handle) })
    }

    /// Het programma dat deze pipe opende.
    pub fn of_caller(pipe: HANDLE) -> Option<Self> {
        let mut id = 0;
        // SAFETY: `id` is een geldige plek.
        unsafe { GetNamedPipeClientProcessId(pipe, &mut id) }.ok()?;
        Self::open(id)
    }

    /// Of dit programma precies dit bestand draait (dezelfde plek op schijf, niet alleen de naam).
    pub fn runs(&self, path: &std::path::Path) -> bool {
        open_to_check(&path.to_string_lossy()).is_some_and(|file| self.runs_file(&file))
    }

    /// Of dit programma het geopende bestand draait. We vergelijken de plek op schijf: een letter als
    /// `P:` kan voor elk programma iets anders betekenen.
    fn runs_file(&self, file: &Held) -> bool {
        self.path(PROCESS_NAME_NATIVE).is_some_and(|running| same_file(&running, file))
    }

    pub fn session(&self) -> Option<u32> {
        session_of(self.id)
    }

    fn started(&self) -> Option<u64> {
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: vier geldige plekken.
        unsafe { GetProcessTimes(self.handle.0, &mut start, &mut end, &mut kernel, &mut user) }.ok()?;
        Some(number(start))
    }

    fn path(&self, form: PROCESS_NAME_FORMAT) -> Option<String> {
        let mut room = vec![0u16; PATH_ROOM];
        let mut len = room.len() as u32;
        // SAFETY: Windows schrijft hooguit `len` tekens.
        unsafe { QueryFullProcessImageNameW(self.handle.0, form, PWSTR(room.as_mut_ptr()), &mut len) }.ok()?;
        String::from_utf16(room.get(..len as usize)?).ok()
    }

    /// `DOMEIN\naam`, zoals [`at_screen`] hem ook krijgt.
    fn account(&self) -> Option<String> {
        let mut token = HANDLE::default();
        // Ruim genoeg voor de langste gebruiker (68 bytes) en goed uitgelijnd.
        let mut room = [0u64; 16];
        let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
        let (mut name_len, mut domain_len, mut used) = (name.len() as u32, domain.len() as u32, 0);
        let mut kind = SID_NAME_USE::default();
        // SAFETY: elke lengte hoort bij zijn plek, en de SID wijst in `room`.
        unsafe {
            OpenProcessToken(self.handle.0, TOKEN_QUERY, &mut token).ok()?;
            let token = Held(token);
            GetTokenInformation(token.0, TokenUser, Some(room.as_mut_ptr().cast()), size_of_val(&room) as u32, &mut used).ok()?;
            let sid = (*room.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            LookupAccountSidW(
                PCWSTR::null(), sid, Some(PWSTR(name.as_mut_ptr())), &mut name_len, Some(PWSTR(domain.as_mut_ptr())),
                &mut domain_len, &mut kind,
            )
            .ok()?;
        }
        let text = |room: &[u16], len: u32| String::from_utf16(room.get(..len as usize)?).ok();
        Some(format!("{}\\{}", text(&domain, domain_len)?, text(&name, name_len)?))
    }

    /// Of het bestand dat echt draait van Turn8 is. We houden het open zodat niemand het onder het
    /// kijken verwisselt.
    fn signed(&self, path: &str) -> bool {
        open_to_check(path).is_some_and(|file| self.runs_file(&file) && signature::is_ours(&file, path))
    }
}

pub fn open_to_check(path: &str) -> Option<Held> {
    let path = HSTRING::from(path);
    // SAFETY: gewone aanroep; de uitkomst is van ons. Schrijven of wissen mag intussen niemand.
    let file = unsafe {
        CreateFileW(&path, FILE_GENERIC_READ.0, FILE_SHARE_READ, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
    };
    file.ok().map(Held)
}

fn same_file(running: &str, file: &Held) -> bool {
    let mut room = vec![0u16; PATH_ROOM];
    // SAFETY: Windows schrijft hooguit zoveel als er past.
    let len = unsafe { GetFinalPathNameByHandleW(file.0, &mut room, VOLUME_NAME_NT) } as usize;
    len > 0 && room.get(..len).is_some_and(|found| String::from_utf16_lossy(found).eq_ignore_ascii_case(running))
}

pub fn now() -> u64 {
    // SAFETY: vraagt alleen de klok.
    number(unsafe { GetSystemTimePreciseAsFileTime() })
}

fn number(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// Een programma dat pas na het bellen startte, kan niet de beller zijn: het kreeg diens nummer.
/// Zo kan niemand bellen, stoppen, en het echte T8-Lan op zijn plek laten starten.
fn was_there(started: u64, connected: u64) -> bool {
    started <= connected
}

/// Alles over de beller, of `None` als Windows iets niet zegt of het niet klopt.
pub fn visitor(pipe: HANDLE, process: &Process, connected: u64) -> Option<Visitor> {
    let mut called_from = 0;
    // SAFETY: een geldige plek.
    unsafe { GetNamedPipeClientSessionId(pipe, &mut called_from) }.ok()?;
    let runs_in = process.session()?;
    if called_from != runs_in || !was_there(process.started()?, connected) {
        return None;
    }
    let (program, user) = (process.path(PROCESS_NAME_WIN32)?, process.account()?);
    Some(Visitor {
        remote: protocol(runs_in)? != AT_THE_PC,
        at_screen: at_screen(runs_in, &user),
        signed: process.signed(&program),
        caller: Caller { program, user },
    })
}

/// Of deze sessie nu op het beeldscherm staat, en van deze gebruiker is. Een programma dat als
/// iemand anders is gestart hoort daar niet bij. Een hulpmiddel dat het beeldscherm zelf overneemt,
/// zoals TeamViewer, is hier niet te onderscheiden van iemand die achter de pc zit.
fn at_screen(session: u32, user: &str) -> bool {
    // SAFETY: vraagt alleen het nummer.
    let shown = unsafe { WTSGetActiveConsoleSessionId() };
    let owner = || Some(format!("{}\\{}", about(session, WTSDomainName)?, about(session, WTSUserName)?));
    session == shown && owner().is_some_and(|o| o.eq_ignore_ascii_case(user))
}

fn about(session: u32, what: WTS_INFO_CLASS) -> Option<String> {
    ask(session, what, |found, _| {
        // SAFETY: bij deze vragen geeft Windows tekst met een nul erachter.
        unsafe { found.to_string() }.ok()
    })
}

fn protocol(session: u32) -> Option<u16> {
    ask(session, WTSClientProtocolType, |found, bytes| {
        // SAFETY: bij deze vraag geeft Windows een getal van twee bytes; de lengte is nagekeken.
        (bytes as usize >= size_of::<u16>()).then(|| unsafe { *found.0 })
    })
}

fn ask<T>(session: u32, what: WTS_INFO_CLASS, read: impl FnOnce(PWSTR, u32) -> Option<T>) -> Option<T> {
    let (mut found, mut bytes) = (PWSTR::null(), 0);
    // SAFETY: twee geldige plekken; wat Windows geeft, geven we na het lezen terug.
    unsafe {
        WTSQuerySessionInformationW(None, session, what, &mut found, &mut bytes).ok()?;
        let answer = if found.is_null() { None } else { read(found, bytes) };
        WTSFreeMemory(found.0.cast());
        answer
    }
}

/// De sessie van Windows waarin een programma draait.
pub fn session_of(id: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: een geldige plek.
    unsafe { ProcessIdToSessionId(id, &mut session) }.ok()?;
    Some(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_started_later_is_not_the_caller() {
        assert!(was_there(5, 5) && was_there(4, 5));
        assert!(!was_there(6, 5));
        let me = Process::open(std::process::id()).unwrap();
        let started = me.started().unwrap();
        assert!(started > 0 && was_there(started, now()));
    }

    #[test]
    fn only_the_user_at_the_screen_counts() {
        let me = Process::open(std::process::id()).unwrap();
        let (user, session) = (me.account().unwrap(), me.session().unwrap());
        // Een programma dat als iemand anders is gestart, en een sessie die niet op het scherm staat.
        assert!(!at_screen(session, r"ander\iemand"));
        assert!(!at_screen(session + 1000, &user));
        // Alleen te proberen als deze proef zelf aan het scherm draait.
        let shown = session == unsafe { WTSGetActiveConsoleSessionId() };
        assert_eq!(at_screen(session, &user), shown, "{user}");
        assert!(!shown || protocol(session) == Some(AT_THE_PC));
    }

    #[test]
    fn the_file_that_runs_is_the_file_we_check() {
        let me = Process::open(std::process::id()).unwrap();
        let running = me.path(PROCESS_NAME_NATIVE).unwrap();
        let own = open_to_check(&me.path(PROCESS_NAME_WIN32).unwrap()).unwrap();
        let other = open_to_check(r"C:\Windows\System32\cmd.exe").unwrap();
        assert!(same_file(&running, &own), "{running}");
        assert!(!same_file(&running, &other));
    }
}
