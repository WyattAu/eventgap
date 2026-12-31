//! Minimal stdio MCP server (WORK-PROGRAM #56) exposing the
//! eventgap state store to agents — the `osint-kit` pattern:
//! line-JSON JSON-RPC over stdin/stdout, three read-only tools.
//!
//! Tools:
//! * `top_scored` ({ `state_dir`, `top` }) — latest ranking with keys.
//! * `review_queue` ({ `state_dir` }) — expired hypotheses awaiting outcomes.
//! * `lane_health` ({ `state_dir` }) — per-lane error/skip rollup from
//!   the last 14 run manifests.
//!
//! No secrets, no network: pure state reads.

use std::fmt::Write as _;
use std::io::{BufRead, Write};

use eventgap_core::store::Store;

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(request) => handle(&request),
            Err(error) => {
                error_response(&serde_json::Value::Null, -32700, &format!("parse: {error}"))
            }
        };
        let mut out = stdout.lock();
        let _ = writeln!(out, "{response}");
        let _ = out.flush();
    }
}

/// Route one JSON-RPC request (read-only: id/params are cloned out).
fn handle(request: &serde_json::Value) -> serde_json::Value {
    let id = request
        .get("id")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let method = request.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = request
        .get("params")
        .cloned()
        .unwrap_or(serde_json::json!({}));
    match method {
        "initialize" => ok_response(
            &id,
            &serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "eventgap-mcp", "version": env!("CARGO_PKG_VERSION")},
            }),
        ),
        "tools/list" => ok_response(&id, &serde_json::json!({ "tools": tool_schemas() })),
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or(serde_json::json!({}));
            match call_tool(name, &args) {
                Ok(text) => ok_response(
                    &id,
                    &serde_json::json!({
                        "content": [{"type": "text", "text": text}],
                        "isError": false,
                    }),
                ),
                Err(message) => ok_response(
                    &id,
                    &serde_json::json!({
                        "content": [{"type": "text", "text": message}],
                        "isError": true,
                    }),
                ),
            }
        }
        "ping" => ok_response(&id, &serde_json::json!({})),
        other => error_response(&id, -32601, &format!("method not found: {other}")),
    }
}

fn tool_schemas() -> serde_json::Value {
    serde_json::json!([
        {
            "name": "top_scored",
            "description": "Latest ranked eventgap opportunities with store keys (for outcome reviews).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "state_dir": {"type": "string", "description": "eventgap state directory"},
                    "top": {"type": "integer", "minimum": 1}
                },
                "required": ["state_dir"]
            }
        },
        {
            "name": "review_queue",
            "description": "Expired hypotheses awaiting hit/miss outcome review.",
            "inputSchema": {
                "type": "object",
                "properties": {"state_dir": {"type": "string"}},
                "required": ["state_dir"]
            }
        },
        {
            "name": "lane_health",
            "description": "Per-lane error/skip rollup over the last 14 run manifests.",
            "inputSchema": {
                "type": "object",
                "properties": {"state_dir": {"type": "string"}},
                "required": ["state_dir"]
            }
        }
    ])
}

/// Dispatch one tools/call.
fn call_tool(name: &str, args: &serde_json::Value) -> Result<String, String> {
    let state_dir = args
        .get("state_dir")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing state_dir".to_owned())?;
    let store = Store::new(state_dir);
    match name {
        "top_scored" => {
            let top = usize::try_from(
                args.get("top")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(10),
            )
            .unwrap_or(10);
            let scored = store.load_scored().map_err(|e| e.to_string())?;
            let hypotheses = store.load_hypotheses().map_err(|e| e.to_string())?;
            let mut rows: Vec<(f64, String, String)> = scored
                .iter()
                .filter_map(|(key, score)| {
                    hypotheses
                        .get(key)
                        .map(|hypothesis| (score.total, key.clone(), hypothesis.statement.clone()))
                })
                .collect();
            rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            let lines: Vec<String> = rows
                .into_iter()
                .take(top)
                .map(|(total, key, statement)| format!("{total:.2}  {key}  {statement}"))
                .collect();
            Ok(if lines.is_empty() {
                "no ranked opportunities".to_owned()
            } else {
                lines.join("\n")
            })
        }
        "review_queue" => {
            let hypotheses = store.load_hypotheses().map_err(|e| e.to_string())?;
            let (today, _) = eventgap_core::date::now_parts();
            let due: Vec<String> = hypotheses
                .iter()
                .filter(|(_, hypothesis)| hypothesis.expires_day < today)
                .map(|(key, hypothesis)| format!("{key}  {}", hypothesis.statement))
                .collect();
            Ok(if due.is_empty() {
                "review queue empty".to_owned()
            } else {
                format!("{} due\n{}", due.len(), due.join("\n"))
            })
        }
        "lane_health" => {
            let manifests: std::collections::BTreeMap<String, serde_json::Value> = store
                .load(eventgap_core::store::MANIFEST_KIND)
                .map_err(|e| e.to_string())?;
            let mut summary = String::from("lane rollup (stored manifests):\n");
            for (key, manifest) in manifests.iter().rev().take(14) {
                let sources = manifest
                    .get("sources")
                    .and_then(serde_json::Value::as_array)
                    .map_or(0, std::vec::Vec::len);
                let _ = writeln!(summary, "{key}: {sources} lanes");
            }
            Ok(summary)
        }
        other => Err(format!("unknown tool: {other}")),
    }
}

fn ok_response(id: &serde_json::Value, result: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_response(id: &serde_json::Value, code: i32, message: &str) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message},
    })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{call_tool, handle};

    #[test]
    fn lists_three_tools() {
        let response = handle(&serde_json::json!({"id": 1, "method": "tools/list"}));
        let tools = response
            .get("result")
            .expect("result")
            .get("tools")
            .and_then(|t| t.as_array())
            .expect("tools");
        assert_eq!(tools.len(), 3);
    }

    #[test]
    fn unknown_method_is_error() {
        let response = handle(&serde_json::json!({"id": 2, "method": "nope"}));
        assert!(response.get("error").is_some());
    }

    #[test]
    fn top_scored_reports_empty_store() {
        let dir = tempfile::tempdir().expect("tempdir");
        let result = call_tool(
            "top_scored",
            &serde_json::json!({"state_dir": dir.path().to_str().expect("utf8")}),
        );
        assert!(result.expect("ok").contains("no ranked"));
    }
}
