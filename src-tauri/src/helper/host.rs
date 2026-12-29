//! Het programma `T8-Lan-hulp.exe` als dienst van Windows: starten, opruimen, de deur openhouden,
//! en stoppen na vijf minuten rust.

use super::journal::Disk;
use super::pipe::{self, Closed, Door};
use super::service::Service;
use super::watch::{self, Watch};
use super::wire::Silence;
use super::work::{Helper, Journal, System};
use super::{eventlog, job, journal, scm, system, SERVICE};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_SPECIFIC_ERROR, HANDLE, NO_ERROR, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW, SERVICE_ACCEPT_PRESHUTDOWN,
    SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_PRESHUTDOWN, SERVICE_CONTROL_STOP,
    SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STATUS_HANDLE,
    SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, SetEvent, TerminateProcess, WaitForSingleObject};

/// Zo lang zonder beller, dan stopt de dienst. Het venster start hem weer als het nodig is.
const REST: Duration = Duration::from_secs(5 * 60);
/// Zo lang proberen we het als een ander programma de naam van onze pipe gebruikt.
const TAKEN_LIMIT: Duration = Duration::from_secs(60);
/// Zo lang mogen opruimen bij de start en bij het stoppen duren voordat Windows ons vergeet.
const HINT_MS: u32 = 100_000;

/// Het hele programma. Zonder woord erachter is het de dienst zelf; de woorden zijn voor de installer
/// (`installer/installer-hooks.nsh`).
pub fn main() -> i32 {
    let done = match std::env::args().nth(1).as_deref() {
        None => serve(),
        Some("--install") => install(),
        // Voor het bijwerken: de dienst blijft staan, alleen het bestand komt vrij.
        Some("--stop") => scm::stop(SERVICE).map_err(|e| e.message()),
        Some("--remove") => scm::remove(SERVICE).map_err(|e| e.message()).and_then(|()| journal::remove()),
        Some(_) => Err("unknown option".into()),
    };
    if let Err(e) = &done {
        eprintln!("{e}");
    }
    i32::from(done.is_err())
}

/// Zet de dienst, of werk hem bij. Staat er van een vorige keer nog iets open, dan probeert hij het
/// meteen, en ook bij het opstarten van Windows. Lukt dat niet, dan staat de dienst er toch.
fn install() -> Result<(), String> {
    scm::install(SERVICE, &own_path()?)?;
    if journal::anything_open() {
        let _ = scm::at_boot(SERVICE, true).and_then(|()| scm::start(SERVICE));
    }
    Ok(())
}

/// Voor het verwijderen: laat de dienst terugzetten wat er openstaat, en stop hem. `false` als er iets
/// niet terug kon, bijvoorbeeld omdat de netwerkkaart los is.
pub fn put_back() -> bool {
    let _ = scm::stop(SERVICE);
    if journal::anything_open() {
        // Bij de start doet hij een nieuwe poging; stoppen wacht tot die klaar is.
        let _ = scm::start(SERVICE).and_then(|()| scm::stop(SERVICE));
    }
    !journal::anything_open()
}

fn own_path() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

fn serve() -> Result<(), String> {
    let mut name: Vec<u16> = SERVICE.encode_utf16().chain([0]).collect();
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_mut_ptr()), lpServiceProc: Some(started) },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: de tabel eindigt op een lege regel en leeft tot de dienst klaar is. Start iemand dit
    // programma met de hand, dan komt hier meteen een fout uit.
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }.map_err(|e| e.message())
}

/// Waar we aan Windows melden hoe het met de dienst staat.
struct Reports {
    status: SERVICE_STATUS_HANDLE,
}

// SAFETY: een nummer van Windows dat elke draad mag gebruiken.
unsafe impl Send for Reports {}
unsafe impl Sync for Reports {}

static REPORTS: OnceLock<Reports> = OnceLock::new();
static STOP: OnceLock<Stop> = OnceLock::new();

/// Het sein om te stoppen. Blijft staan zodra het gegeven is.
#[derive(Clone, Copy)]
pub struct Stop(HANDLE);

// SAFETY: als bij `Reports`.
unsafe impl Send for Stop {}
unsafe impl Sync for Stop {}

impl Stop {
    /// Blijft open tot het programma eindigt.
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: zonder naam, dus niemand anders kan erbij.
        unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map(Self)
    }

    pub fn signal(self) -> HANDLE {
        self.0
    }

    fn given(self) -> bool {
        // SAFETY: het sein blijft altijd open.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }

    pub fn now(self) {
        // SAFETY: het sein blijft altijd open.
        let _ = unsafe { SetEvent(self.0) };
    }
}

fn report(state: SERVICE_STATUS_CURRENT_STATE, failed: bool) {
    let Some(reports) = REPORTS.get() else { return };
    let waiting = state == SERVICE_START_PENDING || state == SERVICE_STOP_PENDING;
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PRESHUTDOWN } else { 0 },
        dwWin32ExitCode: if failed { ERROR_SERVICE_SPECIFIC_ERROR.0 } else { NO_ERROR.0 },
        dwServiceSpecificExitCode: failed.into(),
        dwCheckPoint: 0,
        dwWaitHint: if waiting { HINT_MS } else { 0 },
    };
    // SAFETY: `status` leeft tot na de aanroep.
    let _ = unsafe { SetServiceStatus(reports.status, &status) };
}

unsafe extern "system" fn control(code: u32, _: u32, _: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_PRESHUTDOWN => {
            report(SERVICE_STOP_PENDING, false);
            if let Some(stop) = STOP.get() {
                stop.now();
            }
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

unsafe extern "system" fn started(_: u32, _: *mut PWSTR) {
    let done = begin();
    if let Err(e) = &done {
        eventlog::trouble(e);
    }
    report(SERVICE_STOPPED, done.is_err());
}

fn begin() -> Result<(), String> {
    let windows = |e: windows::core::Error| e.message();
    let stop = *STOP.get_or_init(|| Stop::new().unwrap_or(Stop(HANDLE::default())));
    if stop.0.is_invalid() {
        return Err("no stop signal".into());
    }
    // SAFETY: `control` blijft altijd bestaan en krijgt niets mee.
    let status = unsafe { RegisterServiceCtrlHandlerExW(&HSTRING::from(SERVICE), Some(control), None) }.map_err(windows)?;
    REPORTS.get_or_init(|| Reports { status });
    report(SERVICE_START_PENDING, false);

    job::children_end_with_us().map_err(windows)?;
    let window = own_path()?.with_file_name("T8-Lan.exe").to_string_lossy().into_owned();
    let helper = Helper::new(system::Windows::default(), Disk::of_service()?);
    // De bewaker loopt al voor de eerste opruiming: ook die kan blijven hangen.
    let watch = Arc::new(Watch::default());
    watch::guard(Arc::clone(&watch), watch::LIMIT, give_up);
    let mut service = Service::start(helper, window.clone(), watch);
    // De opruiming is geweest. Hoort er geen T8-Lan meer bij ons, dan zijn we een overblijfsel.
    if left_behind(Path::new(&window), journal::anything_open()) {
        return leave();
    }

    // Pas nu de deur maken: eerder zou iemand al binnen kunnen zijn terwijl we nog opruimen, en dan
    // klopt het tijdstip niet waarmee we nakijken wie er belde.
    report(SERVICE_RUNNING, false);
    let mut door = claim(pipe::NAME, stop, TAKEN_LIMIT, eventlog::trouble)?;
    keep_open(&mut door, &mut service, REST);
    report(SERVICE_STOP_PENDING, false);
    Ok(())
}

/// Is T8-Lan zelf weg? Dat gebeurt als 0.6.3 over een nieuwere versie is gezet en daarna is verwijderd:
/// 0.6.3 kent de dienst niet. Moet er nog iets terug, dan blijven we tot dat gelukt is.
fn left_behind(window: &Path, open: bool) -> bool {
    !open && matches!(window.try_exists(), Ok(false))
}

/// Haal de dienst en zijn lijst weg. Zijn eigen bestand is nu in gebruik; Windows wist dat, en de map
/// als die leeg is, bij de volgende start. Eerst een andere naam: anders wist Windows dan het nieuwe
/// bestand als iemand T8-Lan intussen opnieuw installeert.
fn leave() -> Result<(), String> {
    eventlog::trouble("T8-Lan is no longer installed; the service removes itself");
    scm::remove_self(SERVICE).map_err(|e| e.message())?;
    let program = own_path()?;
    let old = program.with_extension("oud");
    if std::fs::rename(&program, &old).is_ok() {
        for path in [Some(old.as_path()), old.parent()].into_iter().flatten() {
            // SAFETY: de tekst leeft tot na de aanroep.
            let _ = unsafe { MoveFileExW(&HSTRING::from(path), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
        }
    }
    journal::remove()
}

/// Maak de deur. Gebruikt een ander programma de naam, dan doen we niet mee: melden, en een tijdje
/// blijven proberen of hij weggaat.
fn claim(name: &str, stop: Stop, limit: Duration, tell: impl Fn(&str)) -> Result<Door, String> {
    let start = Instant::now();
    let mut told = false;
    loop {
        match Door::open(name) {
            Ok(mut door) => {
                door.stop_on(stop.signal());
                return Ok(door);
            }
            Err(Closed::Windows(e)) => return Err(e),
            Err(Closed::Taken) if stop.given() || start.elapsed() >= limit => {
                return Err("another program still uses the name of our pipe; stopped".into());
            }
            Err(Closed::Taken) if !told => {
                tell("another program uses the name of our pipe; trying again");
                told = true;
            }
            Err(Closed::Taken) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Een beller tegelijk, tot het lang genoeg stil is of Windows zegt dat we moeten stoppen.
fn keep_open<S: System, J: Journal>(door: &mut Door, service: &mut Service<S, J>, rest: Duration) {
    while !door.must_stop() {
        match door.wait(Some(rest)) {
            Ok(mut call) => service.serve(&mut call),
            Err(Silence::TooLong) => return,
            // De beller was alweer weg. Even wachten, zodat een storing hier geen volle kern kost.
            Err(Silence::Gone) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Een opdracht hangt. Geen nette afsluiting, want die kan ook blijven hangen. Windows ziet een
/// harde stop en start de dienst opnieuw; die zet terug wat er openstaat.
fn give_up() {
    eventlog::trouble("a command did not finish in time; the service restarts");
    // SAFETY: dit programma eindigt hier.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 1) };
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
