//! Autostart via de Windows Taakplanner.
//!
//! Waarom geen Run-registersleutel: T8-Lan vereist admin (manifest `requireAdministrator`)
//! en Windows start zulke programma's stilletjes NIET vanuit de Run-sleutel. Een taak met
//! "hoogste rechten" bij aanmelden werkt wel, zonder UAC-prompt.
//!
//! Waarom een XML-definitie i.p.v. `schtasks /Create /SC ONLOGON`: de standaardinstellingen
//! van `schtasks /Create` zijn ongeschikt voor een tray-app die altijd moet draaien:
//! "niet starten op accu", "stoppen bij overgang naar accu" en "taak na 72 uur beëindigen".
//! Dat verklaart waarom T8-Lan op laptops na een herstart (of na drie dagen) weg was.
//! De XML hieronder zet die beperkingen expliciet uit.
//!
//! De app is de enige eigenaar van de taak: bij elke start (release-build) wordt hij
//! opnieuw geregistreerd zodat het pad naar de exe en de instellingen altijd kloppen. De
//! installer roept `T8-Lan.exe --register-autostart` aan zodat de taak ook bestaat als de
//! gebruiker de app na installatie niet direct opent.

use crate::network::netsh;
use std::path::{Path, PathBuf};
use windows::core::GUID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

const TASK_NAME: &str = "T8-Lan";
/// Tijdelijk bestand naast de exe, zie `register`.
const XML_FILE: &str = "autostart-taak.xml";

/// Zet autostart aan of uit. Idempotent.
pub fn apply(enabled: bool) -> Result<(), String> {
    if enabled {
        register()
    } else {
        unregister()
    }
}

/// `true` als de taak bestaat.
pub fn is_registered() -> bool {
    schtasks(&["/Query", "/TN", TASK_NAME]).is_ok()
}

fn register() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(crate::text::unexpected)?;
    // De taak start de exe als beheerder. Buiten Program Files kan elk gewoon programma de exe
    // vervangen, en zou het zo zelf beheerder worden.
    let protected = [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86];
    if !protected.iter().filter_map(known_folder).any(|dir| is_inside(&exe, &dir)) {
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

fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: Windows geeft een tekst met nul aan het eind, die we na het kopiëren vrijgeven.
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.as_ptr() as *const _));
        path
    }
}

/// Windows kijkt niet naar hoofdletters, `Path::starts_with` wel.
fn is_inside(exe: &Path, dir: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(exe).starts_with(lower(dir))
}

fn unregister() -> Result<(), String> {
    // Een niet-bestaande taak is geen fout: het doel (geen autostart) is dan al bereikt.
    if !is_registered() {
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

fn task_xml(exe: &PathBuf, user: &str) -> String {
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
    std::fs::write(path, bytes).map_err(|e| say!(
        "Starten met Windows instellen lukte niet. Probeer het opnieuw. ({e})",
        "Could not set up starting with Windows. Try again. ({e})"
    ))
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    netsh::output("schtasks.exe", args).map(|_| ()).map_err(|e| say!(
        "Starten met Windows instellen lukte niet. Probeer het opnieuw. ({e})",
        "Could not set up starting with Windows. Try again. ({e})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_contains_exe_user_and_no_battery_limits() {
        let xml = task_xml(&PathBuf::from(r"C:\Program Files\T8-Lan\T8-Lan.exe"), r"PC\bert");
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
    fn only_program_files_counts_as_inside() {
        let dir = known_folder(&FOLDERID_ProgramFiles).expect("Program Files");
        let exe = PathBuf::from(dir.join(r"T8-Lan\T8-Lan.exe").to_string_lossy().to_uppercase());
        assert!(is_inside(&exe, &dir));
        assert!(!is_inside(Path::new(r"D:\Tools\T8-Lan.exe"), &dir));
        assert!(!is_inside(Path::new(r"C:\Program Files Kwaad\T8-Lan.exe"), Path::new(r"C:\Program Files")));
    }

    #[test]
    fn xml_escapes_special_chars() {
        let xml = task_xml(&PathBuf::from(r"C:\A&B\T8-Lan.exe"), "x<y");
        assert!(xml.contains(r"C:\A&amp;B\T8-Lan.exe"));
        assert!(xml.contains("x&lt;y"));
    }
}
