//! The Model Context Protocol, one message at a time: the same handler
//! serves the studio's `/mcp` address and `awra-studio mcp` (stdio).

use base64::Engine;
use serde_json::{json, Value};

use super::Reply;

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Answers a message (None: a notification). `client` takes the name the
/// client gives when it connects.
pub fn handle(msg: &Value, client: &mut String, call: &dyn Fn(&str, &Value, &str) -> Reply) -> Option<Value> {
    if let Some(batch) = msg.as_array() {
        let all: Vec<Value> = batch.iter().filter_map(|m| handle(m, client, call)).collect();
        return (!all.is_empty()).then_some(Value::Array(all));
    }
    let id = msg.get("id")?.clone();
    let method = msg["method"].as_str()?;
    let p = &msg["params"];
    let result = match method {
        "initialize" => {
            let info = &p["clientInfo"];
            if let Some(n) = info["title"].as_str().or(info["name"].as_str()) {
                *client = n.to_string();
            }
            let asked = p["protocolVersion"].as_str().unwrap_or("");
            json!({
                "protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[1]),
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "awra-studio", "title": "Awra Studio", "version": env!("CARGO_PKG_VERSION")},
                "instructions": super::GUIDE,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": super::tools_json()}),
        "tools/call" => {
            let Some(name) = p["name"].as_str() else { return Some(error(&id, -32602, "name attendu")) };
            if !studio_ai::tools::definitions().iter().any(|d| d.name == name) {
                return Some(error(&id, -32602, &format!("outil inconnu : {name}")));
            }
            let args = p.get("arguments").cloned().filter(|a| !a.is_null()).unwrap_or(json!({}));
            let r = call(name, &args, client);
            let mut content = vec![json!({"type": "text", "text": r.output})];
            for f in r.images() {
                if let Ok(b) = std::fs::read(&f) {
                    content.push(json!({"type": "image", "mimeType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(b)}));
                }
            }
            json!({"content": content, "isError": r.error})
        }
        _ => return Some(error(&id, -32601, &format!("méthode inconnue : {method}"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}
