use std::path::Path;

use base64::Engine as _;
use eyre::{Result, eyre};
use octos_effectcraft::EffectcraftRuntime;
use octos_filmcraft::FilmcraftRuntime;
use octos_soundcraft::SoundcraftRuntime;
use serde_json::{Value, json};

const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

pub fn filmcraft_tool_definition() -> Value {
    json!({
        "name": "filmcraft_tool",
        "description": "Pure-Rust FilmCraft nonlinear video editor (zero ffmpeg). Each `action: \"run\"` executes in a fresh stateless session: pass `import` / `open`, chain `file.newSequence`, `timeline.place`, `graphics.newText`, `file.exportMedia` (waits synchronously by default), `file.exportFrame`, and `render_frames` in ONE call.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["doctor", "commands", "describe", "inspect", "render_frame", "run"],
                    "description": "Operation to execute."
                },
                "filter": { "type": "string", "description": "Substring filter for `commands`." },
                "enabled_only": { "type": "boolean" },
                "command": { "type": "string", "description": "Command id for `describe`." },
                "open": { "type": "string", "description": "Workspace-relative project path to open." },
                "import": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Workspace-relative media paths (MP4/MOV/WAV/PNG/…) to import before `steps`."
                },
                "steps": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "command": { "type": "string" },
                            "params": { "type": "object" }
                        }
                    },
                    "description": "Ordered FilmCraft engine commands."
                },
                "stop_on_error": { "type": "boolean" },
                "save": { "type": "string", "description": "Workspace-relative path to save project." },
                "seconds": { "type": "number", "description": "Timeline timestamp in seconds for `render_frame`." },
                "render_frames": {
                    "type": "array",
                    "items": { "type": "number" },
                    "description": "Up to 4 timeline timestamps (seconds) to render and return inline."
                },
                "max_side": { "type": "integer", "description": "Max pixel dimension for rendered frame PNG (default 960)." },
                "output": { "type": "string", "description": "Optional workspace-relative PNG output path for `render_frame`." }
            },
            "required": ["action"]
        }
    })
}

pub fn soundcraft_tool_definition() -> Value {
    json!({
        "name": "soundcraft_tool",
        "description": "Pure-Rust SoundCraft digital audio workstation (DAW, zero ffmpeg/sox). Each `action: \"run\"` executes in a fresh stateless session: chain `track.new`, `file.import_audio`, `midi.new_clip` / `midi.note_add`, `audiosuite.process`, and `file.bounce_mix` in ONE call.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["doctor", "commands", "describe", "inspect", "run"],
                    "description": "Operation to execute."
                },
                "filter": { "type": "string", "description": "Substring filter for `commands`." },
                "command": { "type": "string", "description": "Command id for `describe`." },
                "open": { "type": "string", "description": "Workspace-relative session path to open." },
                "detail": { "type": "string", "enum": ["summary", "full"] },
                "steps": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "command": { "type": "string" },
                            "params": { "type": "object" }
                        }
                    },
                    "description": "Ordered SoundCraft engine commands."
                },
                "stop_on_error": { "type": "boolean" },
                "save": { "type": "string", "description": "Workspace-relative session output path." }
            },
            "required": ["action"]
        }
    })
}

pub fn effectcraft_tool_definition() -> Value {
    json!({
        "name": "effectcraft_tool",
        "description": "Pure-Rust EffectCraft motion-graphics and compositing engine. Each `action: \"run\"` executes in a fresh stateless session: chain `comp.new`, `layer.newSolid` / `layer.newShape` / `layer.newText`, `prop.addKey`, `file.exportLottie` / `renderQueue.*`, and `render_frames` in ONE call.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["doctor", "commands", "describe", "inspect", "render_frame", "run"],
                    "description": "Operation to execute."
                },
                "filter": { "type": "string", "description": "Substring filter for `commands`." },
                "command": { "type": "string", "description": "Command id for `describe`." },
                "open": { "type": "string", "description": "Workspace-relative project path to open." },
                "comp": { "description": "Composition name or item id for rendering." },
                "time": { "type": "number", "description": "Timestamp in seconds for `render_frame`." },
                "steps": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "command": { "type": "string" },
                            "params": { "type": "object" }
                        }
                    }
                },
                "stop_on_error": { "type": "boolean" },
                "save": { "type": "string" },
                "render_frames": {
                    "type": "array",
                    "items": { "type": "number" },
                    "description": "Up to 4 timestamps (seconds) to render and return inline."
                },
                "max_side": { "type": "integer" },
                "output": { "type": "string" }
            },
            "required": ["action"]
        }
    })
}

fn run_on_worker<T: Send + 'static>(
    name: &'static str,
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let handle = std::thread::Builder::new()
        .name(name.into())
        .stack_size(WORKER_STACK_BYTES)
        .spawn(
            move || match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
                Ok(res) => res,
                Err(payload) => {
                    let msg = payload
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_string())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "internal panic".into());
                    Err(eyre!("{name} panicked: {msg}"))
                }
            },
        )
        .map_err(|e| eyre!("failed to spawn {name} worker: {e}"))?;
    handle
        .join()
        .map_err(|_| eyre!("{name} worker thread terminated unexpectedly"))?
}

type InlineImage = (String, String, Vec<u8>);

fn mcp_result_with_images(res: Result<(Value, Vec<InlineImage>)>) -> Value {
    match res {
        Ok((val, media)) => {
            let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
            let mut content = vec![json!({ "type": "text", "text": text })];
            for (_label, mime, bytes) in media {
                content.push(json!({
                    "type": "image",
                    "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                    "mimeType": mime
                }));
            }
            json!({ "content": content, "isError": false })
        }
        Err(e) => json!({
            "content": [{ "type": "text", "text": e.to_string() }],
            "isError": true
        }),
    }
}

pub fn run_filmcraft_cli(workspace: &Path, args: Value) -> Result<Value> {
    let ws = workspace.to_path_buf();
    let out = run_on_worker("filmcraft", move || {
        FilmcraftRuntime::new(ws)?.execute(&args)
    })?;
    let media_meta: Vec<Value> = out
        .model_media
        .iter()
        .map(|m| json!({ "path": m.path, "mime_type": m.mime_type, "bytes": m.bytes.len() }))
        .collect();
    Ok(json!({
        "success": true,
        "result": out.result,
        "model_media": media_meta
    }))
}

pub fn filmcraft_mcp_result(workspace: &Path, args: Value) -> Value {
    let ws = workspace.to_path_buf();
    let res = run_on_worker("filmcraft", move || {
        let out = FilmcraftRuntime::new(ws)?.execute(&args)?;
        let media = out
            .model_media
            .into_iter()
            .map(|m| (m.path, m.mime_type, m.bytes))
            .collect();
        Ok((out.result, media))
    });
    mcp_result_with_images(res)
}

pub fn run_soundcraft_cli(workspace: &Path, args: Value) -> Result<Value> {
    let ws = workspace.to_path_buf();
    let out = run_on_worker("soundcraft", move || {
        SoundcraftRuntime::new(ws)?.execute(&args)
    })?;
    Ok(json!({ "success": true, "result": out.result }))
}

pub fn soundcraft_mcp_result(workspace: &Path, args: Value) -> Value {
    let ws = workspace.to_path_buf();
    let res = run_on_worker("soundcraft", move || {
        let out = SoundcraftRuntime::new(ws)?.execute(&args)?;
        Ok((out.result, Vec::new()))
    });
    mcp_result_with_images(res)
}

pub fn run_effectcraft_cli(workspace: &Path, args: Value) -> Result<Value> {
    let ws = workspace.to_path_buf();
    let out = run_on_worker("effectcraft", move || {
        EffectcraftRuntime::new(ws)?.execute(&args)
    })?;
    let media_meta: Vec<Value> = out
        .model_media
        .iter()
        .map(|m| json!({ "path": m.path, "mime_type": m.mime_type, "bytes": m.bytes.len() }))
        .collect();
    Ok(json!({
        "success": true,
        "result": out.result,
        "model_media": media_meta
    }))
}

pub fn effectcraft_mcp_result(workspace: &Path, args: Value) -> Value {
    let ws = workspace.to_path_buf();
    let res = run_on_worker("effectcraft", move || {
        let out = EffectcraftRuntime::new(ws)?.execute(&args)?;
        let media = out
            .model_media
            .into_iter()
            .map(|m| (m.path, m.mime_type, m.bytes))
            .collect();
        Ok((out.result, media))
    });
    mcp_result_with_images(res)
}
