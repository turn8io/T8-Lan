//! Gedeelde wrapper rond het `netsh`-commando voor IPv4-configuratie (adres + DNS), en de
//! generieke runner eronder voor andere systeemtools (PowerShell, `ipconfig`, `schtasks`).
//! Draait zonder consolevenster, met een tijdslimiet, en normaliseert de foutmelding.
//!
//! T8-Lan draait als beheerder. Daarom starten we elk programma met het volle pad onder
//! System32: op naam zou Windows eerst in de map van T8-Lan zelf zoeken.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Ruim boven wat netsh of PowerShell nodig heeft; een opdracht die hangt mag het venster
/// of het afsluiten niet vasthouden.
const TIME_LIMIT: Duration = Duration::from_secs(30);
const POWERSHELL_DIR: &str = r"WindowsPowerShell\v1.0";

/// Voer `netsh` uit met de gegeven argumenten. `Ok(())` bij exitcode 0, anders een
/// foutmelding met de eerste niet-lege regel uit stderr/stdout.
pub fn run(args: &[&str]) -> Result<(), String> {
    output("netsh.exe", args).map(|_| ())
}

/// Voer een PowerShell-opdracht uit. Alleen met de modules van Windows zelf: standaard zoekt
/// PowerShell ook in de map Documenten, waar elk gewoon programma iets kan neerzetten.
pub fn powershell(script: &str) -> Result<(), String> {
    let dir = system32()?.join(POWERSHELL_DIR);
    let mut command = Command::new(dir.join("powershell.exe"));
    command
        .env("PSModulePath", dir.join("Modules"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    finish("powershell", command).map(|_| ())
}

/// Voer een programma uit System32 uit en geef bij exitcode 0 zijn stdout terug.
pub fn output(program: &str, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(system32()?.join(program));
    command.args(args);
    finish(program, command)
}

/// Start een programma uit System32 en wacht hooguit `timeout`. Loopt het langer, dan wordt
/// het afgebroken en is het resultaat `Ok(false)`; `Ok(true)` bij exitcode 0.
pub fn run_with_timeout(program: &str, args: &[&str], timeout: Duration) -> Result<bool, String> {
    let mut child = Command::new(system32()?.join(program))
        .creation_flags(CREATE_NO_WINDOW)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| say!(
            "Windows kan {program} niet starten: {e}",
            "Windows cannot start {program}: {e}"
        ))?;
    Ok(wait(&mut child, timeout).is_some_and(|status| status.success()))
}

/// De systeemmap van Windows zelf, niet uit een omgevingsvariabele die een ander kan zetten.
fn system32() -> Result<PathBuf, String> {
    let mut buf = [0u16; 260];
    // SAFETY: Windows schrijft hooguit de lengte van `buf`.
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    match buf.get(..len) {
        Some(dir) if len > 0 => Ok(PathBuf::from(String::from_utf16_lossy(dir))),
        _ => Err(crate::text::unexpected("System32")),
    }
}

fn finish(program: &str, mut command: Command) -> Result<String, String> {
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| say!(
            "Windows kan {program} niet starten: {e}",
            "Windows cannot start {program}: {e}"
        ))?;
    // Meelezen terwijl hij draait, anders blijft een programma met veel uitvoer hangen.
    let stdout = read_all(child.stdout.take());
    let stderr = read_all(child.stderr.take());
    let status = wait(&mut child, TIME_LIMIT).ok_or_else(|| say!(
        "Windows gaf geen antwoord op {program}",
        "Windows gave no answer to {program}"
    ))?;
    let text = |t: std::thread::JoinHandle<Vec<u8>>| {
        String::from_utf8_lossy(&t.join().unwrap_or_default()).trim().to_string()
    };
    let (stdout, stderr) = (text(stdout), text(stderr));
    if status.success() {
        return Ok(stdout);
    }
    let msg = if stderr.is_empty() { stdout } else { stderr };
    let msg = if msg.is_empty() { format!("{program}, {:?}", status.code()) } else { msg };
    Err(say!(
        "Windows meldt: {msg}",
        "Windows says: {msg}"
    ))
}

fn read_all(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    })
}

/// Wacht op het einde; na `timeout` wordt het programma afgebroken en is het `None`.
fn wait(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_start_from_system32_and_report_errors() {
        assert!(system32().unwrap().join("netsh.exe").is_file());
        assert!(output("hostname.exe", &[]).is_ok_and(|name| !name.is_empty()));
        assert!(output("bestaat-niet.exe", &[]).is_err());
        assert!(powershell("exit 3").unwrap_err().contains('3'));
    }

    #[test]
    fn hanging_program_is_stopped() {
        let started = Instant::now();
        let args = ["-n", "20", "127.0.0.1"];
        assert_eq!(run_with_timeout("ping.exe", &args, Duration::from_millis(300)), Ok(false));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
