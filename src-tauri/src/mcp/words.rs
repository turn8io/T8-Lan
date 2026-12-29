//! Wat de gebruiker en het logboek over een stap te lezen krijgen: een gewone zin, gebouwd uit de
//! ontlede opdracht, nooit de ruwe tekst van de assistent (Adviseur M-b). Tekst die toch van de
//! assistent komt (een kaartnaam, een instelling) wordt geschoond en begrensd.

use super::lan::Call;
use serde_json::Value;

/// Langste stuk tekst van de assistent in een zin.
const PIECE: usize = 64;
/// Langste zin in de vraag of het logboek.
pub const LINE: usize = 300;

/// Mag in tekst die de gebruiker leest: geen stuurtekens en geen onzichtbare tekens, want
/// die laten een zin anders lezen dan hij is (Adviseur R-c).
pub fn visible(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}'
            | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{E0000}'..='\u{E01EF}')
}

/// Alleen zichtbare tekens en niet eindeloos lang. Ook voor de kaartnaam in een pad.
pub fn short(text: &str, most: usize) -> String {
    let clean: String = text.chars().filter(|c| visible(*c)).collect();
    if clean.chars().count() <= most {
        return clean;
    }
    clean.chars().take(most).collect::<String>() + "…"
}

/// Een instelling als korte tekst, zonder wachtwoord.
fn setting(value: &Value) -> String {
    short(&hidden(value).to_string(), PIECE * 2)
}

/// De naam van een veld waar een wachtwoord in staat.
fn secret(name: &str) -> bool {
    name.contains("password") || name.contains("wachtwoord")
}

/// Een kopie zonder wachtwoorden, hoe diep ook.
pub fn hidden(value: &Value) -> Value {
    match value {
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| (k.clone(), if secret(k) { secret_shown(v) } else { hidden(v) }))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(hidden).collect()),
        other => other.clone(),
    }
}

/// Alleen of er een wachtwoord is (Adviseur L1).
fn secret_shown(value: &Value) -> Value {
    let set = value.as_str().is_some_and(|p| !p.is_empty());
    Value::String(if set { "(gezet)" } else { "(leeg)" }.into())
}

/// Wat een instelling echt verandert ten opzichte van nu, per veld oud en nieuw (Adviseur R-a).
/// De instelling vervangt het hele veld, dus ook wat de assistent weglaat telt mee. Niets ingekort:
/// past de zin niet in de vraag, dan weigert de aanroeper de stap.
pub fn changes(name: &str, old: &Value, new: &Value, out: &mut Vec<String>) {
    match (old, new) {
        (Value::Object(o), Value::Object(n)) => {
            let keys: std::collections::BTreeSet<&String> = o.keys().chain(n.keys()).collect();
            for k in keys {
                changes(&format!("{name}.{k}"), o.get(k).unwrap_or(&Value::Null), n.get(k).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(o), Value::Array(n)) => {
            for i in 0..o.len().max(n.len()) {
                changes(&format!("{name}[{}]", i + 1), o.get(i).unwrap_or(&Value::Null), n.get(i).unwrap_or(&Value::Null), out);
            }
        }
        _ if old == new => {}
        _ => {
            let shown = |v: &Value| match v {
                _ if secret(name) => say!("(verborgen)", "(hidden)"),
                Value::Null => say!("(niets)", "(nothing)"),
                v => hidden(v).to_string(),
            };
            let line = say!("{name} van {old} naar {new}", "{name} from {old} to {new}", old = shown(old), new = shown(new));
            out.push(line.chars().filter(|c| visible(*c)).collect());
        }
    }
}

/// Hotspot starten: alles wat er uit de instellingen meegaat, behalve het wachtwoord.
pub fn hotspot(dhcp: &Value) -> String {
    let text = |key: &str| dhcp.get(key).and_then(Value::as_str).map(|v| short(v, PIECE));
    let on = |key: &str| dhcp.get(key).and_then(Value::as_bool) == Some(true);
    let (name, ip) = (text("hotspot_ssid").unwrap_or_default(), text("server_ip").unwrap_or_default());
    let card = text("hotspot_adapter").unwrap_or_else(|| say!("automatisch", "automatic"));
    let server = if on("hotspot_dhcp") { say!("met DHCP-server", "with DHCP server") } else { say!("zonder DHCP-server", "without DHCP server") };
    let internet = if on("hotspot_internet") { say!("internet delen AAN", "internet sharing ON") } else { say!("zonder internet delen", "without internet sharing") };
    short(&say!(
        "De wifi-hotspot \"{name}\" starten op adres {ip} (wifi-kaart: {card}), {server}, {internet}.",
        "Start the Wi-Fi hotspot \"{name}\" at address {ip} (WiFi card: {card}), {server}, {internet}."
    ), LINE)
}

/// Ongedaan maken of opnieuw doen: welke kaart, en wat het wordt. `None` als er niets te doen is.
pub fn back(to: &Value) -> Option<String> {
    let text = |key: &str| to.get(key).and_then(Value::as_str).map(|v| short(v, PIECE));
    let card = text("adapter_name")?;
    let address = if to.get("was_dhcp").and_then(Value::as_bool) == Some(true) {
        say!("automatisch adres (DHCP)", "an automatic address (DHCP)")
    } else {
        let part = |key: &str| text(key).unwrap_or_else(|| "-".into());
        let (ip, mask, gateway) = (part("ip"), part("subnet"), part("gateway"));
        say!("vast adres {ip}, masker {mask}, gateway {gateway}", "fixed address {ip}, mask {mask}, gateway {gateway}")
    };
    let servers: Vec<&str> = to.get("dns").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let dns = if servers.is_empty() { String::new() } else { format!(", DNS {}", servers.join(" ")) };
    Some(short(&say!("Kaart \"{card}\" terugzetten op {address}{dns}.", "Set card \"{card}\" back to {address}{dns}."), LINE))
}

/// Wat deze stap doet, in een zin.
pub fn describe(call: &Call) -> String {
    let card = |c: &str| short(c, PIECE);
    let line = match call {
        Call::SetDhcp(c) => say!("Kaart \"{c}\" op automatisch adres (DHCP) zetten.", "Set card \"{c}\" to an automatic address (DHCP).", c = card(c)),
        Call::Renew(c) => say!("Kaart \"{c}\" een nieuw DHCP-adres laten vragen.", "Let card \"{c}\" ask for a new DHCP address.", c = card(c)),
        Call::SetStatic { card: c, ip } => say!("Kaart \"{c}\" op vast adres {ip} zetten.", "Set card \"{c}\" to fixed address {ip}.", c = card(c), ip = short(ip, 15)),
        Call::DhcpStart { card: c, beside_rival: false } => say!("De DHCP-server starten op kaart \"{c}\".", "Start the DHCP server on card \"{c}\".", c = card(c)),
        Call::DhcpStart { card: c, beside_rival: true } => say!(
            "De DHCP-server starten op kaart \"{c}\", OOK als er al een andere DHCP-server is. Dat legt het netwerk vaak plat.",
            "Start the DHCP server on card \"{c}\", EVEN IF another DHCP server is present. That often breaks the network.",
            c = card(c)
        ),
        Call::DhcpStop => say!("De DHCP-server stoppen.", "Stop the DHCP server."),
        Call::HotspotStop => say!("De wifi-hotspot stoppen.", "Stop the Wi-Fi hotspot."),
        Call::HotspotInternet(true) => say!("Internet delen via de hotspot.", "Share internet through the hotspot."),
        Call::HotspotInternet(false) => say!("Internet delen via de hotspot stoppen.", "Stop sharing internet through the hotspot."),
        Call::SetAutostart(true) => say!("T8-Lan laten meestarten met Windows.", "Start T8-Lan with Windows."),
        Call::SetAutostart(false) => say!("T8-Lan niet meer laten meestarten met Windows.", "Stop starting T8-Lan with Windows."),
        Call::SsidWatcher(true) => say!("Automatisch wisselen per wifi-netwerk aanzetten.", "Turn on switching per Wi-Fi network."),
        Call::SsidWatcher(false) => say!("Automatisch wisselen per wifi-netwerk uitzetten.", "Turn off switching per Wi-Fi network."),
        Call::Hotkeys(m) => {
            let all: Vec<String> = m.iter().map(|(k, v)| format!("{} = {}", short(k, PIECE), setting(v))).collect();
            say!("Instelling wijzigen: {what}.", "Change setting: {what}.", what = all.join(", "))
        }
        Call::Scan { card: c, target } => say!(
            "Apparaten zoeken via kaart \"{c}\" ({t}).", "Search devices via card \"{c}\" ({t}).",
            c = card(c), t = target.as_deref().map_or_else(|| say!("hele netwerk", "whole network"), |t| short(t, PIECE))
        ),
        Call::Ping { target, times } => say!("{target} {times} keer pingen.", "Ping {target} {times} times.", target = short(target, PIECE), times = times),
        // Lezen komt nooit in een vraag of het logboek; de rest zegt `question` in paths.rs zelf.
        _ => say!("Een stap in T8-Lan.", "A step in T8-Lan."),
    };
    short(&line, LINE)
}
