//! JSON-RPC 2.0 en MCP: de nieuwe specificatie (2026-07-28, zonder sessie, met `server/discover`)
//! en de oudere met `initialize`. Er is geen HTTP, dus de koppen `Mcp-Method` en `Mcp-Name` spelen
//! hier niet.

use super::lan::Lan;
use super::{paths, tools};
use serde_json::{json, Value};

/// Nieuwste eerst.
pub const VERSIONS: [&str; 4] = ["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26"];
/// Die met `initialize`: de nieuwste kent dat niet meer, dus die bieden we daar niet aan.
const WITH_INITIALIZE: &[&str] = VERSIONS.split_at(1).1;
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
/// De toollijst verandert alleen met een nieuwe versie van T8-Lan.
const TTL_MS: u64 = 60 * 60 * 1000;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const UNSUPPORTED_VERSION: i64 = -32022;

/// Een bericht van de assistent; het antwoord, of `None` bij een melding.
pub fn handle(raw: &[u8], lan: &dyn Lan) -> Option<Vec<u8>> {
    let answer = match serde_json::from_slice::<Value>(raw) {
        Err(_) => Some(error(Value::Null, PARSE_ERROR, "Dit is geen JSON.".into(), None)),
        Ok(Value::Array(_)) => Some(error(Value::Null, INVALID_REQUEST, "Een rij berichten tegelijk kan niet; stuur ze een voor een.".into(), None)),
        Ok(message) => one(&message, lan),
    };
    answer.map(|a| serde_json::to_vec(&a).unwrap_or_default())
}

fn one(message: &Value, lan: &dyn Lan) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str);
    // Een melding (geen id) krijgt nooit antwoord, ook niet als hij fout is.
    let id = id?;
    let Some(method) = method else {
        return Some(error(id, INVALID_REQUEST, "Er staat geen \"method\" in.".into(), None));
    };
    let params = message.get("params").cloned().unwrap_or(json!({}));
    if let Some(asked) = params.pointer(&format!("/_meta/{}", VERSION_KEY.replace('/', "~1"))).and_then(Value::as_str) {
        if !VERSIONS.contains(&asked) {
            let text = format!("Versie {asked} kent T8-Lan niet.");
            return Some(error(id, UNSUPPORTED_VERSION, text, Some(json!({ "supported": VERSIONS }))));
        }
    }
    let result = match method {
        "server/discover" => Ok(discover(lan)),
        "initialize" => Ok(initialize(&params, lan)),
        // De specificatie wil hier een leeg antwoord.
        "ping" => return Some(json!({ "jsonrpc": "2.0", "id": id, "result": {} })),
        "tools/list" => Ok(json!({ "tools": tools::list(), "ttlMs": TTL_MS, "cacheScope": "private" })),
        "tools/call" => call(&params, lan),
        other => return Some(error(id, NO_METHOD, format!("T8-Lan kent \"{other}\" niet. Wel: server/discover, initialize, tools/list, tools/call."), None)),
    };
    Some(match result {
        Ok(mut value) => {
            value["resultType"] = json!("complete");
            json!({ "jsonrpc": "2.0", "id": id, "result": value })
        }
        Err(text) => error(id, INVALID_PARAMS, text, None),
    })
}

fn about(lan: &dyn Lan) -> Value {
    json!({ "name": "t8-lan", "title": "T8-Lan", "version": lan.version() })
}

fn discover(lan: &dyn Lan) -> Value {
    json!({
        "supportedVersions": VERSIONS,
        "capabilities": { "tools": {} },
        "serverInfo": about(lan),
        "instructions": tools::INSTRUCTIONS,
    })
}

fn initialize(params: &Value, lan: &dyn Lan) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked.filter(|v| WITH_INITIALIZE.contains(v)).unwrap_or(WITH_INITIALIZE[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": about(lan),
        "instructions": tools::INSTRUCTIONS,
    })
}

fn call(params: &Value, lan: &dyn Lan) -> Result<Value, String> {
    let name = params.get("name").and_then(Value::as_str).ok_or("Er staat geen \"name\" in.")?;
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    if !args.is_object() {
        return Err("\"arguments\" moet een object zijn.".into());
    }
    let outcome = paths::run(name, &args, lan);
    let failed = outcome.get("fout").is_some();
    Ok(json!({
        "content": [{ "type": "text", "text": outcome.to_string() }],
        "structuredContent": outcome,
        "isError": failed,
    }))
}

fn error(id: Value, code: i64, message: String, data: Option<Value>) -> Value {
    let mut e = json!({ "code": code, "message": message });
    if let Some(data) = data {
        e["data"] = data;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": e })
}
