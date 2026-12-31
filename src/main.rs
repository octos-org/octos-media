#![forbid(unsafe_code)]

mod bridge;
mod mcp;

use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use eyre::{Result, eyre};
use serde_json::{Value, json};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "octos-media",
    version,
    about = "Pure-Rust StoryTold Media CLI & MCP server (FilmCraft, SoundCraft, EffectCraft)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run MCP server over stdio (JSON-RPC 2.0)
    Mcp {
        #[arg(long, env = "OCTOS_SESSION_WORKSPACE")]
        workspace: Option<PathBuf>,
    },
    /// Run MCP server over HTTP (POST /mcp)
    Serve {
        #[arg(long, default_value = "127.0.0.1:8788")]
        bind: String,
        #[arg(long, env = "OCTOS_SESSION_WORKSPACE")]
        workspace: Option<PathBuf>,
    },
    /// Check health and command counts of all embedded pure-Rust media engines
    Doctor {
        #[arg(long, env = "OCTOS_SESSION_WORKSPACE")]
        workspace: Option<PathBuf>,
    },
    /// Run FilmCraft video NLE tool via JSON stdin/stdout
    FilmcraftTool {
        #[arg(long, env = "OCTOS_SESSION_WORKSPACE")]
        workspace: Option<PathBuf>,
    },
    /// Run SoundCraft audio DAW tool via JSON stdin/stdout
    SoundcraftTool {
        #[arg(long, env = "OCTOS_SESSION_WORKSPACE")]
        workspace: Option<PathBuf>,
    },
    /// Run EffectCraft motion-graphics tool via JSON stdin/stdout
    EffectcraftTool {
        #[arg(long, env = "OCTOS_SESSION_WORKSPACE")]
        workspace: Option<PathBuf>,
    },
}

fn resolve_workspace(ws: Option<PathBuf>) -> Result<PathBuf> {
    match ws {
        Some(p) => Ok(p),
        None => std::env::current_dir().map_err(|e| eyre!("cannot resolve cwd: {e}")),
    }
}

fn read_stdin_json() -> Result<Value> {
    let mut buf = String::new();
    std::io::stdin().read_to_string(&mut buf)?;
    let trimmed = buf.trim();
    if trimmed.is_empty() {
        return Ok(json!({ "action": "doctor" }));
    }
    serde_json::from_str(trimmed).map_err(|e| eyre!("invalid JSON on stdin: {e}"))
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    match cli.command {
        Commands::Mcp { workspace } => {
            let ws = resolve_workspace(workspace)?;
            let server = Arc::new(mcp::McpServer::new(ws));
            mcp::serve_stdio(server).await?;
        }
        Commands::Serve { bind, workspace } => {
            let ws = resolve_workspace(workspace)?;
            let server = Arc::new(mcp::McpServer::new(ws));
            mcp::serve_http(server, &bind).await?;
        }
        Commands::Doctor { workspace } => {
            let ws = resolve_workspace(workspace)?;
            let report = json!({
                "filmcraft": bridge::run_filmcraft_cli(&ws, json!({ "action": "doctor" }))?,
                "soundcraft": bridge::run_soundcraft_cli(&ws, json!({ "action": "doctor" }))?,
                "effectcraft": bridge::run_effectcraft_cli(&ws, json!({ "action": "doctor" }))?,
            });
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::FilmcraftTool { workspace } => {
            let ws = resolve_workspace(workspace)?;
            let args = read_stdin_json()?;
            let out = bridge::run_filmcraft_cli(&ws, args)?;
            println!("{}", serde_json::to_string(&out)?);
        }
        Commands::SoundcraftTool { workspace } => {
            let ws = resolve_workspace(workspace)?;
            let args = read_stdin_json()?;
            let out = bridge::run_soundcraft_cli(&ws, args)?;
            println!("{}", serde_json::to_string(&out)?);
        }
        Commands::EffectcraftTool { workspace } => {
            let ws = resolve_workspace(workspace)?;
            let args = read_stdin_json()?;
            let out = bridge::run_effectcraft_cli(&ws, args)?;
            println!("{}", serde_json::to_string(&out)?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mcp_lists_all_three_media_craft_tools() {
        let dir = std::env::temp_dir();
        let server = mcp::McpServer::new(dir);
        let init = server
            .handle_message(
                json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            )
            .await
            .expect("init response");
        assert_eq!(init["result"]["serverInfo"]["name"], "octos-media");

        let list = server
            .handle_message(
                json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }),
            )
            .await
            .expect("tools/list response");
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(
            names,
            vec!["filmcraft_tool", "soundcraft_tool", "effectcraft_tool"]
        );
    }
}
