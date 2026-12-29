//! De dienst volgens Windows: zetten, weghalen, starten, en kijken welk programma het is.

use super::eventlog;
use crate::recovery::rights::Rights;
use crate::util::in_program_files;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{w, Error, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_CANNOT_ACCEPT_CTRL, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_EXISTS,
    ERROR_SERVICE_NOT_ACTIVE, ERROR_TIMEOUT,
};
use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
use windows::Win32::Storage::FileSystem::DELETE;
use windows::Win32::System::Services::*;

use super::wire::is;

/// Wie wat met de dienst mag. Windows zelf (SY) start, stopt en wijzigt wanneer hij start;
/// beheerders (BA) alles; wie op deze pc is aangemeld (IU) mag hem starten en bekijken, niet stoppen.
const RIGHTS: PCWSTR =
    w!("D:P(A;;CCDCLCSWRPWPLORC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCRPLORC;;;IU)");
/// Het enige extra recht dat de dienst houdt; al het andere van het systeemaccount valt weg, ook
/// voor netsh en PowerShell. Eindigt op twee nullen: het is een lijst.
const PRIVILEGES: PCWSTR = w!("SeChangeNotifyPrivilege\0");
/// Na een harde stop twee keer opnieuw, daarna niet meer; na een dag telt Windows opnieuw.
const RESTARTS_MS: [Option<u32>; 3] = [Some(1000), Some(10_000), None];
const RESET_SECONDS: u32 = 24 * 60 * 60;
/// Ruim boven de klok op een opdracht: stoppen zet eerst alles terug.
const STOP_LIMIT: Duration = Duration::from_secs(120);

struct Open(SC_HANDLE);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: van ons, en hierna niet meer gebruikt.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

fn manager(access: u32) -> Result<Open> {
    // SAFETY: gewone aanroep; `Open` ruimt hem op.
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access) }.map(Open)
}

fn open(service: &str, access: u32) -> Result<Open> {
    let all = manager(SC_MANAGER_CONNECT)?;
    // SAFETY: als hierboven.
    unsafe { OpenServiceW(all.0, &HSTRING::from(service), access) }.map(Open)
}

fn status(service: &Open) -> Result<SERVICE_STATUS_PROCESS> {
    let mut status = SERVICE_STATUS_PROCESS::default();
    let mut needed = 0;
    // SAFETY: de bytes zijn precies die van `status`, dat uit losse getallen bestaat.
    unsafe {
        let room = std::slice::from_raw_parts_mut((&raw mut status).cast::<u8>(), size_of::<SERVICE_STATUS_PROCESS>());
        QueryServiceStatusEx(service.0, SC_STATUS_PROCESS_INFO, Some(room), &mut needed)?;
    }
    Ok(status)
}

/// Het nummer van een draaiende dienst, van Windows zelf. Een dienst zetten kan alleen een
/// beheerder, dus een nagemaakt hulpdeel heeft dit nummer niet.
pub fn running(service: &str) -> Option<u32> {
    let status = status(&open(service, SERVICE_QUERY_STATUS).ok()?).ok()?;
    (status.dwCurrentState == SERVICE_RUNNING && status.dwProcessId != 0).then_some(status.dwProcessId)
}

/// Is dit de dienst van dit programma, en mag hij starten? Een dienst zetten kan alleen beheer, en
/// alleen vanuit Program Files.
pub fn usable(service: &str, program: &Path) -> bool {
    // Zoveel kan een dienst hooguit zeggen; in stukken van acht bytes, want er staan verwijzingen in.
    let mut room = [0u64; 1024];
    let config = room.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    let mut needed = 0;
    let Ok(service) = open(service, SERVICE_QUERY_CONFIG) else { return false };
    // SAFETY: Windows schrijft hooguit zoveel als er past; daarna wijst de tekst in `room`.
    unsafe {
        QueryServiceConfigW(service.0, Some(config), size_of_val(&room) as u32, &mut needed).is_ok()
            && (*config).dwStartType != SERVICE_DISABLED
            && (*config).lpBinaryPathName.to_string().is_ok_and(|text| starts(&text, program))
    }
}

/// Of dit precies de opdracht is waarmee wij de dienst zetten.
fn starts(command: &str, program: &Path) -> bool {
    command.eq_ignore_ascii_case(&command_line(program))
}

/// Al bezig is ook goed.
pub fn start(service: &str) -> Result<()> {
    let service = open(service, SERVICE_START)?;
    // SAFETY: gewone aanroep zonder extra woorden.
    unsafe { StartServiceW(service.0, None) }.or_else(|e| if is(&e, ERROR_SERVICE_ALREADY_RUNNING) { Ok(()) } else { Err(e) })
}

/// Laat Windows de dienst bij het opstarten starten, of alleen als iemand hem nodig heeft.
pub fn at_boot(service: &str, on: bool) -> Result<()> {
    let service = open(service, SERVICE_CHANGE_CONFIG)?;
    configure(&service, if on { SERVICE_AUTO_START } else { SERVICE_DEMAND_START }, PCWSTR::null())
}

fn configure(service: &Open, start: SERVICE_START_TYPE, command: PCWSTR) -> Result<()> {
    let none = PCWSTR::null();
    // SAFETY: `command` is leeg of eindigt op een nul; de rest laat Windows zoals het was.
    unsafe {
        ChangeServiceConfigW(
            service.0, ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE), start, SERVICE_ERROR(SERVICE_NO_CHANGE), command, none,
            None, none, none, none, none,
        )
    }
}

/// Zet de dienst, of werk hem bij. Alleen vanuit Program Files: uit een map waar iedereen kan
/// schrijven zou elk programma zich als systeem kunnen laten starten.
pub fn install(service: &str, program: &Path) -> std::result::Result<(), String> {
    if !in_program_files(program) {
        return Err(format!("{} is not in Program Files", program.display()));
    }
    put(service, program).map_err(|e| e.message())
}

fn put(service: &str, program: &Path) -> Result<()> {
    let all = manager(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
    let name = HSTRING::from(service);
    let command = HSTRING::from(command_line(program));
    let none = PCWSTR::null();
    // SAFETY: alle teksten eindigen op een nul en leven tot na de aanroep.
    let made = unsafe {
        CreateServiceW(
            all.0, &name, w!("T8-Lan hulpdeel"), SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START,
            SERVICE_ERROR_NORMAL, &command, none, None, none, none, none,
        )
    };
    let (one, new) = match made {
        Ok(one) => (Open(one), true),
        Err(e) if is(&e, ERROR_SERVICE_EXISTS) => (open(service, SERVICE_ALL_ACCESS)?, false),
        Err(e) => return Err(e),
    };
    let done = settle(&one, &command);
    // Half gezet is erger dan niet: dan draait hij met te veel rechten of blijft hij na een stop weg.
    if done.is_err() && new {
        // SAFETY: gewone aanroep.
        let _ = unsafe { DeleteService(one.0) };
    }
    done
}

fn settle(service: &Open, command: &HSTRING) -> Result<()> {
    // Bij het bijwerken blijft staan of hij bij het opstarten start: er kan iets openstaan.
    configure(service, SERVICE_START_TYPE(SERVICE_NO_CHANGE), PCWSTR(command.as_ptr()))?;
    let mut actions = RESTARTS_MS.map(|wait| SC_ACTION {
        Type: if wait.is_some() { SC_ACTION_RESTART } else { SC_ACTION_NONE },
        Delay: wait.unwrap_or(0),
    });
    let failure = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: RESET_SECONDS,
        cActions: actions.len() as u32,
        lpsaActions: actions.as_mut_ptr(),
        ..Default::default()
    };
    // Windows leest deze lijst alleen; het type vraagt toch om een schrijfbare plek.
    let privileges = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(PRIVILEGES.0.cast_mut()) };
    let rights = Rights::new(RIGHTS).map_err(|_| Error::from_thread())?;
    // SAFETY: elk blok hoort bij zijn nummer en leeft tot na de aanroep.
    unsafe {
        ChangeServiceConfig2W(service.0, SERVICE_CONFIG_FAILURE_ACTIONS, Some((&raw const failure).cast()))?;
        ChangeServiceConfig2W(service.0, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, Some((&raw const privileges).cast()))?;
        let list = PSECURITY_DESCRIPTOR(rights.attributes().lpSecurityDescriptor);
        SetServiceObjectSecurity(service.0, DACL_SECURITY_INFORMATION, list)?;
    }
    eventlog::register()
}

/// Stop de dienst en wacht tot hij alles heeft teruggezet. Was hij er niet, dan is het ook goed.
pub fn stop(service: &str) -> Result<()> {
    if_there(open(service, SERVICE_STOP))?.map_or(Ok(()), |one| halt(&one))
}

/// Stop de dienst en haal hem weg. Was hij er niet, dan is het ook goed.
pub fn remove(service: &str) -> Result<()> {
    let Some(one) = if_there(open(service, SERVICE_STOP | DELETE.0))? else { return Ok(()) };
    halt(&one)?;
    delete(&one)
}

/// De dienst haalt zichzelf weg. Windows doet dat echt zodra hij stopt.
pub fn remove_self(service: &str) -> Result<()> {
    delete(&open(service, DELETE.0)?)
}

fn delete(service: &Open) -> Result<()> {
    // SAFETY: gewone aanroep.
    unsafe { DeleteService(service.0) }?;
    let _ = eventlog::unregister();
    Ok(())
}

fn if_there(one: Result<Open>) -> Result<Option<Open>> {
    match one {
        Err(e) if is(&e, ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
        one => one.map(Some),
    }
}

/// Blijft vragen tot Windows zegt dat hij stilstaat: een dienst die net start of al aan het stoppen
/// is, neemt de vraag nog niet aan.
fn halt(service: &Open) -> Result<()> {
    let start = Instant::now();
    loop {
        let mut last = SERVICE_STATUS::default();
        // SAFETY: `last` is een geldige plek.
        match unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut last) } {
            Err(e) if is(&e, ERROR_SERVICE_NOT_ACTIVE) => return Ok(()),
            Err(e) if !is(&e, ERROR_SERVICE_CANNOT_ACCEPT_CTRL) => return Err(e),
            _ if start.elapsed() > STOP_LIMIT => return Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult())),
            _ => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Tussen aanhalingstekens: anders probeert Windows bij een spatie eerst `C:\Program.exe`.
fn command_line(program: &Path) -> String {
    format!("\"{}\"", program.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

    #[test]
    fn windows_tells_which_program_is_the_service() {
        // RpcSs draait op elke Windows.
        assert!(running("RpcSs").is_some_and(|id| id != std::process::id()));
        assert_eq!(running("T8-Lan-bestaat-niet"), None);
        // Zonder dienst, of met een dienst van een ander programma, doet T8-Lan het zelf.
        assert!(!usable("T8-Lan-bestaat-niet", Path::new("x")) && !usable("RpcSs", Path::new("x")));
    }

    #[test]
    fn a_service_belongs_to_one_program() {
        let ours = Path::new(r"C:\Program Files\T8-Lan\T8-Lan-hulp.exe");
        assert!(starts(r#""C:\Program Files\T8-Lan\T8-Lan-hulp.exe""#, ours));
        assert!(starts(r#""c:\program files\t8-lan\t8-lan-hulp.exe""#, ours));
        for other in [r"C:\Program Files\T8-Lan\T8-Lan-hulp.exe", r#""D:\T8-Lan-hulp.exe""#, r#""C:\Program Files\T8-Lan\T8-Lan-hulp.exe" x"#, ""] {
            assert!(!starts(other, ours), "{other}");
        }
    }

    #[test]
    fn a_service_that_is_not_there_is_a_plain_answer() {
        let absent = |r: Result<()>| r.is_err_and(|e| is(&e, ERROR_SERVICE_DOES_NOT_EXIST));
        assert!(absent(start("T8-Lan-bestaat-niet")) && absent(at_boot("T8-Lan-bestaat-niet", true)));
        assert!(absent(remove_self("T8-Lan-bestaat-niet")));
        assert!(stop("T8-Lan-bestaat-niet").is_ok() && remove("T8-Lan-bestaat-niet").is_ok());
    }

    /// Nooit een dienst uit een map waar een gewoon programma kan schrijven; welke mappen dat zijn,
    /// beproeft `util::tests::only_program_files_counts`.
    #[test]
    fn only_from_program_files() {
        assert!(install("T8-Lan-proef", &std::env::current_exe().unwrap()).is_err());
        assert_eq!(command_line(Path::new(r"C:\Program Files\T8-Lan\a.exe")), r#""C:\Program Files\T8-Lan\a.exe""#);
    }

    /// Een gewone gebruiker mag starten en kijken; stoppen, wijzigen en weghalen is voor beheer.
    #[test]
    fn a_user_may_start_and_nothing_more() {
        let text = unsafe { RIGHTS.to_string() }.unwrap();
        let user = text.split('(').find(|rule| rule.ends_with(";;;IU)")).unwrap();
        let rights: Vec<&str> = user.split(';').nth(2).unwrap().as_bytes().chunks(2).map(|c| std::str::from_utf8(c).unwrap()).collect();
        assert_eq!(rights, ["CC", "LC", "RP", "LO", "RC"]);
        assert_eq!(text.matches('(').count(), 3);
        assert!(Rights::new(RIGHTS).is_ok());
        // Na een grens houdt het opnieuw starten op.
        assert_eq!(RESTARTS_MS.last(), Some(&None));
        // Een dienst van Windows zelf: ook die mag een gewoon programma niet omzetten.
        if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
            assert!(open("RpcSs", SERVICE_CHANGE_CONFIG).is_err_and(|e| is(&e, ERROR_ACCESS_DENIED)));
        }
    }
}
