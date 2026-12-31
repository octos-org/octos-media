#![forbid(unsafe_code)]

//! Pure-Rust headless SoundCraft DAW runtime embedded in `octos-media`.

use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use eyre::{Result, bail, eyre};
use serde_json::{Value, json};
use soundcraft_automation::{Backend as _, Headless};
use soundcraft_engine::Engine;
use soundcraft_engine::file_access::AutomationRoots;

pub const ENGINE_VERSION: &str = "soundcraft-git-2a0a21a";

/// Output of one `soundcraft_tool` execution.
#[derive(Debug, Clone)]
pub struct SoundcraftOutput {
    pub result: Value,
}

pub struct SoundcraftRuntime {
    canon_workspace: PathBuf,
}

impl SoundcraftRuntime {
    pub fn new(workspace: impl Into<PathBuf>) -> Result<Self> {
        let ws = workspace.into();
        let canon = ws
            .canonicalize()
            .map_err(|e| eyre!("invalid workspace {}: {e}", ws.display()))?;
        Ok(Self {
            canon_workspace: canon,
        })
    }

    pub fn execute(&self, request: &Value) -> Result<SoundcraftOutput> {
        let action = request
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("doctor");
        match action {
            "doctor" => Ok(SoundcraftOutput {
                result: self.action_doctor()?,
            }),
            "commands" => Ok(SoundcraftOutput {
                result: self.action_commands(request)?,
            }),
            "describe" => Ok(SoundcraftOutput {
                result: self.action_describe(request)?,
            }),
            "inspect" => Ok(SoundcraftOutput {
                result: self.action_inspect(request)?,
            }),
            "run" | "build" => Ok(SoundcraftOutput {
                result: self.action_run(request)?,
            }),
            other => bail!(
                "unknown soundcraft_tool action `{other}`; expected one of: \
                 doctor, commands, describe, inspect, run"
            ),
        }
    }

    fn new_headless(&self) -> Result<Headless> {
        let ws = self.canon_workspace.as_path();
        let roots = AutomationRoots::new(&[ws], &[ws])
            .map_err(|e| eyre!("cannot configure SoundCraft workspace confinement: {e}"))?;
        Ok(Headless::new(Engine::default())
            .without_window()
            .with_automation_roots(roots))
    }

    fn resolve_confined_read(&self, raw: &str) -> Result<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            bail!("empty path");
        }
        let candidate = PathBuf::from(trimmed);
        let joined = if candidate.is_absolute() {
            candidate
        } else {
            self.canon_workspace.join(candidate)
        };
        let canon = joined
            .canonicalize()
            .map_err(|e| eyre!("cannot read `{trimmed}`: {e}"))?;
        if !canon.starts_with(&self.canon_workspace) {
            bail!("path `{trimmed}` escapes workspace");
        }
        Ok(canon)
    }

    fn resolve_confined_write(&self, raw: &str) -> Result<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            bail!("empty output path");
        }
        let p = Path::new(trimmed);
        let mut normalized = if p.is_absolute() {
            PathBuf::new()
        } else {
            self.canon_workspace.clone()
        };
        for comp in p.components() {
            match comp {
                Component::Prefix(pre) => normalized.push(pre.as_os_str()),
                Component::RootDir => normalized.push(Path::new("/")),
                Component::CurDir => {}
                Component::ParentDir => {
                    normalized.pop();
                }
                Component::Normal(seg) => normalized.push(seg),
            }
        }
        if !normalized.starts_with(&self.canon_workspace) {
            bail!("output path `{trimmed}` escapes workspace");
        }
        if let Some(parent) = normalized.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| eyre!("cannot create output directory {}: {e}", parent.display()))?;
        }
        Ok(normalized)
    }

    fn rewrite_path_fields(&self, id: &str, params: Value) -> Result<Value> {
        let Value::Object(mut map) = params else {
            return Ok(params);
        };
        let lower = id.to_ascii_lowercase();
        let is_write = lower.contains("save")
            || lower.contains("export")
            || lower.contains("bounce")
            || lower.contains("write")
            || lower.contains("render");
        for key in ["output", "outputPath", "output_path", "dest", "savePath"] {
            if let Some(raw) = map.get(key).and_then(Value::as_str).map(str::to_string) {
                let resolved = self.resolve_confined_write(&raw)?;
                map.insert(key.into(), json!(resolved.to_string_lossy()));
            }
        }
        for key in ["path", "file", "filePath", "folder", "dir"] {
            if let Some(raw) = map.get(key).and_then(Value::as_str).map(str::to_string) {
                let resolved = if is_write {
                    self.resolve_confined_write(&raw)?
                } else {
                    self.resolve_confined_read(&raw)?
                };
                map.insert(key.into(), json!(resolved.to_string_lossy()));
            }
        }
        if let Some(Value::Array(paths)) = map.get("paths").cloned() {
            let mut resolved_paths = Vec::with_capacity(paths.len());
            for item in paths {
                let Some(raw) = item.as_str() else {
                    bail!("`paths` entries must be strings");
                };
                let resolved = self.resolve_confined_read(raw)?;
                resolved_paths.push(json!(resolved.to_string_lossy()));
            }
            map.insert("paths".into(), Value::Array(resolved_paths));
        }
        Ok(Value::Object(map))
    }

    fn open_or_new(&self, request: &Value) -> Result<Headless> {
        let mut backend = self.new_headless()?;
        if let Some(open_raw) = request
            .get("open")
            .or_else(|| request.get("path"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            let resolved = self.resolve_confined_read(open_raw)?;
            backend
                .call(
                    "engine.execute",
                    json!({
                        "command": "session.open",
                        "params": { "path": resolved.to_string_lossy(), "replace": true }
                    }),
                )
                .map_err(|e| eyre!("failed to open `{open_raw}`: {e}"))?;
        }
        Ok(backend)
    }

    fn action_doctor(&self) -> Result<Value> {
        let mut backend = self.new_headless()?;
        let cmds = backend
            .call("engine.commands", json!({}))
            .unwrap_or_else(|_| json!([]));
        let command_count = cmds
            .as_array()
            .map(Vec::len)
            .or_else(|| cmds.get("commands").and_then(Value::as_array).map(Vec::len))
            .unwrap_or(0);
        Ok(json!({
            "tool_success": true,
            "runtime": "rust",
            "engine": "soundcraft",
            "engine_version": ENGINE_VERSION,
            "ffmpeg_required": false,
            "external_cli_required": false,
            "command_count": command_count,
            "workspace": self.canon_workspace.to_string_lossy()
        }))
    }

    fn list_commands_vec(&self) -> Result<Vec<Value>> {
        let mut backend = self.new_headless()?;
        let raw = backend
            .call("engine.commands", json!({}))
            .map_err(|e| eyre!("engine.commands failed: {e}"))?;
        if let Some(arr) = raw.as_array() {
            Ok(arr.clone())
        } else if let Some(arr) = raw.get("commands").and_then(Value::as_array) {
            Ok(arr.clone())
        } else {
            Ok(Vec::new())
        }
    }

    fn action_commands(&self, request: &Value) -> Result<Value> {
        let filter = request
            .get("filter")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let commands: Vec<Value> = self
            .list_commands_vec()?
            .into_iter()
            .filter(|c| filter.is_empty() || c.to_string().to_ascii_lowercase().contains(&filter))
            .collect();
        Ok(json!({
            "tool_success": true,
            "count": commands.len(),
            "commands": commands
        }))
    }

    fn action_describe(&self, request: &Value) -> Result<Value> {
        let id = request
            .get("command")
            .or_else(|| request.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| eyre!("`describe` requires `command`"))?;
        let all = self.list_commands_vec()?;
        if let Some(found) = all.iter().find(|c| c["id"] == id).cloned() {
            Ok(json!({ "tool_success": true, "command": found }))
        } else {
            let prefix = id.split('.').next().unwrap_or("");
            let similar: Vec<String> = all
                .iter()
                .filter_map(|c| c["id"].as_str())
                .filter(|cid| cid.split('.').next() == Some(prefix))
                .take(20)
                .map(str::to_string)
                .collect();
            bail!(
                "unknown SoundCraft command `{id}`{}",
                if similar.is_empty() {
                    String::new()
                } else {
                    format!(" (similar: {})", similar.join(", "))
                }
            )
        }
    }

    fn action_inspect(&self, request: &Value) -> Result<Value> {
        let mut backend = self.open_or_new(request)?;
        let detail = request
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("summary");
        let inspect = backend
            .call("session.inspect", json!({ "detail": detail }))
            .map_err(|e| eyre!("session.inspect failed: {e}"))?;
        Ok(json!({
            "tool_success": true,
            "inspect": inspect
        }))
    }

    fn action_run(&self, request: &Value) -> Result<Value> {
        let started = Instant::now();
        let mut backend = self.open_or_new(request)?;
        let stop_on_error = request
            .get("stop_on_error")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let steps = request
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        let mut completed = 0usize;
        let mut step_results = Vec::with_capacity(steps.len());

        for (idx, step) in steps.iter().enumerate() {
            let id = step
                .get("id")
                .or_else(|| step.get("command"))
                .and_then(Value::as_str)
                .ok_or_else(|| eyre!("step {idx} missing `id` or `command`"))?;
            let raw_params = step.get("params").cloned().unwrap_or_else(|| json!({}));
            let params = self.rewrite_path_fields(id, raw_params)?;
            match backend.call("engine.execute", json!({ "command": id, "params": params })) {
                Ok(res) => {
                    completed += 1;
                    step_results.push(json!({ "step": idx, "id": id, "ok": true, "result": res }));
                }
                Err(e) => {
                    if stop_on_error {
                        bail!("step {idx} (`{id}`) failed: {e}");
                    }
                    step_results.push(json!({ "step": idx, "id": id, "ok": false, "error": e }));
                }
            }
        }

        let mut saved = None;
        if let Some(save_raw) = request.get("save").and_then(Value::as_str) {
            let resolved = self.resolve_confined_write(save_raw)?;
            backend
                .call(
                    "engine.execute",
                    json!({
                        "command": "session.save_as",
                        "params": { "path": resolved.to_string_lossy(), "replace": true }
                    }),
                )
                .map_err(|e| eyre!("session.save_as `{save_raw}` failed: {e}"))?;
            saved = Some(save_raw.to_string());
        }

        let inspect = backend
            .call("session.inspect", json!({ "detail": "summary" }))
            .map_err(|e| eyre!("session.inspect failed: {e}"))?;
        Ok(json!({
            "tool_success": true,
            "completed": completed,
            "total_steps": steps.len(),
            "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0,
            "save": saved,
            "step_results": step_results,
            "inspect": inspect
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_commands_and_session_inspect_work_headless() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = SoundcraftRuntime::new(dir.path()).expect("runtime");

        let doc = rt.execute(&json!({ "action": "doctor" })).expect("doctor");
        assert_eq!(doc.result["tool_success"], true);
        assert!(doc.result["command_count"].as_u64().unwrap_or(0) > 20);

        let cmds = rt
            .execute(&json!({ "action": "commands", "filter": "track" }))
            .expect("commands");
        assert!(cmds.result["count"].as_u64().unwrap_or(0) > 0);

        let insp = rt
            .execute(&json!({ "action": "inspect" }))
            .expect("inspect");
        assert_eq!(insp.result["tool_success"], true);
        assert!(insp.result["inspect"].is_object());

        let saved = rt
            .execute(&json!({
                "action": "run",
                "steps": [
                    { "id": "track.new", "params": { "count": 1, "kind": "audio", "format": "stereo", "name": "Voice" } }
                ],
                "save": "out/mix.scraft"
            }))
            .expect("save session");
        assert_eq!(saved.result["tool_success"], true);
        assert!(dir.path().join("out/mix.scraft").exists());

        let reopened = rt
            .execute(&json!({ "action": "inspect", "open": "out/mix.scraft" }))
            .expect("reopen session");
        assert_eq!(reopened.result["tool_success"], true);
    }
}
