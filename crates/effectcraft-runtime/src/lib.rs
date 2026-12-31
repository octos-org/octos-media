#![forbid(unsafe_code)]

//! Pure-Rust headless EffectCraft motion-graphics runtime embedded in `octos-media`.

use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use effectcraft_automation::Backend;
use effectcraft_automation::confine::Confinement;
use eyre::{Result, bail, eyre};
use serde_json::{Value, json};

pub const ENGINE_VERSION: &str = "effectcraft-git-4110626";

/// An image rendered by EffectCraft that the MCP bridge attaches inline for visual inspection.
#[derive(Debug, Clone)]
pub struct ModelMediaItem {
    pub path: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// Output of one `effectcraft_tool` execution.
#[derive(Debug, Clone)]
pub struct EffectcraftOutput {
    pub result: Value,
    pub model_media: Vec<ModelMediaItem>,
}

pub struct EffectcraftRuntime {
    canon_workspace: PathBuf,
}

impl EffectcraftRuntime {
    pub fn new(workspace: impl Into<PathBuf>) -> Result<Self> {
        let ws = workspace.into();
        let canon = ws
            .canonicalize()
            .map_err(|e| eyre!("invalid workspace {}: {e}", ws.display()))?;
        Ok(Self {
            canon_workspace: canon,
        })
    }

    pub fn execute(&self, request: &Value) -> Result<EffectcraftOutput> {
        let action = request
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("doctor");
        match action {
            "doctor" => Ok(EffectcraftOutput {
                result: self.action_doctor()?,
                model_media: Vec::new(),
            }),
            "commands" => Ok(EffectcraftOutput {
                result: self.action_commands(request)?,
                model_media: Vec::new(),
            }),
            "describe" => Ok(EffectcraftOutput {
                result: self.action_describe(request)?,
                model_media: Vec::new(),
            }),
            "inspect" => Ok(EffectcraftOutput {
                result: self.action_inspect(request)?,
                model_media: Vec::new(),
            }),
            "render_frame" => self.action_render_frame(request),
            "run" | "build" => self.action_run(request),
            other => bail!(
                "unknown effectcraft_tool action `{other}`; expected one of: \
                 doctor, commands, describe, inspect, render_frame, run"
            ),
        }
    }

    fn new_backend(&self) -> Result<Backend> {
        let mut backend = Backend::headless(effectcraft_host::session());
        let roots = vec![self.canon_workspace.clone()];
        let confinement = Confinement::new(&roots, &roots)
            .map_err(|e| eyre!("cannot configure EffectCraft workspace confinement: {e}"))?;
        backend.confine(confinement);
        Ok(backend)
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
            || lower.contains("write")
            || lower.contains("render")
            || lower.starts_with("renderqueue.");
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

    fn open_or_new(&self, request: &Value) -> Result<Backend> {
        let mut backend = self.new_backend()?;
        if let Some(open_raw) = request
            .get("open")
            .or_else(|| request.get("path"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            let resolved = self.resolve_confined_read(open_raw)?;
            backend
                .exec("file.open", json!({ "path": resolved.to_string_lossy() }))
                .map_err(|e| eyre!("file.open `{open_raw}` failed: {e}"))?;
        }
        Ok(backend)
    }

    fn list_commands_vec(&self) -> Result<Vec<Value>> {
        let mut backend = self.new_backend()?;
        let raw = backend
            .exec("command.list", json!({}))
            .map_err(|e| eyre!("command.list failed: {e}"))?;
        if let Some(arr) = raw.as_array() {
            Ok(arr.clone())
        } else if let Some(arr) = raw.get("commands").and_then(Value::as_array) {
            Ok(arr.clone())
        } else {
            Ok(Vec::new())
        }
    }

    fn action_doctor(&self) -> Result<Value> {
        let command_count = self.list_commands_vec().map_or(0, |v| v.len());
        Ok(json!({
            "tool_success": true,
            "runtime": "rust",
            "engine": "effectcraft",
            "engine_version": ENGINE_VERSION,
            "external_cli_required": false,
            "command_count": command_count,
            "workspace": self.canon_workspace.to_string_lossy()
        }))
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
                "unknown EffectCraft command `{id}`{}",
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
        let inspect = backend
            .exec("project.summary", json!({}))
            .map_err(|e| eyre!("project.summary failed: {e}"))?;
        Ok(json!({
            "tool_success": true,
            "inspect": inspect
        }))
    }

    fn action_render_frame(&self, request: &Value) -> Result<EffectcraftOutput> {
        let mut backend = self.open_or_new(request)?;
        let comp = request.get("comp");
        let time = request
            .get("time")
            .or_else(|| request.get("seconds"))
            .and_then(Value::as_f64);
        let max_side = request
            .get("max_side")
            .and_then(Value::as_u64)
            .unwrap_or(960) as u32;
        let frame = backend
            .render(comp, time, max_side)
            .map_err(|e| eyre!("EffectCraft render failed: {e}"))?;
        let mut saved_path = None;
        if let Some(out_raw) = request.get("output").and_then(Value::as_str) {
            let resolved = self.resolve_confined_write(out_raw)?;
            std::fs::write(&resolved, &frame.png)
                .map_err(|e| eyre!("failed to write `{out_raw}`: {e}"))?;
            saved_path = Some(out_raw.to_string());
        }
        let label = saved_path
            .clone()
            .unwrap_or_else(|| format!("comp@{:.2}s.png", frame.time));
        Ok(EffectcraftOutput {
            result: json!({
                "tool_success": true,
                "comp": frame.comp,
                "time": frame.time,
                "width": frame.width,
                "height": frame.height,
                "bytes": frame.png.len(),
                "output": saved_path
            }),
            model_media: vec![ModelMediaItem {
                path: label,
                mime_type: "image/png".into(),
                bytes: frame.png,
            }],
        })
    }

    fn action_run(&self, request: &Value) -> Result<EffectcraftOutput> {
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
            match backend.exec(id, params) {
                Ok(res) => {
                    completed += 1;
                    step_results.push(json!({ "step": idx, "id": id, "ok": true, "result": res }));
                }
                Err(e) => {
                    if stop_on_error {
                        bail!("step {idx} (`{id}`) failed: {e}");
                    }
                    step_results.push(
                        json!({ "step": idx, "id": id, "ok": false, "error": e.to_string() }),
                    );
                }
            }
        }

        let mut saved = None;
        if let Some(save_raw) = request.get("save").and_then(Value::as_str) {
            let resolved = self.resolve_confined_write(save_raw)?;
            backend
                .exec("file.saveAs", json!({ "path": resolved.to_string_lossy() }))
                .map_err(|e| eyre!("file.saveAs `{save_raw}` failed: {e}"))?;
            saved = Some(save_raw.to_string());
        }

        let mut model_media = Vec::new();
        let mut previews = Vec::new();
        if let Some(times) = request.get("render_frames").and_then(Value::as_array) {
            let max_side = request
                .get("max_side")
                .and_then(Value::as_u64)
                .unwrap_or(960) as u32;
            let comp = request.get("comp");
            for t_val in times.iter().take(4) {
                if let Some(sec) = t_val.as_f64() {
                    let frame = backend
                        .render(comp, Some(sec), max_side)
                        .map_err(|e| eyre!("EffectCraft render at {sec}s failed: {e}"))?;
                    previews.push(json!({
                        "time": frame.time,
                        "width": frame.width,
                        "height": frame.height,
                        "bytes": frame.png.len()
                    }));
                    model_media.push(ModelMediaItem {
                        path: format!("comp@{sec:.2}s.png"),
                        mime_type: "image/png".into(),
                        bytes: frame.png,
                    });
                }
            }
        }

        let inspect = backend
            .exec("project.summary", json!({}))
            .unwrap_or(Value::Null);
        Ok(EffectcraftOutput {
            result: json!({
                "tool_success": true,
                "completed": completed,
                "total_steps": steps.len(),
                "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0,
                "save": saved,
                "previews": previews,
                "step_results": step_results,
                "inspect": inspect
            }),
            model_media,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_commands_and_comp_render_work_headless() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = EffectcraftRuntime::new(dir.path()).expect("runtime");

        let doc = rt.execute(&json!({ "action": "doctor" })).expect("doctor");
        assert_eq!(doc.result["tool_success"], true);
        assert!(doc.result["command_count"].as_u64().unwrap_or(0) > 20);

        let run = rt
            .execute(&json!({
                "action": "run",
                "steps": [
                    {
                        "id": "comp.new",
                        "params": { "name": "Intro", "width": 640, "height": 360, "duration": 3.0, "frameRate": 30.0 }
                    }
                ],
                "save": "out/intro.ecraft",
                "render_frames": [0.0]
            }))
            .expect("run comp");
        assert_eq!(run.result["tool_success"], true);
        assert!(dir.path().join("out/intro.ecraft").exists());
        assert_eq!(run.model_media.len(), 1);
        assert!(run.model_media[0].bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        // Verify `open` + `render_frame` round-trip via `file.open`.
        let frame = rt
            .execute(&json!({
                "action": "render_frame",
                "open": "out/intro.ecraft",
                "time": 0.5,
                "output": "out/frame.png"
            }))
            .expect("render_frame reopened project");
        assert_eq!(frame.result["tool_success"], true);
        assert!(dir.path().join("out/frame.png").exists());
    }
}
