//! Starten met Windows, op een van twee manieren.
//!
//! - **Met de dienst** (`helper/`) heeft T8-Lan genoeg aan een gewone gebruiker, en dan volstaat een
//!   regel in de Run-sleutel van die gebruiker.
//! - **Zonder de dienst** moet T8-Lan als beheerder starten. Vanuit de Run-sleutel zou Windows dat
//!   bij elke aanmelding vragen. Een taak met "hoogste rechten" start zonder die vraag.
//!
//! Er staat er altijd maar een: met allebei start T8-Lan twee keer.
//!
//! Waarom een XML-definitie i.p.v. `schtasks /Create /SC ONLOGON`: de standaardinstellingen
//! van `schtasks /Create` zijn ongeschikt voor een tray-app die altijd moet draaien:
//! "niet starten op accu", "stoppen bij overgang naar accu" en "taak na 72 uur beëindigen".
//! Dat verklaart waarom T8-Lan op laptops na een herstart (of na drie dagen) weg was.
//! De XML hieronder zet die beperkingen expliciet uit.
//!
//! De app is de enige eigenaar van beide: bij elke start (release-build) wordt het
//! opnieuw geregistreerd zodat het pad naar de exe en de instellingen altijd kloppen. De
//! installer roept `T8-Lan.exe --register-autostart` aan zodat het ook bestaat als de
//! gebruiker de app na installatie niet direct opent.

use crate::network::netsh;
use crate::helper;
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

const TASK_NAME: &str = "T8-Lan";
/// Tijdelijk bestand naast de exe, zie `register`.
const XML_FILE: &str = "autostart-taak.xml";

/// Zet autostart aan of uit. Idempotent.
pub fn apply(enabled: bool) -> Result<(), String> {
    let run = RUN.remove();
    if !enabled {
        return unregister().and(run);
    }
    if !helper::available() {
        return register();
    }
    // Een taak van voor de dienst kan alleen een beheerder weghalen. Lukt dat nu niet, dan start die
    // taak T8-Lan straks als beheerder, en die ruimt hem op.
    if unregister().is_err() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(crate::text::unexpected)?;
    RUN.write(&exe)
}

/// `true` als T8-Lan met Windows start.
pub fn is_registered() -> bool {
    RUN.exists() || has_task()
}

fn has_task() -> bool {
    schtasks(&["/Query", "/TN", TASK_NAME]).is_ok()
}

/// Een regel in de Run-sleutel van de gebruiker. In de proeven een andere sleutel.
struct RunLine {
    key: PCWSTR,
}

const RUN: RunLine = RunLine { key: w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run") };
const RUN_VALUE: PCWSTR = w!("T8-Lan");

impl RunLine {
    /// Tussen aanhalingstekens, anders zoekt Windows bij `C:\Program Files` eerst naar `C:\Program`.
    fn write(&self, exe: &Path) -> Result<(), String> {
        let command = HSTRING::from(format!("\"{}\"", exe.display()));
        // Met de afsluitende nul erbij; die staat achter elke HSTRING.
        let size = (command.len() as u32 + 1) * 2;
        let text = Some(command.as_ptr().cast());
        // SAFETY: alle teksten eindigen op een nul en leven tot na de aanroep.
        written(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, self.key, RUN_VALUE, REG_SZ.0, text, size) })
    }

    /// Er niet staan is geen fout.
    fn remove(&self) -> Result<(), String> {
        // SAFETY: gewone aanroep; alle teksten eindigen op een nul.
        let gone = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, self.key, RUN_VALUE) };
        if gone == ERROR_FILE_NOT_FOUND { Ok(()) } else { written(gone) }
    }

    fn exists(&self) -> bool {
        // SAFETY: alleen de vraag of het er staat; Windows schrijft niets terug.
        unsafe { RegGetValueW(HKEY_CURRENT_USER, self.key, RUN_VALUE, RRF_RT_REG_SZ, None, None, None) }.is_ok()
    }
}

fn written(code: WIN32_ERROR) -> Result<(), String> {
    code.ok().map_err(|e| failed(&e.message()))
}

fn register() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(crate::text::unexpected)?;
    // De taak start de exe als beheerder. Buiten Program Files kan elk gewoon programma de exe
    // vervangen, en zou het zo zelf beheerder worden.
    if !crate::util::in_program_files(&exe) {
        // Ook een taak van een oudere versie mag dan niet blijven staan.
        let _ = unregister();
        return Err(say!(
            "Starten met Windows kan alleen als T8-Lan in Program Files staat. Installeer T8-Lan met het installatieprogramma.",
            "Starting with Windows only works if T8-Lan is in Program Files. Install T8-Lan with the installer."
        ));
    }
    let xml = task_xml(&exe, &current_user());
    // Om dezelfde reden naast de exe en niet in %TEMP%: daar kan een ander de inhoud wisselen.
    let path = exe.with_file_name(XML_FILE);
    write_utf16(&path, &xml)?;
    let result = schtasks(&[
        "/Create",
        "/TN",
        TASK_NAME,
        "/XML",
        &path.to_string_lossy(),
        "/F",
    ]);
    let _ = std::fs::remove_file(&path);
    result
}

fn unregister() -> Result<(), String> {
    // Een niet-bestaande taak is geen fout: het doel (geen autostart) is dan al bereikt.
    if !has_task() {
        return Ok(());
    }
    schtasks(&["/Delete", "/TN", TASK_NAME, "/F"])
}

/// "DOMEIN\gebruiker" van het huidige proces. Dit is ook de gebruiker voor wie de taak
/// bij aanmelden afgaat (zelfde gedrag als `schtasks /Create` zonder `/RU`).
fn current_user() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
        _ => user,
    }
}

fn task_xml(exe: &Path, user: &str) -> String {
    let exe = xml_escape(&exe.to_string_lossy());
    let user = xml_escape(user);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Turn8</Author>
    <Description>Start T8-Lan in het systeemvak bij aanmelden.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
      <Delay>PT3S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>false</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <DisallowStartOnRemoteAppSession>false</DisallowStartOnRemoteAppSession>
    <UseUnifiedSchedulingEngine>true</UseUnifiedSchedulingEngine>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Taakplanner-XML is UTF-16 LE met BOM (het formaat dat `schtasks /Query /XML` zelf
/// uitvoert); zo accepteert `schtasks /Create /XML` het zonder gezeur.
fn write_utf16(path: &std::path::Path, text: &str) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(path, bytes).map_err(|e| failed(&e.to_string()))
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    netsh::output("schtasks.exe", args).map(|_| ()).map_err(|e| failed(&e.to_string()))
}

fn failed(reason: &str) -> String {
    say!(
        "Starten met Windows instellen lukte niet. Probeer het opnieuw. ({reason})",
        "Could not set up starting with Windows. Try again. ({reason})"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_contains_exe_user_and_no_battery_limits() {
        let xml = task_xml(Path::new(r"C:\Program Files\T8-Lan\T8-Lan.exe"), r"PC\bert");
        assert!(xml.contains(r"<Command>C:\Program Files\T8-Lan\T8-Lan.exe</Command>"));
        assert!(xml.contains(r"<UserId>PC\bert</UserId>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        // Anders start elk gewoon programma T8-Lan als beheerder, zonder vraag.
        assert!(xml.contains("<AllowStartOnDemand>false</AllowStartOnDemand>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
    }

    #[test]
    fn a_line_for_an_ordinary_user() {
        use windows::Win32::System::Registry::RegDeleteKeyW;
        let name = HSTRING::from(format!("Software\\T8-Lan-proef-{}", crate::util::pseudo_uuid()));
        let run = RunLine { key: PCWSTR(name.as_ptr()) };
        assert!(!run.exists());
        run.write(Path::new(r"C:\Program Files\T8-Lan\T8-Lan.exe")).unwrap();
        assert!(run.exists());
        let mut text = [0u16; 64];
        let mut size = size_of_val(&text) as u32;
        let into = Some(text.as_mut_ptr().cast());
        let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, run.key, RUN_VALUE, RRF_RT_REG_SZ, None, into, Some(&mut size)) };
        assert!(read.is_ok());
        let text = String::from_utf16_lossy(&text[..size as usize / 2]);
        assert_eq!(text.trim_end_matches('\0'), r#""C:\Program Files\T8-Lan\T8-Lan.exe""#);
        assert_eq!((run.remove(), run.exists()), (Ok(()), false));
        assert_eq!(run.remove(), Ok(()), "twee keer weghalen is geen fout");
        let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, run.key) };
    }

    #[test]
    fn xml_escapes_special_chars() {
        let xml = task_xml(Path::new(r"C:\A&B\T8-Lan.exe"), "x<y");
        assert!(xml.contains(r"C:\A&amp;B\T8-Lan.exe"));
        assert!(xml.contains("x&lt;y"));
    }
}
