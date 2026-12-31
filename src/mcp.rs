use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use eyre::Result;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tracing::{error, info};

use crate::bridge;

const PROTOCOL_VERSION: &str = "2025-03-26";

pub struct McpServer {
    workspace: PathBuf,
}

impl McpServer {
    pub fn new(workspace: PathBuf) -> Self {
        Self { workspace }
    }

    pub fn tool_definitions() -> Value {
        json!([
            bridge::filmcraft_tool_definition(),
            bridge::soundcraft_tool_definition(),
            bridge::effectcraft_tool_definition(),
        ])
    }

    pub async fn handle_message(&self, msg: Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

        if id.is_none() || method.starts_with("notifications/") {
            return None;
        }
        let id = id.unwrap();

        match method {
            "initialize" => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": {
                        "name": "octos-media",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            })),
            "ping" => Some(json!({ "jsonrpc": "2.0", "id": id, "result": {} })),
            "tools/list" => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": Self::tool_definitions() }
            })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let workspace = self.workspace.clone();
                let result =
                    tokio::task::spawn_blocking(move || call_tool_sync(&workspace, &name, args))
                        .await
                        .unwrap_or_else(|e| {
                            json!({
                                "content": [{ "type": "text", "text": format!("tool worker join error: {e}") }],
                                "isError": true
                            })
                        });
                Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
            }
            _ => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {method}") }
            })),
        }
    }
}

fn call_tool_sync(workspace: &Path, name: &str, args: Value) -> Value {
    match name {
        "filmcraft_tool" => bridge::filmcraft_mcp_result(workspace, args),
        "soundcraft_tool" => bridge::soundcraft_mcp_result(workspace, args),
        "effectcraft_tool" => bridge::effectcraft_mcp_result(workspace, args),
        other => json!({
            "content": [{ "type": "text", "text": format!("unknown tool: {other}") }],
            "isError": true
        }),
    }
}

pub async fn serve_stdio(server: Arc<McpServer>) -> Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                stdout.write_all(err.to_string().as_bytes()).await?;
                stdout.write_all(b"\n").await?;
                stdout.flush().await?;
                continue;
            }
        };
        if let Some(resp) = server.handle_message(msg).await {
            stdout.write_all(resp.to_string().as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

pub async fn serve_http(server: Arc<McpServer>, bind: &str) -> Result<()> {
    let app = Router::new()
        .route("/mcp", post(http_mcp))
        .route("/health", get(|| async { "ok" }))
        .with_state(server);

    let listener = tokio::net::TcpListener::bind(bind).await?;
    info!(bind = %bind, "octos-media HTTP MCP server listening on POST /mcp");
    if let Err(e) = axum::serve(listener, app).await {
        error!(error = %e, "HTTP MCP server exited");
    }
    Ok(())
}

async fn http_mcp(
    State(server): State<Arc<McpServer>>,
    Json(msg): Json<Value>,
) -> (StatusCode, Json<Value>) {
    match server.handle_message(msg).await {
        Some(resp) => (StatusCode::OK, Json(resp)),
        None => (StatusCode::ACCEPTED, Json(json!({}))),
    }
}
