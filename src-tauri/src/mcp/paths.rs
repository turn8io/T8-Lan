//! Per pad wat het doet, en de regels: wat ingrijpend is, wat alleen in het venster kan, en wat er
//! nooit uit mag (geheimen). De twee volledigheidsproeven staan in `tests.rs`.

use super::lan::{Call, Lan};
use super::words::{back, changes, describe, hidden, hotspot, short, visible, LINE};
use serde_json::{json, Map, Value};

/// Zoveel stappen of paden per aanroep. Meer is bijna altijd een vergissing.
pub(super) const MOST: usize = 20;
/// Langste tekst die we teruggeven. Namen van wifi en apparaten komen van vreemden (Adviseur L3).
const LONGEST_TEXT: usize = 256;
pub(super) const PING_MOST: u32 = 10;

/// Elke opdracht van het venster (`lib.rs`, `src/lib/ipc.ts`) en het pad of de tool die hem
/// bedient. Een nieuwe opdracht zonder regel hier of in [`NOT_VIA_MCP`] laat de proef zakken.
/// Alleen voor de proef: het werk zelf doen [`read`] en [`write`].
#[cfg(test)]
pub const COMMANDS: &[(&str, &str)] = &[
    ("get_adapters", "kaarten"),
    ("get_current_status", "kaart/<naam>/stand"),
    ("switch_to_dhcp", "kaart/<naam>/dhcp"),
    ("dhcp_renew", "kaart/<naam>/vernieuw"),
    ("switch_to_static", "kaart/<naam>/adres"),
    ("check_ip_conflict", "conflict/<adres>"),
    ("scan_devices", "lan_scan apparaten"),
    ("list_wifi_networks", "wifi/netwerken"),
    ("load_settings", "instellingen"),
    ("save_settings", "instelling/<veld>"),
    ("has_undo", "ongedaan"),
    ("has_redo", "ongedaan"),
    ("undo_last_switch", "ongedaan/terug"),
    ("redo_last_switch", "ongedaan/opnieuw"),
    ("update_hotkeys", "sneltoetsen"),
    ("ssid_watcher_set_enabled", "ssid-wachter"),
    ("ping_start", "lan_scan ping"),
    ("ping_stop", "lan_scan ping"),
    ("dns_ping", "lan_scan ping"),
    ("get_app_version", "versie"),
    ("set_autostart", "autostart"),
    ("autostart_registered", "autostart"),
    ("dhcp_start", "dhcp/start"),
    ("dhcp_stop", "dhcp/stop"),
    ("dhcp_status", "dhcp/stand"),
    ("hotspot_start", "hotspot/start"),
    ("hotspot_stop", "hotspot/stop"),
    ("hotspot_cards", "hotspot/kaarten"),
    ("hotspot_set_internet", "hotspot/internet"),
];

/// Opdrachten die alleen voor het venster zelf zijn.
#[cfg(test)]
pub const NOT_VIA_MCP: &[(&str, &str)] = &[
    ("save_window_position", "de plek van het venster op het scherm"),
    ("show_main_window", "het venster tonen"),
    ("pause_hotkeys", "sneltoetsen even uit terwijl je er een intikt"),
    ("open_external", "een webadres openen in de browser van de gebruiker"),
    ("mcp_command", "de opdracht om een assistent toe te voegen, voor de gebruiker"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Free,
    /// Alleen met `"bevestig": true` (en de vraag in het venster): verandert het netwerk of een
    /// bescherming (Adviseur L2), ook later: masker, gateway, DNS en de kaart die een sneltoets of
    /// het systeemvak omzet, bepalen waar het verkeer heen gaat (Adviseur M-a).
    Drastic,
    /// Via een eigen pad, omdat er meer moet gebeuren dan bewaren.
    Via(&'static str),
    /// Alleen in het venster.
    Window,
}

/// Elk veld van `Settings`. Een nieuw veld zonder regel laat de proef zakken.
pub const FIELDS: &[(&str, Field)] = &[
    ("version", Field::Window),
    ("selected_adapter", Field::Drastic),
    ("subnet", Field::Drastic),
    ("gateway_mode", Field::Drastic),
    ("gateway_manual", Field::Drastic),
    ("dns", Field::Drastic),
    ("recent_ips_by_adapter", Field::Drastic),
    ("window", Field::Window),
    ("global_hotkey_enabled", Field::Via("sneltoetsen")),
    ("hotkey_dhcp", Field::Via("sneltoetsen")),
    ("hotkey_static", Field::Via("sneltoetsen")),
    ("ssid_rules", Field::Drastic),
    ("examples_seeded", Field::Window),
    ("scan_ranges", Field::Free),
    ("autostart", Field::Via("autostart")),
    ("restore_asked", Field::Window),
    ("dhcp", Field::Drastic),
    ("language", Field::Free),
    ("update_snooze_version", Field::Window),
    ("update_snooze_remaining", Field::Window),
    ("mcp_enabled", Field::Window),
    ("mcp_ask", Field::Window),
];

fn field(name: &str) -> Option<Field> {
    FIELDS.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
}

/// Een pad om te lezen.
pub fn read(path: &str) -> Result<Call, String> {
    Ok(match path {
        "kaarten" => Call::Adapters,
        "stand" => Call::Status(None),
        "wifi/netwerken" => Call::WifiNetworks,
        "instellingen" => Call::Settings,
        "ongedaan" => Call::UndoRedo,
        "dhcp/stand" => Call::DhcpStatus,
        "hotspot/kaarten" => Call::HotspotCards,
        "autostart" => Call::Autostart,
        _ => {
            if let Some(card) = card(path, "stand") {
                Call::Status(Some(card))
            } else if let Some(ip) = path.strip_prefix("conflict/") {
                Call::Conflict(ip.into())
            } else if let Some(name) = path.strip_prefix("instelling/") {
                // De versie staat ook in `instellingen`; de rest is van het venster, ook om te lezen.
                if field(name).ok_or_else(|| unknown_field(name))? == Field::Window && name != "version" {
                    return Err(window_only(name));
                }
                Call::Settings
            } else {
                return Err(format!("Onbekend pad \"{path}\". Lezen kan: {}.", READ_PATHS.join(", ")));
            }
        }
    })
}

/// Wat de foutuitleg aan de assistent noemt. De proef haalt elk pad door [`read`] en [`write`], en eist
/// elk pad uit [`COMMANDS`] in een van beide.
pub(super) const READ_PATHS: &[&str] = &[
    "kaarten", "stand", "kaart/<naam>/stand", "wifi/netwerken", "instellingen", "instelling/<veld>", "ongedaan",
    "dhcp/stand", "hotspot/kaarten", "autostart", "versie", "conflict/<adres>",
];
pub(super) const WRITE_PATHS: &[&str] = &[
    "kaart/<naam>/dhcp", "kaart/<naam>/vernieuw", "kaart/<naam>/adres", "ongedaan/terug", "ongedaan/opnieuw",
    "dhcp/start", "dhcp/stop", "hotspot/start", "hotspot/stop", "hotspot/internet", "autostart", "ssid-wachter",
    "sneltoetsen", "instelling/<veld>",
];

/// Langste kaartnaam; Windows geeft er nooit een langere.
const CARD_NAME: usize = 64;

fn card(path: &str, action: &str) -> Option<String> {
    card_name(path.strip_prefix("kaart/")?.strip_suffix(action)?.strip_suffix('/')?)
}

fn card_name(name: &str) -> Option<String> {
    let fine = !name.is_empty() && name.chars().count() <= CARD_NAME && name.chars().all(visible);
    fine.then(|| name.to_string())
}

/// Een waarde als object mag alleen deze sleutels hebben: een extra sleutel is een vergissing, of
/// tekst die in de vraag aan de gebruiker iets anders wil laten zien (Adviseur M-b).
fn only(value: &Value, path: &str, allowed: &[&str]) -> Result<(), String> {
    match value.as_object().and_then(|o| o.keys().find(|k| !allowed.contains(&k.as_str()))) {
        Some(bad) => Err(format!("{path} kent \"{}\" niet. Wel: {}.", short(bad, 32), allowed.join(", "))),
        None => Ok(()),
    }
}

fn ipv4(text: &str) -> Result<String, String> {
    text.parse::<std::net::Ipv4Addr>().map(|ip| ip.to_string())
        .map_err(|_| format!("\"{}\" is geen IPv4-adres in cijfers, zoals 192.168.1.50.", short(text, 32)))
}

fn window_only(name: &str) -> String {
    format!("{name} kan alleen in het venster van T8-Lan (tab Instellingen, Assistent (MCP)); de gebruiker doet dat zelf.")
}

fn unknown_field(name: &str) -> String {
    let all: Vec<&str> = FIELDS.iter().filter(|(_, f)| *f != Field::Window).map(|(n, _)| *n).collect();
    format!("Onbekende instelling \"{name}\". Wel: {}.", all.join(", "))
}

/// Een stap om te schrijven, en of hij ingrijpend is.
pub fn write(path: &str, value: &Value) -> Result<(Call, bool), String> {
    let flag = || value.as_bool().ok_or_else(|| format!("{path} wil \"waarde\": true of false."));
    let text = || value.as_str().map(str::to_string).ok_or_else(|| format!("{path} wil \"waarde\" als tekst."));
    Ok(match path {
        "ongedaan/terug" => (Call::Undo, true),
        "ongedaan/opnieuw" => (Call::Redo, true),
        "dhcp/start" => {
            only(value, path, &["kaart", "naast_andere"])?;
            let card = value.get("kaart").and_then(Value::as_str).ok_or("dhcp/start wil \"waarde\": {\"kaart\": \"<naam>\"}.")?;
            let beside = value.get("naast_andere").and_then(Value::as_bool).unwrap_or(false);
            let card = card_name(card).ok_or("Die kaartnaam kan niet.")?;
            (Call::DhcpStart { card, beside_rival: beside }, true)
        }
        "dhcp/stop" => (Call::DhcpStop, false),
        "hotspot/start" => (Call::HotspotStart, true),
        "hotspot/stop" => (Call::HotspotStop, false),
        "hotspot/internet" => {
            let on = flag()?;
            (Call::HotspotInternet(on), on)
        }
        "autostart" => (Call::SetAutostart(flag()?), true),
        "ssid-wachter" => {
            let on = flag()?;
            (Call::SsidWatcher(on), on)
        }
        "sneltoetsen" => {
            let changes = value.as_object().cloned().ok_or("sneltoetsen wil een object, bv. {\"hotkey_dhcp\": \"Ctrl+Alt+D\"}.")?;
            if let Some(bad) = changes.keys().find(|k| field(k) != Some(Field::Via("sneltoetsen"))) {
                return Err(format!("\"{bad}\" is geen sneltoets. Wel: global_hotkey_enabled, hotkey_dhcp, hotkey_static."));
            }
            crate::commands::hotkeys::check(&changes)?;
            // Een sneltoets geldt in elk programma, dus de gebruiker zegt er zelf ja op.
            (Call::Hotkeys(changes), true)
        }
        _ => {
            if let Some(card) = card(path, "dhcp") {
                (Call::SetDhcp(card), true)
            } else if let Some(card) = card(path, "vernieuw") {
                (Call::Renew(card), true)
            } else if let Some(card) = card(path, "adres") {
                only(value, path, &["adres", "ondanks_conflict"])?;
                let ip = value.get("adres").and_then(Value::as_str).map(str::to_string);
                (Call::SetStatic { card, ip: ipv4(&ip.map_or_else(text, Ok)?)? }, true)
            } else if let Some(name) = path.strip_prefix("instelling/") {
                match field(name) {
                    None => return Err(unknown_field(name)),
                    Some(Field::Window) => return Err(window_only(name)),
                    Some(Field::Via(other)) => return Err(format!("{name} gaat via het pad \"{other}\".")),
                    Some(kind) => (Call::ChangeSettings(Map::from_iter([(name.to_string(), value.clone())]), Map::new()), kind == Field::Drastic),
                }
            } else {
                return Err(format!("Onbekend pad \"{path}\". Schrijven kan: {}.", WRITE_PATHS.join(", ")));
            }
        }
    })
}

/// Een tool uitvoeren. Fouten komen terug als `{"fout": ...}`, met uitleg.
pub fn run(tool: &str, args: &Value, lan: &dyn Lan) -> Value {
    let outcome = match tool {
        "lan_start" => Ok(start(lan)),
        "lan_lees" => list(args, "paden").map(|paths| look(&paths, lan)),
        "lan_doe" => list(args, "stappen").and_then(|steps| steps_run(&steps, args, lan)),
        "lan_scan" => scan(args, lan),
        other => Err(format!("Onbekende tool \"{other}\". Wel: lan_start, lan_lees, lan_doe, lan_scan.")),
    };
    clean(outcome.unwrap_or_else(|e| json!({ "fout": e })))
}

fn list(args: &Value, key: &str) -> Result<Vec<Value>, String> {
    let items = args.get(key).and_then(Value::as_array).ok_or_else(|| format!("\"{key}\" moet een rij zijn."))?;
    if items.is_empty() || items.len() > MOST {
        return Err(format!("\"{key}\" heeft 1 tot {MOST} regels."));
    }
    Ok(items.clone())
}

fn start(lan: &dyn Lan) -> Value {
    let paths = ["versie", "kaarten", "stand", "instellingen", "ongedaan", "dhcp/stand", "hotspot/kaarten", "autostart"];
    let paths: Vec<Value> = paths.iter().map(|p| json!(p)).collect();
    json!({ "gids": super::tools::guide(), "stand": look(&paths, lan) })
}

fn look(paths: &[Value], lan: &dyn Lan) -> Value {
    let mut out = Map::new();
    for path in paths {
        let Some(path) = path.as_str() else {
            out.insert(path.to_string(), json!({ "fout": "een pad is tekst" }));
            continue;
        };
        let value = if path == "versie" { Ok(json!(lan.version())) } else { read(path).and_then(|call| lan.run(call)) };
        let value = value.map(|v| shown(path, v));
        out.insert(path.into(), value.unwrap_or_else(|e| json!({ "fout": e })));
    }
    Value::Object(out)
}

/// Wat er van een gelezen waarde naar buiten gaat: nergens een wachtwoord (Adviseur L1), en bij
/// `instelling/<veld>` alleen dat veld.
fn shown(path: &str, value: Value) -> Value {
    let mut value = hidden(&value);
    if let Some(all) = value.as_object_mut().filter(|_| path == "instellingen") {
        for (name, kind) in FIELDS {
            if *kind == Field::Window && *name != "version" {
                all.remove(*name);
            }
        }
    }
    match path.strip_prefix("instelling/") {
        Some(name) => value.get(name).cloned().unwrap_or(Value::Null),
        None => value,
    }
}

/// Eerst alles nakijken: een fout in stap drie zet niet eerst stap een en twee door.
fn plan(steps: &[Value]) -> Result<Vec<(String, Value, Call, bool)>, String> {
    let mut plan = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let path = step.get("pad").and_then(Value::as_str).ok_or_else(|| format!("Stap {}: \"pad\" ontbreekt.", i + 1))?;
        only(step, &format!("Stap {}", i + 1), &["pad", "waarde", "bevestig"])?;
        let value = step.get("waarde").cloned().unwrap_or(Value::Null);
        let (call, drastic) = write(path, &value).map_err(|e| format!("Stap {}: {e}", i + 1))?;
        if drastic && step.get("bevestig").and_then(Value::as_bool) != Some(true) {
            return Err(format!("Stap {} ({path}) verandert het netwerk of een bescherming. Zet er \"bevestig\": true bij als de gebruiker dit wil; T8-Lan vraagt het dan nog in het venster.", i + 1));
        }
        plan.push((path.to_string(), value, call, drastic));
    }
    Ok(plan)
}

fn steps_run(steps: &[Value], args: &Value, lan: &dyn Lan) -> Result<Value, String> {
    let plan = plan(steps)?;
    // Ook dit eerst: een assistent die niets terugleest, denkt dat het klopt.
    let after = match args.get("daarna") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) if a.len() <= MOST => a.clone(),
        Some(_) => return Err(format!("\"daarna\" moet een rij van hooguit {MOST} paden zijn. Er is nog niets gedaan.")),
    };
    let (mut done, mut failure) = (Vec::new(), None);
    let total = plan.len();
    let any_drastic = plan.iter().any(|(_, _, _, drastic)| *drastic);
    for (path, value, call, drastic) in plan {
        // De gebruiker en het logboek lezen wat er echt gebeurt, niet de tekst van de assistent.
        let mut call = call;
        let what = match question(&mut call, &value, lan) {
            Ok(what) => what,
            Err(why) => {
                failure = Some(json!({ "pad": path, "fout": why }));
                break;
            }
        };
        if drastic && !lan.allowed(&what) {
            failure = Some(json!({ "pad": path, "fout": "De gebruiker zei nee in het venster van T8-Lan (of gaf geen antwoord)." }));
            lan.note(&format!("MCP: {what} Geweigerd in het venster."));
            break;
        }
        // Het ja geldt voor wat de vraag toonde. Bij een instelling kijkt het opslaan zelf.
        if matches!(call, Call::Undo | Call::Redo | Call::HotspotStart) && question(&mut call, &value, lan).as_ref() != Ok(&what) {
            failure = Some(json!({ "pad": path, "fout": "Dit is intussen veranderd in het venster; er is niets gedaan. Lees de stand opnieuw." }));
            lan.note(&format!("MCP: {what} Niet gedaan, want het was intussen veranderd."));
            break;
        }
        match lan.run(call) {
            Ok(_) => {
                lan.note(&format!("MCP: {what} Gedaan."));
                done.push(json!(path));
            }
            Err(e) => {
                lan.note(&format!("MCP: {what} Mislukt."));
                failure = Some(json!({ "pad": path, "fout": e }));
                break;
            }
        }
    }
    let mut out = json!({ "gedaan": done, "stappen": total });
    if any_drastic {
        out["vragen_in_venster"] = json!(lan.asks());
    }
    if let Some(f) = failure {
        out["fout"] = f;
    }
    if !after.is_empty() {
        out["daarna"] = look(&after, lan);
    }
    Ok(out)
}

/// De zin voor de vraag en het logboek, of waarom de stap niet door kan. Vlak voor de stap gebouwd,
/// dus na de stappen ervoor.
fn question(call: &mut Call, value: &Value, lan: &dyn Lan) -> Result<String, String> {
    match call {
        // Adviseur R-a: de vraag toont alles wat er verandert, of de stap gaat niet door.
        Call::ChangeSettings(m, was) => {
            let now = lan.run(Call::Settings).map_err(|e| format!("De huidige instellingen zijn niet te lezen: {e}"))?;
            // Wat de vraag toont, moet bij het ja nog zo zijn (kanttekening Adviseur).
            *was = m.keys().filter_map(|k| now.get(k).map(|v| (k.clone(), v.clone()))).collect();
            let mut all = Vec::new();
            for (name, new) in m.iter() {
                changes(name, now.get(name).unwrap_or(&Value::Null), new, &mut all);
            }
            let what = if all.is_empty() {
                say!("Instelling {n} opslaan; er verandert niets.", "Save setting {n}; nothing changes.", n = short(&m.keys().cloned().collect::<Vec<_>>().join(", "), 64))
            } else {
                say!("Instelling wijzigen: {w}.", "Change setting: {w}.", w = all.join("; "))
            };
            if what.chars().count() > LINE {
                lan.note(&short(&say!("MCP: een wijziging van {n} geweigerd, te groot om in de vraag te tonen.", "MCP: a change of {n} refused, too large to show in the question.", n = m.keys().cloned().collect::<Vec<_>>().join(", ")), LINE));
                return Err(format!("Deze stap verandert te veel tegelijk om de gebruiker in het venster te tonen ({} wijzigingen, {} tekens, hooguit {LINE}). Verander minder velden per stap: geef het hele veld zoals het nu is, met een of twee waarden anders.", all.len(), what.chars().count()));
            }
            Ok(what)
        }
        Call::HotspotStart => Ok(hotspot(lan.run(Call::Settings)?.get("dhcp").unwrap_or(&Value::Null))),
        Call::Undo | Call::Redo => {
            let key = if *call == Call::Undo { "terug" } else { "opnieuw" };
            back(lan.run(Call::UndoRedo)?.get(key).unwrap_or(&Value::Null))
                .ok_or_else(|| "Er is niets om terug te zetten of opnieuw te doen.".into())
        }
        // Zoals de knop: gebruikt een ander apparaat het adres al, dan eerst de gebruiker. Zonder
        // "ondanks_conflict" een fout met uitleg; met, staat het in de vraag (Adviseur R-b).
        Call::SetStatic { ip, .. } => {
            let ip = ip.clone();
            let what = describe(call);
            let Some(mac) = lan.run(Call::Conflict(ip.clone())).ok().and_then(|m| m.as_str().map(str::to_string)) else { return Ok(what) };
            if value.get("ondanks_conflict").and_then(Value::as_bool) != Some(true) {
                return Err(format!("Een ander apparaat ({mac}) gebruikt {ip} al. Kies een ander adres, of geef als de gebruiker het toch wil {{\"adres\": \"{ip}\", \"ondanks_conflict\": true}}."));
            }
            Ok(short(&say!(
                "{what} LET OP: een ander apparaat ({mac}) gebruikt dit adres al; dan werken beide slecht.",
                "{what} WARNING: another device ({mac}) already uses this address; both will work badly."
            ), LINE))
        }
        _ => Ok(describe(call)),
    }
}

fn scan(args: &Value, lan: &dyn Lan) -> Result<Value, String> {
    let call = match args.get("soort").and_then(Value::as_str) {
        Some("apparaten") => {
            let card = args.get("kaart").and_then(Value::as_str).ok_or("lan_scan apparaten wil \"kaart\": de naam van de kaart.")?;
            Call::Scan { card: card.into(), target: args.get("doel").and_then(Value::as_str).map(str::to_string) }
        }
        Some("ping") => {
            // Alleen een adres in cijfers: een naam laat Windows buiten het netwerk zoeken (Adviseur L-a).
            let target = args.get("doel").and_then(Value::as_str).ok_or("lan_scan ping wil \"doel\": een IPv4-adres.")?;
            let target = ipv4(target)?;
            let times = args.get("keer").and_then(Value::as_u64).unwrap_or(4).clamp(1, u64::from(PING_MOST)) as u32;
            Call::Ping { target, times }
        }
        _ => return Err("lan_scan wil \"soort\": \"apparaten\" of \"ping\".".into()),
    };
    let what = describe(&call);
    let result = lan.run(call);
    lan.note(&format!("MCP: {what} {}", if result.is_ok() { "Gedaan." } else { "Mislukt." }));
    result
}

/// Tekst van buiten (namen van wifi en apparaten) kan van iedereen komen: geen stuurtekens, niet
/// eindeloos lang (Adviseur L3).
pub fn clean(value: Value) -> Value {
    match value {
        Value::String(s) => Value::String(short(&s, LONGEST_TEXT)),
        Value::Array(a) => Value::Array(a.into_iter().map(clean).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, clean(v))).collect()),
        other => other,
    }
}
