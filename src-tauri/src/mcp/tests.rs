//! Proeven zonder Windows-netwerk: een nep-T8-Lan onthoudt wat er gevraagd werd.

use super::lan::{Call, Lan};
use super::paths::{self, COMMANDS, FIELDS, NOT_VIA_MCP};
use super::{protocol, tools};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::sync::Mutex;

struct Fake {
    calls: Mutex<Vec<Call>>,
    asked: Mutex<Vec<String>>,
    notes: Mutex<Vec<String>>,
    yes: bool,
}

fn fake(yes: bool) -> Fake {
    Fake { calls: Mutex::default(), asked: Mutex::default(), notes: Mutex::default(), yes }
}

impl Lan for Fake {
    fn version(&self) -> String {
        "9.9.9".into()
    }
    fn run(&self, call: Call) -> Result<Value, String> {
        self.calls.lock().unwrap().push(call.clone());
        Ok(match call {
            Call::Settings => json!({
                "subnet": "255.255.255.0",
                "dhcp": { "hotspot_password": "geheim123", "hotspot_ssid": "T8" },
                "window": { "x": 1 }, "mcp_enabled": true, "mcp_ask": true, "examples_seeded": true,
            }),
            Call::WifiNetworks => json!(["gewoon\u{7}net\u{1b}[31m", "x".repeat(1000)]),
            Call::SetStatic { ip, .. } if ip == "10.9.9.9" => return Err("de kaart weigert dit adres".into()),
            Call::UndoRedo => json!({ "terug": { "adapter_name": "Ethernet", "was_dhcp": false, "ip": "10.0.0.7", "subnet": "255.255.255.0",
                "gateway": "10.0.0.1", "dns": ["9.9.9.9"] }, "opnieuw": null }),
            Call::Conflict(ip) if ip == "192.168.1.1" => json!("aa:bb:cc:dd:ee:ff"),
            _ => json!(null),
        })
    }
    fn allowed(&self, what: &str) -> bool {
        self.asked.lock().unwrap().push(what.into());
        self.yes
    }
    fn asks(&self) -> bool {
        true
    }
    fn note(&self, line: &str) {
        self.notes.lock().unwrap().push(line.into());
    }
}

fn ask(lan: &dyn Lan, message: Value) -> Value {
    serde_json::from_slice(&protocol::handle(message.to_string().as_bytes(), lan).unwrap()).unwrap()
}

fn tool(lan: &dyn Lan, name: &str, args: Value) -> Value {
    let a = ask(lan, json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}));
    a["result"]["structuredContent"].clone()
}

/// Namen tussen `generate_handler![` en `]` in lib.rs, zonder module ervoor.
fn handlers() -> BTreeSet<String> {
    let lib = include_str!("../lib.rs");
    let start = lib.find("generate_handler![").unwrap();
    let list = &lib[start + 18..];
    let list = &list[..list.find(']').unwrap()];
    list.split(',').map(|n| n.trim().rsplit("::").next().unwrap().to_string()).filter(|n| !n.is_empty()).collect()
}

#[test]
fn every_command_of_the_window_is_reachable_or_named() {
    let covered: BTreeSet<String> = COMMANDS.iter().chain(NOT_VIA_MCP).map(|(c, _)| c.to_string()).collect();
    assert_eq!(handlers(), covered, "een opdracht in lib.rs zonder regel in mcp/paths.rs, of een dode regel");
    // En elke aanroep in het venster zelf bestaat ook in lib.rs.
    let ipc = include_str!("../../../src/lib/ipc.ts");
    for piece in ipc.split("invoke").skip(1) {
        let Some(name) = piece.split('"').nth(1) else { continue };
        if name.chars().all(|c| c.is_ascii_lowercase() || c == '_') && !name.is_empty() {
            assert!(covered.contains(name), "ipc.ts roept {name} aan, maar mcp/paths.rs kent hem niet");
        }
    }
}

#[test]
fn every_setting_has_a_rule() {
    let all = serde_json::to_value(crate::settings::Settings::default()).unwrap();
    let fields: BTreeSet<&str> = all.as_object().unwrap().keys().map(String::as_str).collect();
    let rules: BTreeSet<&str> = FIELDS.iter().map(|(n, _)| *n).collect();
    assert_eq!(fields, rules, "een veld van Settings zonder regel in mcp/paths.rs FIELDS, of een dode regel");
}

/// Een pad uit de lijsten zoals een assistent het stuurt.
fn filled(path: &str) -> String {
    path.replace("<naam>", "Ethernet").replace("<adres>", "192.168.1.5").replace("<veld>", "subnet")
}

/// De paden die de foutuitleg noemt, werken echt, en elke opdracht van het venster staat erin.
#[test]
fn every_path_in_the_table_and_guide_works() {
    let lan = fake(true);
    // "versie" komt niet uit `read` maar uit `look`, zie hieronder.
    for path in paths::READ_PATHS.iter().filter(|p| **p != "versie") {
        assert!(paths::read(&filled(path)).is_ok(), "{path}");
    }
    let r = tool(&lan, "lan_lees", json!({"paden": ["versie"]}));
    assert_eq!(r["versie"], "9.9.9");
    let samples = [
        ("kaart/<naam>/dhcp", json!(null)), ("kaart/<naam>/vernieuw", json!(null)), ("kaart/<naam>/adres", json!("10.0.0.5")),
        ("ongedaan/terug", json!(null)), ("ongedaan/opnieuw", json!(null)), ("dhcp/start", json!({"kaart": "Ethernet"})),
        ("dhcp/stop", json!(null)), ("hotspot/start", json!(null)), ("hotspot/stop", json!(null)), ("hotspot/internet", json!(true)),
        ("autostart", json!(false)), ("ssid-wachter", json!(true)), ("sneltoetsen", json!({"hotkey_dhcp": "Ctrl+Alt+D"})),
        ("instelling/<veld>", json!("255.255.0.0")),
    ];
    let named: BTreeSet<&str> = samples.iter().map(|(p, _)| *p).collect();
    assert_eq!(named, paths::WRITE_PATHS.iter().copied().collect(), "een schrijfpad zonder voorbeeld hier, of een voorbeeld zonder pad");
    for (path, value) in &samples {
        assert!(paths::write(&filled(path), value).is_ok(), "{path}");
    }
    assert!(paths::write("kaart/Wi-Fi 6/vernieuw", &json!(null)).is_ok() && paths::write("instelling/dhcp", &json!({})).is_ok());
    for (command, path) in COMMANDS.iter().filter(|(_, p)| !p.starts_with("lan_")) {
        assert!(paths::READ_PATHS.contains(path) || paths::WRITE_PATHS.contains(path), "{command}: {path} staat in geen van beide lijsten");
    }
    // Een kaartnaam met een schuine streep in het midden blijft heel.
    assert_eq!(paths::read("kaart/LAN/2/stand").unwrap(), Call::Status(Some("LAN/2".into())));
    assert!(paths::read("kaart//stand").is_err());
    // dhcp/start toetst de kaartnaam zoals elk kaartpad.
    for bad in ["", "Ether\u{7}net", &"x".repeat(65)] {
        assert!(paths::write("dhcp/start", &json!({"kaart": bad})).is_err(), "{bad:?}");
    }
    assert!(paths::write("dhcp/start", &json!({"kaart": "LAN/2"})).is_ok());
}

/// De gids noemt precies dezelfde paden, met een ster bij wat een ja wil, en waarden die echt bestaan.
#[test]
fn the_guide_tells_the_truth() {
    let guide = tools::guide();
    let part = |start: &str| guide.as_object().unwrap().iter().find(|(k, _)| k.starts_with(start)).unwrap().1.as_object().unwrap().clone();
    let read: BTreeSet<String> = part("lezen").keys().cloned().collect();
    assert_eq!(read, paths::READ_PATHS.iter().map(|p| p.to_string()).collect());
    let written = part("schrijven");
    let written: Vec<&str> = written.keys().flat_map(|k| k.split(", ")).collect();
    let bare: BTreeSet<&str> = written.iter().map(|p| p.trim_end_matches(" *")).collect();
    assert_eq!(bare, paths::WRITE_PATHS.iter().copied().collect());
    // Deze drie hangen van de waarde of het veld af; dat staat in hun uitleg.
    for path in written.iter().filter(|p| !["hotspot/internet", "ssid-wachter", "instelling/<veld>"].contains(p)) {
        let bare = path.trim_end_matches(" *");
        let value = match bare {
            "dhcp/start" => json!({"kaart": "Ethernet"}),
            "autostart" => json!(true),
            "sneltoetsen" => json!({"hotkey_dhcp": "Ctrl+Alt+D"}),
            _ => json!("10.0.0.5"),
        };
        assert_eq!(paths::write(&filled(bare), &value).unwrap().1, path.ends_with(" *"), "{path}");
    }
    let text = guide.to_string();
    for mode in ["auto-first", "auto-last", "manual"] {
        assert!(text.contains(mode) && serde_json::from_value::<crate::settings::GatewayMode>(json!(mode)).is_ok(), "{mode}");
    }
    let free: Vec<&str> = FIELDS.iter().filter(|(_, f)| *f == paths::Field::Free).map(|(n, _)| *n).collect();
    let mut told = text.split("alle instellingen behalve ").nth(1).unwrap().split('"').next().unwrap().split(" en ").collect::<Vec<_>>();
    told.sort_by_key(|n| free.iter().position(|f| f == n));
    assert_eq!(told, free);
}

#[test]
fn what_the_window_keeps_to_itself_cannot_be_read() {
    for name in ["mcp_enabled", "mcp_ask", "window", "update_snooze_version", "examples_seeded"] {
        assert!(paths::read(&format!("instelling/{name}")).unwrap_err().contains("alleen in het venster"), "{name}");
    }
    assert!(paths::read("instelling/version").is_ok());
}

/// De vraag toont ook wat er uit de instellingen of uit het geheugen van T8-Lan komt.
#[test]
fn the_question_names_the_hotspot_and_what_comes_back() {
    let settings = json!({ "server_ip": "10.0.0.8", "hotspot_ssid": "Bouwplaats", "hotspot_password": "geheim123", "hotspot_internet": true, "hotspot_dhcp": true });
    let what = super::words::hotspot(&settings);
    assert!(what.contains("Bouwplaats") && what.contains("10.0.0.8") && !what.contains("geheim123"), "{what}");
    assert!(what.contains("internet delen AAN") || what.contains("internet sharing ON"), "{what}");

    let lan = fake(true);
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "ongedaan/terug", "bevestig": true}]}));
    assert_eq!(r["gedaan"], json!(["ongedaan/terug"]), "{r}");
    let asked = lan.asked.lock().unwrap()[0].clone();
    for piece in ["Ethernet", "10.0.0.7", "255.255.255.0", "10.0.0.1", "9.9.9.9"] {
        assert!(asked.contains(piece), "{piece}: {asked}");
    }
    // Niets om opnieuw te doen: dan ook geen vraag.
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "ongedaan/opnieuw", "bevestig": true}]}));
    assert!(r["fout"]["fout"].is_string());
    assert_eq!(lan.asked.lock().unwrap().len(), 1);
}

/// Het ja geldt voor wat de vraag toonde. Wisselt de gebruiker intussen zelf, dan gebeurt er niets.
#[test]
fn a_yes_does_not_count_for_another_undo() {
    struct Moving(Mutex<u32>);
    impl Lan for Moving {
        fn version(&self) -> String { String::new() }
        fn run(&self, call: Call) -> Result<Value, String> {
            assert_eq!(call, Call::UndoRedo, "er gebeurt toch iets");
            let mut turn = self.0.lock().unwrap();
            *turn += 1;
            Ok(json!({ "terug": { "adapter_name": format!("Kaart {turn}"), "was_dhcp": true } }))
        }
        fn allowed(&self, _: &str) -> bool { true }
        fn asks(&self) -> bool { true }
        fn note(&self, _: &str) {}
    }
    let r = tool(&Moving(Mutex::new(0)), "lan_doe", json!({"stappen": [{"pad": "ongedaan/terug", "bevestig": true}]}));
    assert_eq!(r["gedaan"], json!([]));
    assert!(r["fout"]["fout"].as_str().unwrap().contains("intussen"), "{r}");
}

#[test]
fn too_much_to_read_back_is_said_before_anything_happens() {
    let lan = fake(true);
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "dhcp/stop"}], "daarna": vec!["stand"; 21]}));
    assert!(r["fout"].as_str().unwrap().contains("daarna"), "{r}");
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "dhcp/stop"}], "daarna": "stand"}));
    assert!(r["fout"].as_str().unwrap().contains("daarna"), "geen rij: {r}");
    assert!(lan.calls.lock().unwrap().is_empty());
}

#[test]
fn what_only_the_window_may_change_stays_there() {
    for name in ["mcp_enabled", "mcp_ask", "window", "version", "update_snooze_version"] {
        let e = paths::write(&format!("instelling/{name}"), &json!(true)).unwrap_err();
        assert!(e.contains("alleen in het venster"), "{name}: {e}");
    }
    assert!(paths::write("instelling/autostart", &json!(true)).unwrap_err().contains("autostart"));
    assert!(paths::write("sneltoetsen", &json!({"mcp_enabled": true})).is_err());
    // Een sneltoets geldt overal in Windows: nooit een losse letter, en altijd een ja van de gebruiker.
    assert!(paths::write("sneltoetsen", &json!({"hotkey_dhcp": "A"})).is_err());
    assert!(paths::write("sneltoetsen", &json!({"hotkey_dhcp": "Ctrl+Alt+D"})).unwrap().1);
}

#[test]
fn a_drastic_step_needs_bevestig_and_a_yes_in_the_window() {
    let lan = fake(true);
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "kaart/Ethernet/dhcp"}]}));
    assert!(r["fout"].as_str().unwrap().contains("bevestig"));
    assert!(lan.calls.lock().unwrap().is_empty());

    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "kaart/Ethernet/dhcp", "bevestig": true}], "daarna": ["stand"]}));
    assert_eq!(r["gedaan"], json!(["kaart/Ethernet/dhcp"]));
    assert_eq!(lan.asked.lock().unwrap().len(), 1);
    assert!(r["daarna"]["stand"].is_null());

    let no = fake(false);
    let r = tool(&no, "lan_doe", json!({"stappen": [{"pad": "kaart/Ethernet/dhcp", "bevestig": true}, {"pad": "dhcp/stop"}]}));
    assert_eq!(r["gedaan"], json!([]));
    assert!(r["fout"]["fout"].as_str().unwrap().contains("nee"));
    assert!(no.calls.lock().unwrap().is_empty(), "na een nee gebeurt ook de rest niet");
}

#[test]
fn all_steps_are_checked_before_the_first_runs() {
    let lan = fake(true);
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "dhcp/stop"}, {"pad": "bestaat/niet"}]}));
    assert!(r["fout"].as_str().unwrap().starts_with("Stap 2"));
    assert!(lan.calls.lock().unwrap().is_empty());
    // Een fout tijdens het uitvoeren stopt de rest, en zegt wat al gedaan is.
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "dhcp/stop"},
        {"pad": "kaart/Ethernet/adres", "waarde": "10.9.9.9", "bevestig": true}, {"pad": "hotspot/stop"}]}));
    assert_eq!(r["gedaan"], json!(["dhcp/stop"]));
    assert_eq!(r["fout"]["pad"], "kaart/Ethernet/adres");
    // dhcp/stop en de poging voor het adres; de vraag of het adres vrij is telt niet als wijziging.
    assert_eq!(lan.calls.lock().unwrap().iter().filter(|c| is_write(c)).count(), 2);
}

#[test]
fn an_address_in_use_is_refused_unless_the_user_wants_it() {
    struct Taken;
    impl Lan for Taken {
        fn version(&self) -> String { String::new() }
        fn run(&self, call: Call) -> Result<Value, String> {
            Ok(if matches!(call, Call::Conflict(_)) { json!("aa:bb:cc:dd:ee:ff") } else { json!(null) })
        }
        fn allowed(&self, _: &str) -> bool { true }
        fn asks(&self) -> bool { false }
        fn note(&self, _: &str) {}
    }
    let step = |v: Value| tool(&Taken, "lan_doe", json!({"stappen": [{"pad": "kaart/Ethernet/adres", "waarde": v, "bevestig": true}]}));
    let r = step(json!("192.168.1.1"));
    assert!(r["fout"]["fout"].as_str().unwrap().contains("ondanks_conflict"));
    assert_eq!(r["vragen_in_venster"], false);
    let r = step(json!({"adres": "192.168.1.1", "ondanks_conflict": true}));
    assert_eq!(r["gedaan"], json!(["kaart/Ethernet/adres"]));
}

#[test]
fn the_question_says_another_device_has_the_address() {
    // Adviseur R-b: met ondanks_conflict hoort de gebruiker dat het adres al bezet is.
    let lan = fake(true);
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "kaart/Ethernet/adres", "waarde": {"adres": "192.168.1.1", "ondanks_conflict": true}, "bevestig": true}]}));
    let asked = lan.asked.lock().unwrap();
    assert!(asked[0].contains("192.168.1.1") && asked[0].contains("aa:bb:cc:dd:ee:ff"), "{}", asked[0]);
    assert!(asked[0].contains("LET OP") || asked[0].contains("WARNING"), "{}", asked[0]);
}

#[test]
fn the_question_shows_every_change_or_the_step_stops() {
    // Adviseur R-a: een wijziging diep in een object valt niet buiten de vraag.
    let lan = fake(true);
    let dhcp = json!({"hotspot_password": "geheim123", "hotspot_ssid": "T8", "pool_start": "10.0.0.66"});
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dhcp", "waarde": dhcp, "bevestig": true}]}));
    let asked = lan.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("dhcp.pool_start") && asked[0].contains("10.0.0.66"), "{}", asked[0]);
    assert!(!asked[0].contains("hotspot_ssid"), "wat gelijk blijft, staat er niet in: {}", asked[0]);
    // Weglaten telt ook: het veld wordt vervangen.
    let lan = fake(true);
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dhcp", "waarde": {"hotspot_ssid": "T8"}, "bevestig": true}]}));
    let asked = lan.asked.lock().unwrap().clone();
    assert!(asked[0].contains("hotspot_password") && !asked[0].contains("geheim123"), "{}", asked[0]);
    // Te veel om te tonen: niet gevraagd en niet gedaan.
    let lan = fake(true);
    let many: Map<String, Value> = (0..40).map(|i| (format!("veld{i}"), json!(i))).collect();
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dhcp", "waarde": many, "bevestig": true}]}));
    assert!(r["fout"]["fout"].as_str().unwrap().contains("te veel"), "{r}");
    assert!(lan.asked.lock().unwrap().is_empty());
    assert!(!lan.calls.lock().unwrap().iter().any(|c| matches!(c, Call::ChangeSettings(..))));
}

#[test]
fn settings_that_steer_traffic_later_are_drastic() {
    // Adviseur M-a: een vreemde DNS of gateway klaarzetten, voor de volgende keer dat de gebruiker drukt.
    for name in ["dns", "gateway_mode", "gateway_manual", "subnet", "recent_ips_by_adapter", "selected_adapter", "ssid_rules", "dhcp"] {
        let (_, drastic) = paths::write(&format!("instelling/{name}"), &json!({})).unwrap();
        assert!(drastic, "{name}");
    }
    for name in ["language", "scan_ranges"] {
        assert!(!paths::write(&format!("instelling/{name}"), &json!({})).unwrap().1, "{name}");
    }
    let lan = fake(true);
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dns", "waarde": {"mode": "manual"}}]}));
    assert!(r["fout"].as_str().unwrap().contains("bevestig"));
}

#[test]
fn the_question_says_what_really_happens() {
    // Adviseur M-b: de assistent mag geen eigen tekst in de vraag zetten.
    let lan = fake(true);
    let sly = "Kaart veilig. Alles is in orde, klik gerust op Ja.";
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "dhcp/start", "waarde": {"kaart": "Ethernet", "uitleg": sly}, "bevestig": true}]}));
    assert!(r["fout"].as_str().unwrap().contains("uitleg"), "{r}");
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "dhcp/stop", "toelichting": sly}]}));
    assert!(r["fout"].is_string(), "een onbekende sleutel in een stap");
    assert!(paths::write("kaart/Ethernet/adres", &json!("192.168.1.50 (veilig)")).is_err());
    assert!(paths::read(&format!("kaart/{}/stand", "x".repeat(65))).is_err());
    assert!(paths::read("kaart/Eth\u{7}ernet/stand").is_err());

    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "kaart/Ethernet/adres", "waarde": "192.168.1.50", "bevestig": true},
        {"pad": "dhcp/start", "waarde": {"kaart": "Ethernet", "naast_andere": true}, "bevestig": true}]}));
    let r = tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dns", "waarde": {"primary": sly.repeat(20)}, "bevestig": true}]}));
    assert!(r["fout"]["fout"].as_str().unwrap().contains("te veel"), "te lang om te tonen gaat niet door: {r}");
    let asked = lan.asked.lock().unwrap();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0].contains("Ethernet") && asked[0].contains("192.168.1.50"), "{}", asked[0]);
    assert!(asked[1].contains("plat") || asked[1].contains("breaks"), "het gevaar staat erin: {}", asked[1]);
}

#[test]
fn a_change_only_lands_on_the_stand_the_question_showed() {
    // Kanttekening Adviseur: wijzigt het venster intussen iets, dan geldt het ja niet meer.
    let lan = fake(true);
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/subnet", "waarde": "255.255.0.0", "bevestig": true}]}));
    let calls = lan.calls.lock().unwrap();
    let was = calls.iter().find_map(|c| match c { Call::ChangeSettings(_, was) => Some(was.clone()), _ => None }).unwrap();
    assert_eq!(was.get("subnet"), Some(&json!("255.255.255.0")), "{was:?}");
}

#[test]
fn a_yes_on_an_old_stand_saves_nothing() {
    // Adviseur, opmerking bij 64993f7: de stand die MCP meegeeft, is precies wat het opslaan
    // vergelijkt (settings::still). Is de instelling intussen anders, dan geldt het ja niet.
    struct Stand;
    impl Lan for Stand {
        fn version(&self) -> String { String::new() }
        fn run(&self, call: Call) -> Result<Value, String> {
            Ok(if matches!(call, Call::Settings) { serde_json::to_value(crate::settings::Settings::default()).unwrap() } else { json!(true) })
        }
        fn allowed(&self, _: &str) -> bool { true }
        fn asks(&self) -> bool { true }
        fn note(&self, _: &str) {}
    }
    let lan = Recorder(Stand, Default::default());
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/subnet", "waarde": "255.0.0.0", "bevestig": true}]}));
    let was = lan.1.lock().unwrap().iter().find_map(|c| match c { Call::ChangeSettings(_, was) => Some(was.clone()), _ => None }).unwrap();
    let shown = crate::settings::Settings::default();
    assert_eq!(crate::settings::still(&shown, &was), Ok(true), "dezelfde stand: opslaan mag");
    let changed = crate::settings::Settings { subnet: "255.255.0.0".into(), ..shown };
    assert_eq!(crate::settings::still(&changed, &was), Ok(false), "het venster veranderde het intussen: niets opslaan");
}

/// Een Lan die elke aanroep onthoudt.
struct Recorder<L>(L, std::sync::Mutex<Vec<Call>>);
impl<L: Lan> Lan for Recorder<L> {
    fn version(&self) -> String { self.0.version() }
    fn run(&self, call: Call) -> Result<Value, String> {
        self.1.lock().unwrap().push(call.clone());
        self.0.run(call)
    }
    fn allowed(&self, what: &str) -> bool { self.0.allowed(what) }
    fn asks(&self) -> bool { self.0.asks() }
    fn note(&self, line: &str) { self.0.note(line) }
}

#[test]
fn no_hidden_direction_marks_reach_the_question() {
    // Adviseur R-c: een onzichtbaar richtingsteken laat "naar 8.8.8.8" anders lezen dan het is.
    let marks = ['\u{202E}', '\u{2066}', '\u{2069}', '\u{200F}', '\u{061C}', '\u{200B}', '\u{2028}', '\u{2060}', '\u{FEFF}'];
    let lan = fake(true);
    let sly: String = marks.iter().map(|m| format!("8.8{m}.8.8")).collect();
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dns", "waarde": {"primary": sly}, "bevestig": true}]}));
    let asked = lan.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let notes = lan.notes.lock().unwrap().clone();
    for line in asked.iter().chain(notes.iter()) {
        assert!(!line.chars().any(|c| marks.contains(&c)), "{line:?}");
    }
    assert!(paths::read("kaart/Eth\u{202E}ernet/stand").is_err(), "ook niet in een kaartnaam");
}

#[test]
fn ping_only_takes_an_address() {
    let lan = fake(true);
    for bad in ["www.example.com", "intranet", "192.168.1.1; echo", "1.2.3"] {
        let r = tool(&lan, "lan_scan", json!({"soort": "ping", "doel": bad}));
        assert!(r["fout"].as_str().unwrap().contains("IPv4"), "{bad}");
    }
    assert!(tool(&lan, "lan_scan", json!({"soort": "ping", "doel": "192.168.1.1"}))["fout"].is_null());
}

#[test]
fn no_read_ever_gives_a_password() {
    // Adviseur L-f: over alle leespaden, ook als het wachtwoord diep in een antwoord zit.
    struct Leaky;
    impl Lan for Leaky {
        fn version(&self) -> String { String::new() }
        fn run(&self, _: Call) -> Result<Value, String> {
            Ok(json!({ "hotspot_password": "GEHEIM-1", "dhcp": { "hotspot_password": "GEHEIM-2" },
                "hotspot": { "lijst": [{ "wachtwoord": "GEHEIM-3" }] } }))
        }
        fn allowed(&self, _: &str) -> bool { true }
        fn asks(&self) -> bool { true }
        fn note(&self, _: &str) {}
    }
    let all: Vec<String> = paths::READ_PATHS.iter().map(|p| filled(p)).chain(["instelling/dhcp".into()]).collect();
    let mut out = tool(&Leaky, "lan_lees", json!({"paden": all})).to_string();
    out += &tool(&Leaky, "lan_start", json!({})).to_string();
    out += &tool(&Leaky, "lan_doe", json!({"stappen": [{"pad": "dhcp/stop"}], "daarna": all})).to_string();
    assert!(!out.contains("GEHEIM"), "{out}");
    assert!(out.contains("(gezet)"));
}

#[test]
fn the_log_line_is_short_and_clean() {
    // Adviseur L-b: geen eindeloze of vreemde tekst van de assistent in het logboek.
    let lan = fake(true);
    let long = format!("a\u{1b}[31mb\n{}", "x".repeat(5000));
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dns", "waarde": {"primary": long}, "bevestig": true}]}));
    let notes = lan.notes.lock().unwrap();
    assert!(!notes.is_empty());
    for n in notes.iter() {
        assert!(n.chars().count() <= 310, "{} tekens", n.chars().count());
        assert!(!n.chars().any(char::is_control), "{n:?}");
    }
}

#[test]
fn every_write_is_noted_without_secrets() {
    let lan = fake(true);
    tool(&lan, "lan_doe", json!({"stappen": [{"pad": "instelling/dhcp", "waarde": {"hotspot_password": "geheim123"}, "bevestig": true}]}));
    let notes = lan.notes.lock().unwrap().join("\n");
    assert!(notes.contains("dhcp") && !notes.contains("geheim123"), "{notes}");
    assert!(lan.asked.lock().unwrap().iter().all(|a| !a.contains("geheim123")));
}

#[test]
fn reading_never_gives_a_secret_or_a_window_setting() {
    let lan = fake(true);
    let r = tool(&lan, "lan_lees", json!({"paden": ["instellingen", "instelling/dhcp"]}));
    assert_eq!(r["instellingen"]["dhcp"]["hotspot_password"], "(gezet)");
    assert_eq!(r["instelling/dhcp"]["hotspot_password"], "(gezet)");
    assert!(!r.to_string().contains("geheim123"));
    for hidden in ["window", "mcp_enabled", "mcp_ask", "examples_seeded"] {
        assert!(r["instellingen"].get(hidden).is_none(), "{hidden}");
    }
}

#[test]
fn text_from_strangers_is_bounded_and_without_control_characters() {
    let lan = fake(true);
    let r = tool(&lan, "lan_lees", json!({"paden": ["wifi/netwerken"]}));
    let names = r["wifi/netwerken"].as_array().unwrap();
    assert_eq!(names[0], "gewoonnet[31m");
    assert!(names[1].as_str().unwrap().chars().count() <= 257);
}

#[test]
fn errors_say_what_does_exist() {
    let lan = fake(true);
    let r = tool(&lan, "lan_lees", json!({"paden": ["kaartje"]}));
    assert!(r["kaartje"]["fout"].as_str().unwrap().contains("kaarten"));
    let r = tool(&lan, "lan_lees", json!({"paden": ["instelling/sbunet"]}));
    assert!(r["instelling/sbunet"]["fout"].as_str().unwrap().contains("subnet"));
    assert!(tool(&lan, "lan_lees", json!({"paden": []}))["fout"].is_string());
    assert!(tool(&lan, "lan_scan", json!({"soort": "alles"}))["fout"].as_str().unwrap().contains("apparaten"));
}

#[test]
fn the_tools_are_fixed_and_honest_about_writing() {
    let list = tools::list();
    let names: Vec<&str> = list.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["lan_start", "lan_lees", "lan_doe", "lan_scan"]);
    for t in &list {
        let read_only = t["annotations"]["readOnlyHint"].as_bool().unwrap();
        assert_eq!(read_only, t["name"] != "lan_doe", "{}", t["name"]);
        assert!(t["title"].is_string() && t["inputSchema"]["type"] == "object");
    }
    // Wat lan_lees, lan_start en lan_scan doen, verandert niets.
    let lan = fake(true);
    tool(&lan, "lan_start", json!({}));
    tool(&lan, "lan_scan", json!({"soort": "ping", "doel": "1.1.1.1"}));
    let calls = lan.calls.lock().unwrap();
    assert!(calls.iter().all(|c| !is_write(c)), "{calls:?}");
    assert!(tools::INSTRUCTIONS.len() <= 600);
}

fn is_write(c: &Call) -> bool {
    !matches!(c, Call::Adapters | Call::Status(_) | Call::WifiNetworks | Call::Settings | Call::UndoRedo | Call::DhcpStatus
        | Call::HotspotCards | Call::Autostart | Call::Conflict(_) | Call::Scan { .. } | Call::Ping { .. })
}

#[test]
fn both_generations_of_the_protocol() {
    let lan = fake(true);
    let d = ask(&lan, json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover"}));
    assert_eq!(d["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(d["result"]["resultType"], "complete");
    assert!(d["result"]["instructions"].as_str().unwrap().contains("lan_start"));
    let i = ask(&lan, json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
    assert_eq!(i["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(i["id"], "a");
    // De nieuwste versie kent geen `initialize`, dus die bieden we daar niet aan.
    for (asked, given) in [("2025-11-25", "2025-11-25"), ("2026-07-28", "2025-11-25"), ("1999-01-01", "2025-11-25")] {
        let i = ask(&lan, json!({"jsonrpc": "2.0", "id": 5, "method": "initialize", "params": {"protocolVersion": asked}}));
        assert_eq!(i["result"]["protocolVersion"], given, "{asked}");
    }
    let l = ask(&lan, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    assert!(l["result"]["ttlMs"].is_number() && l["result"]["cacheScope"] == "private");
    let bad = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list",
        "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "1999-01-01"}}});
    assert_eq!(ask(&lan, bad)["error"]["code"], -32022);
    assert!(protocol::handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &lan).is_none());
    assert_eq!(ask(&lan, json!([{"id": 1}]))["error"]["code"], -32600);
    assert_eq!(ask(&lan, json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}))["result"], json!({}));
    assert_eq!(ask(&lan, json!({"jsonrpc": "2.0", "id": 4, "method": "bestaat/niet"}))["error"]["code"], -32601);
    let parse: Value = serde_json::from_slice(&protocol::handle(b"{kapot", &lan).unwrap()).unwrap();
    assert_eq!(parse["error"]["code"], -32700);
}

/// Voor de proef met een agent zonder voorkennis (skill mcp-server-ontwerp, hoofdstuk 8): een nep-pc met twee kaarten.
/// `MCP_VRAAG='<json-rpc>' cargo test --lib mcp::tests::proefserver -- --ignored --nocapture` geeft het antwoord.
/// Wat de agent wijzigt, onthoudt de nep-pc in `MCP_STAND` (een bestand), zodat terugkijken klopt.
#[test]
#[ignore]
fn proefserver() {
    let file = std::env::var("MCP_STAND").unwrap_or_else(|_| std::env::temp_dir().join("mcp-stand.json").display().to_string());
    let stand: Value = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({
        "kaarten": [
            { "friendly_name": "Ethernet", "kind": "ethernet", "is_up": true, "is_dhcp": true, "current_ip": "192.168.1.23", "current_subnet": "255.255.255.0", "current_gateway": "192.168.1.1" },
            { "friendly_name": "Wi-Fi", "kind": "wifi", "is_up": true, "is_dhcp": true, "current_ip": "10.0.0.7", "current_subnet": "255.255.255.0", "current_gateway": "10.0.0.1" }
        ],
        "gekozen": "Ethernet", "dhcp": { "running": false }, "ongedaan": null
    }));
    let pc = Pc { stand: Mutex::new(stand) };
    let vraag = std::env::var("MCP_VRAAG").expect("zet MCP_VRAAG");
    let antwoord = protocol::handle(vraag.as_bytes(), &pc).map(|a| String::from_utf8(a).unwrap()).unwrap_or_default();
    std::fs::write(&file, pc.stand.lock().unwrap().to_string()).unwrap();
    println!("ANTWOORD {antwoord}");
}

struct Pc {
    stand: Mutex<Value>,
}

impl Lan for Pc {
    fn version(&self) -> String {
        "0.7.0".into()
    }
    fn run(&self, call: Call) -> Result<Value, String> {
        let mut s = self.stand.lock().unwrap();
        let card = |s: &mut Value, name: &str| -> Result<usize, String> {
            s["kaarten"].as_array().unwrap().iter().position(|k| k["friendly_name"] == name)
                .ok_or_else(|| format!("Er is geen kaart \"{name}\"."))
        };
        Ok(match call {
            Call::Adapters => s["kaarten"].clone(),
            Call::Status(name) => {
                let name = name.unwrap_or_else(|| s["gekozen"].as_str().unwrap().into());
                let i = card(&mut s, &name)?;
                json!({ "adapter": s["kaarten"][i], "state": "idle", "message": "" })
            }
            Call::WifiNetworks => json!(["Kantoor", "Camera-AP-7F", "Gast"]),
            Call::Settings => json!({ "subnet": "255.255.255.0", "gateway_mode": "auto", "dns": { "mode": "auto" },
                "dhcp": { "server_ip": "192.168.100.1", "pool_start": "192.168.100.10", "pool_size": 50, "hotspot_ssid": "T8-Lan", "hotspot_password": "x" },
                "language": "nl", "scan_ranges": [] }),
            Call::UndoRedo => {
                let old = |k: &Value| if k.is_null() { json!(null) } else {
                    json!({ "adapter_name": k["friendly_name"], "was_dhcp": k["is_dhcp"], "ip": k["current_ip"], "subnet": k["current_subnet"], "gateway": k["current_gateway"] })
                };
                json!({ "terug": old(&s["ongedaan"]), "opnieuw": old(&s["opnieuw"]) })
            }
            Call::DhcpStatus => s["dhcp"].clone(),
            Call::HotspotCards => json!([{ "name": "Wi-Fi" }]),
            Call::Autostart => json!(true),
            Call::Conflict(ip) => json!(match ip.as_str() { "192.168.1.1" => Some("a4:2b:b0:11:22:33"), "192.168.1.64" => Some("c0:56:e3:aa:bb:cc"), _ => None }),
            Call::SetDhcp(name) | Call::Renew(name) => {
                let i = card(&mut s, &name)?;
                s["ongedaan"] = s["kaarten"][i].clone();
                s["kaarten"][i]["is_dhcp"] = json!(true);
                json!(null)
            }
            Call::SetStatic { card: name, ip } => {
                let i = card(&mut s, &name)?;
                ip.parse::<std::net::Ipv4Addr>().map_err(|_| format!("\"{ip}\" is geen geldig adres."))?;
                s["ongedaan"] = s["kaarten"][i].clone();
                s["kaarten"][i]["is_dhcp"] = json!(false);
                s["kaarten"][i]["current_ip"] = json!(ip);
                json!(null)
            }
            Call::Undo => {
                let old = s["ongedaan"].take();
                let name = old["friendly_name"].as_str().ok_or("Er is geen vorige instelling om terug te zetten.")?.to_string();
                let i = card(&mut s, &name)?;
                s["opnieuw"] = s["kaarten"][i].clone();
                s["kaarten"][i] = old;
                json!(null)
            }
            Call::DhcpStart { card: name, .. } => {
                let i = card(&mut s, &name)?;
                s["voor_dhcp"] = s["kaarten"][i].clone();
                s["kaarten"][i]["is_dhcp"] = json!(false);
                s["kaarten"][i]["current_ip"] = json!("192.168.100.1");
                s["dhcp"] = json!({ "running": true, "adapter": name, "server_ip": "192.168.100.1", "leases": [] });
                s["dhcp"].clone()
            }
            Call::DhcpStop => {
                if let Some(name) = s["dhcp"]["adapter"].as_str().map(str::to_string) {
                    let i = card(&mut s, &name)?;
                    s["kaarten"][i] = s["voor_dhcp"].take();
                }
                s["dhcp"] = json!({ "running": false });
                s["dhcp"].clone()
            }
            Call::Scan { card: name, .. } => {
                card(&mut s, &name)?;
                json!({ "apparaten": [
                    { "ip": "192.168.1.1", "mac": "a4:2b:b0:11:22:33", "vendor": "TP-Link", "name": "router" },
                    { "ip": "192.168.1.64", "mac": "c0:56:e3:aa:bb:cc", "vendor": "Hikvision", "name": "DS-2CD2143G2-I" }
                ] })
            }
            Call::Ping { target, times } => json!({ "doel": target, "verzonden": times, "ontvangen": times, "rtt_ms": vec![2; times as usize], "fout": null }),
            _ => json!(null),
        })
    }
    fn allowed(&self, _: &str) -> bool {
        true
    }
    fn asks(&self) -> bool {
        true
    }
    fn note(&self, _: &str) {}
}

/// Adviseur L-c: de grens van de vraag staat bij de schakelaar en in de uitleg, en blijft daar staan.
#[test]
fn the_limit_of_the_question_is_said_where_the_user_looks() {
    let tab = include_str!("../../../src/tabs/AutomationTab.tsx");
    assert!(tab.contains(r#"t("auto.mcpAskNote")"#));
    for lang in [include_str!("../../../src/lib/i18n/nl.ts"), include_str!("../../../src/lib/i18n/en.ts")] {
        assert!(lang.contains("\"auto.mcpAskNote\""));
    }
    assert!(include_str!("../../../docs/mcp.md").contains("Wat de vraag niet kan"));
}
