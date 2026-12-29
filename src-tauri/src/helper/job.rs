//! Hulpprogramma's zoals netsh stoppen samen met het hulpdeel. Anders wijzigt een achtergebleven
//! netsh de kaart nog nadat de nieuwe start alles heeft teruggezet.

use windows::core::PCWSTR;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// Geldt voor alles wat dit programma hierna start. We houden de verwijzing bewust open: Windows
/// sluit hem als dit programma eindigt, hoe dan ook, en stopt dan de rest.
pub fn children_end_with_us() -> windows::core::Result<()> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size = size_of_val(&limits) as u32;
    // SAFETY: `limits` hoort bij deze soort informatie en leeft tot na de aanroep.
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null())?;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
        AssignProcessToJobObject(job, GetCurrentProcess())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::process::{Command, Stdio};
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    use crate::helper::wire::Held;

    const HELPER: &str = "T8_LAN_PROEF_JOB";

    /// Het hulpdeel wordt hard gestopt terwijl zijn hulpprogramma nog loopt.
    #[test]
    fn a_tool_does_not_outlive_us() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "helper::job::tests::a_helper_with_a_tool", "--ignored", "--nocapture"])
            .env(HELPER, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = child.stderr.take().unwrap();
        let tool = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            .find_map(|l| l.split_once("PROGRAMMA ").and_then(|(_, id)| id.trim().parse::<u32>().ok()));
        // SAFETY: gewone aanroep; `Held` sluit hem.
        let tool = tool.and_then(|id| unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, id) }.ok()).map(Held);
        let _ = child.kill();
        let ended = child.wait();
        // Zegt waarom: in de wedloop van 28-12 01:35 faalde dit alleen toen de pc geen geheugen meer had.
        let tool = tool.unwrap_or_else(|| {
            let mut why = String::new();
            let _ = said.read_to_string(&mut why);
            panic!("het hulpprogramma startte niet (kind: {ended:?}): {}", why.trim())
        });
        assert_eq!(unsafe { WaitForSingleObject(tool.0, 5000) }, WAIT_OBJECT_0, "liep door");
    }

    /// Geen proef op zichzelf: dit is het programma van de proef hierboven.
    #[test]
    #[ignore]
    fn a_helper_with_a_tool() {
        if std::env::var(HELPER).is_err() {
            return;
        }
        children_end_with_us().unwrap();
        // Alleen naar deze pc zelf; duurt lang genoeg en stopt anders vanzelf.
        let ping = format!(r"{}\System32\ping.exe", std::env::var("SystemRoot").unwrap());
        let mut tool = Command::new(ping).args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        println!("\nPROGRAMMA {}", tool.id());
        let _ = tool.wait();
    }
}
