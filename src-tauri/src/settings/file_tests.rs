//! Op een echt bestand in een eigen map.

use super::*;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::mpsc;

/// Ruimt de map op, ook als de proef zakt.
struct Own(PathBuf);

impl Own {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("t8-lan-proef-{}", crate::util::pseudo_uuid()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn path(&self) -> PathBuf {
        self.0.join("settings.json")
    }
    /// De bewaarde kapotte bestanden.
    fn broken(&self) -> Vec<Vec<u8>> {
        let files = fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().path());
        files.filter(|p| p.to_string_lossy().contains("kapot-")).map(|p| fs::read(p).unwrap()).collect()
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn save(path: &Path, subnet: &str) {
    update(path, |s| s.subnet = subnet.into()).unwrap();
}

#[test]
fn the_first_time_there_is_nothing_wrong() {
    let own = Own::new();
    assert_eq!(read(&own.path()).unwrap().1, State::New);
    save(&own.path(), "255.255.0.0");
    let (settings, state) = read(&own.path()).unwrap();
    assert_eq!((settings.subnet.as_str(), state), ("255.255.0.0", State::Whole));
    assert!(own.broken().is_empty());
}

/// Zo ziet een bestand eruit na stroomuitval of een kapotte schijf.
#[test]
fn a_broken_file_falls_back_to_the_previous_one() {
    for broken in [&b""[..], &[0; 900], b"{\"version\": 1, \"subnet\": \"255.2", &[0xff, 0xfe, 0x00]] {
        let own = Own::new();
        save(&own.path(), "255.255.0.0");
        save(&own.path(), "255.0.0.0");
        fs::write(own.path(), broken).unwrap();
        let (settings, state) = read(&own.path()).unwrap();
        assert_eq!((settings.subnet.as_str(), state), ("255.255.0.0", State::Previous));
        // De volgende wijziging bouwt daarop verder en bewaart het kapotte bestand.
        update(&own.path(), |s| s.autostart = false).unwrap();
        let (settings, state) = read(&own.path()).unwrap();
        assert_eq!((settings.subnet.as_str(), settings.autostart, state), ("255.255.0.0", false, State::Whole));
        assert_eq!(own.broken(), [broken.to_vec()]);
    }
}

/// Bijvoorbeeld een keuze die pas in een nieuwere versie bestaat.
#[test]
fn one_wrong_field_does_not_cost_the_rest() {
    let own = Own::new();
    let raw = br#"{"version": 1, "gateway_mode": "nieuw", "subnet": "255.255.0.0", "autostart": false, "onbekend": 3}"#;
    fs::write(own.path(), raw).unwrap();
    let (settings, state) = read(&own.path()).unwrap();
    assert_eq!((settings.subnet.as_str(), settings.autostart, state), ("255.255.0.0", false, State::Partly));
    save(&own.path(), "255.0.0.0");
    assert_eq!(own.broken(), [raw.to_vec()]);
}

/// Een virusscanner of back-up houdt het bestand even vast. Dat is niet hetzelfde als leeg.
#[test]
fn a_file_we_cannot_reach_is_never_overwritten() {
    let own = Own::new();
    save(&own.path(), "255.255.0.0");
    let held = File::options().read(true).share_mode(0).open(own.path()).unwrap();
    assert!(read(&own.path()).is_err());
    assert!(update(&own.path(), |s| s.autostart = false).is_err());
    drop(held);
    let settings = read(&own.path()).unwrap().0;
    assert_eq!((settings.subnet.as_str(), settings.autostart), ("255.255.0.0", true));
}

/// Een tweede T8-Lan heeft zijn eigen geheugen, dus alleen het slot op schijf houdt hem tegen.
#[test]
fn another_t8_lan_waits_until_we_are_done() {
    let own = Own::new();
    save(&own.path(), "255.255.0.0");
    let path = own.path();
    let ours = lock(&path, PATIENCE).unwrap();
    let (tell, done) = mpsc::channel();
    let other = std::thread::spawn({
        let path = path.clone();
        move || {
            update(&path, |s| s.autostart = false).unwrap();
            let _ = tell.send(());
        }
    });
    assert!(done.recv_timeout(Duration::from_millis(400)).is_err(), "de ander wachtte niet");
    let mut settings = read(&path).unwrap().0;
    settings.subnet = "255.0.0.0".into();
    write(&path, &settings, State::Whole).unwrap();
    drop(ours);
    other.join().unwrap();
    let settings = read(&path).unwrap().0;
    assert_eq!((settings.subnet.as_str(), settings.autostart), ("255.0.0.0", false), "een van de twee is kwijt");
}

/// Een gewoon programma zet een koppeling klaar; T8-Lan draait als beheerder en mag die niet volgen.
#[test]
fn a_folder_that_is_a_link_is_refused() {
    let own = Own::new();
    let (link, target) = (own.0.join("koppeling"), own.0.join("doel"));
    fs::create_dir(&target).unwrap();
    // Een junction mag elke gebruiker maken.
    let made = std::process::Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(&link).arg(&target).output();
    assert!(made.unwrap().status.success());
    let path = link.join("settings.json");
    assert!(update(&path, |s| s.autostart = false).is_err());
    assert!(read(&path).is_err());
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0, "er staat iets op de andere plek");
}

#[test]
fn a_file_that_is_a_link_is_not_followed() {
    for name in ["settings.lock", "settings.json.tmp", "settings.vorige.json", "settings.json"] {
        let own = Own::new();
        save(&own.path(), "255.255.0.0");
        let target = own.0.join("doel");
        let link = own.0.join(name);
        let _ = fs::remove_file(&link);
        if std::os::windows::fs::symlink_file(&target, &link).is_err() {
            eprintln!("overgeslagen: deze gebruiker mag geen koppeling maken");
            return;
        }
        let _ = update(&own.path(), |s| s.autostart = false);
        assert!(!target.exists(), "{name} is gevolgd");
    }
}

#[test]
fn without_a_change_the_previous_one_stays() {
    let own = Own::new();
    save(&own.path(), "255.255.0.0");
    save(&own.path(), "255.0.0.0");
    save(&own.path(), "255.0.0.0");
    fs::write(own.path(), b"").unwrap();
    assert_eq!(read(&own.path()).unwrap().0.subnet, "255.255.0.0");
}

#[test]
fn only_a_few_recent_broken_files_stay() {
    let own = Own::new();
    save(&own.path(), "255.255.0.0");
    for (i, days) in [1, 2, 3, 4, 40].into_iter().enumerate() {
        let file = File::create(own.0.join(format!("settings.kapot-{i}.json"))).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60)).unwrap();
    }
    tidy(&own.path());
    assert_eq!(own.broken().len(), 3);
    assert!(own.0.join("settings.kapot-0.json").exists() && !own.0.join("settings.kapot-3.json").exists());
    let old = File::options().write(true).open(own.0.join("settings.kapot-0.json")).unwrap();
    old.set_modified(SystemTime::now() - 2 * BROKEN_AGE).unwrap();
    drop(old);
    tidy(&own.path());
    assert_eq!(own.broken().len(), 2);
    assert!(own.path().exists());
}

#[test]
fn a_lock_that_stays_is_an_error() {
    let own = Own::new();
    let _ours = lock(&own.path(), PATIENCE).unwrap();
    assert!(lock(&own.path(), Duration::from_millis(100)).is_err());
}
