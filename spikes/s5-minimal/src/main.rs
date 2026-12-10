//! Spike S5b: minimal synchronous MCP stdio server (newline-delimited JSON-RPC 2.0),
//! no async runtime. Implements initialize, ping, tools/list, tools/call.
use serde_json::{Value, json};
use std::io::{BufRead, Write};

const PROTOCOL: &str = "2025-06-18";

fn tools() -> Value {
    json!([{
        "name": "rost_context",
        "description": "Ranked, byte-capped code context for search terms. Lexical matching, not semantic.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "Search terms: identifiers, file-name words, domain terms"},
                "max_bytes": {"type": "integer", "minimum": 256, "description": "Hard output byte cap"}
            },
            "required": ["query"],
            "additionalProperties": false
        }
    }])
}

fn handle(method: &str, params: &Value) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL);
            Ok(json!({
                "protocolVersion": requested,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "rost", "version": "0.0.0"},
                "instructions": "Repository facts. Matching is lexical; pass identifiers and keywords."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            if name != "rost_context" {
                return Err((-32602, format!("unknown tool: {name}")));
            }
            let Some(query) = args.get("query").and_then(Value::as_str) else {
                return Ok(json!({"isError": true, "content": [{"type": "text", "text": "missing required argument: query"}]}));
            };
            let max = args.get("max_bytes").and_then(Value::as_u64).unwrap_or(16384).min(28000);
            let body = json!({"schema": "rost.context/1", "query": query, "limits": {"max_bytes": max}, "result": {"items": []}});
            Ok(json!({"content": [{"type": "text", "text": body.to_string()}]}))
        }
        _ => Err((-32601, format!("method not found: {method}"))),
    }
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() || line.len() > 1 << 20 {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let _ = writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}}));
                continue;
            }
        };
        let Some(id) = msg.get("id").cloned() else { continue }; // notification: no response
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let resp = match handle(method, &params) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        };
        let _ = writeln!(out, "{resp}");
        let _ = out.flush();
    }
}
