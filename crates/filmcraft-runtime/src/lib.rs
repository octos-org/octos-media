#![forbid(unsafe_code)]

//! Pure-Rust headless FilmCraft video NLE runtime embedded in `octos-media`.

use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use eyre::{Result, bail, eyre};
use filmcraft_engine::Session;
use filmcraft_time::Tick;
use image::ImageFormat;
use serde_json::{Value, json};

pub const ENGINE_VERSION: &str = "filmcraft-git-fe83bce";

/// An image rendered by FilmCraft that the MCP bridge attaches inline for visual inspection.
#[derive(Debug, Clone)]
pub struct ModelMediaItem {
    pub path: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// Output of one `filmcraft_tool` execution.
#[derive(Debug, Clone)]
pub struct FilmcraftOutput {
    pub result: Value,
    pub model_media: Vec<ModelMediaItem>,
}

pub struct FilmcraftRuntime {
    canon_workspace: PathBuf,
}

impl FilmcraftRuntime {
    pub fn new(workspace: impl Into<PathBuf>) -> Result<Self> {
        let ws = workspace.into();
        let canon = ws
            .canonicalize()
            .map_err(|e| eyre!("invalid workspace {}: {e}", ws.display()))?;
        Ok(Self {
            canon_workspace: canon,
        })
    }

    pub fn execute(&self, request: &Value) -> Result<FilmcraftOutput> {
        let action = request
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("doctor");
        match action {
            "doctor" => Ok(FilmcraftOutput {
                result: self.action_doctor()?,
                model_media: Vec::new(),
            }),
            "commands" => Ok(FilmcraftOutput {
                result: self.action_commands(request)?,
                model_media: Vec::new(),
            }),
            "describe" => Ok(FilmcraftOutput {
                result: self.action_describe(request)?,
                model_media: Vec::new(),
            }),
            "inspect" => Ok(FilmcraftOutput {
                result: self.action_inspect(request)?,
                model_media: Vec::new(),
            }),
            "render_frame" => self.action_render_frame(request),
            "run" | "build" => self.action_run(request),
            other => bail!(
                "unknown filmcraft_tool action `{other}`; expected one of: \
                 doctor, commands, describe, inspect, render_frame, run"
            ),
        }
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
        let mut probe = normalized.as_path();
        while !probe.exists() {
            let Some(parent) = probe.parent() else {
                break;
            };
            probe = parent;
        }
        if probe.exists() {
            let canon_ancestor = probe
                .canonicalize()
                .map_err(|e| eyre!("invalid output ancestor for `{trimmed}`: {e}"))?;
            if !canon_ancestor.starts_with(&self.canon_workspace) {
                bail!("output path `{trimmed}` traverses symlink outside workspace");
            }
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
        let is_write = lower.starts_with("export.")
            || lower.contains("save")
            || lower.contains("export")
            || lower.contains("write")
            || lower.contains("render");

        if matches!(id, "file.exportMedia" | "export.quick") && !map.contains_key("wait") {
            map.insert("wait".into(), json!(true));
        }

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

    fn open_or_new_session(&self, request: &Value) -> Result<Session> {
        let mut session = Session::default();
        if let Some(open_raw) = request
            .get("open")
            .or_else(|| request.get("path"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            let resolved = self.resolve_confined_read(open_raw)?;
            session
                .execute("file.open", json!({ "path": resolved.to_string_lossy() }))
                .map_err(|e| eyre!("failed to open `{open_raw}`: {e}"))?;
        }
        Ok(session)
    }

    fn inspect_session(session: &mut Session) -> Result<Value> {
        let project = session
            .execute("project.inspect", json!({}))
            .map_err(|e| eyre!("project.inspect failed: {e}"))?;
        let active = project.get("activeSequence").and_then(Value::as_u64);
        let sequence = match active {
            Some(id) => session
                .execute("sequence.inspect", json!({ "item": id }))
                .ok(),
            None => None,
        };
        Ok(json!({ "project": project, "sequence": sequence }))
    }

    fn render_program_png(
        session: &Session,
        seconds: Option<f64>,
        max_side: u32,
    ) -> Result<(Vec<u8>, u32, u32)> {
        let t = seconds.map_or_else(|| session.playhead(), Tick::from_seconds_f64);
        let (w, h) = session
            .active_sequence()
            .map(|q| (q.settings.width, q.settings.height))
            .ok_or_else(|| eyre!("no active sequence to render"))?;
        let scale = if max_side == 0 {
            1.0
        } else {
            (max_side as f32 / w.max(h).max(1) as f32).min(1.0)
        };
        let frame = session
            .try_render_program_at(scale, t)
            .map_err(|e| eyre!("render failed: {e}"))?;
        let mut img =
            image::RgbaImage::from_raw(frame.w as u32, frame.h as u32, frame.over_black_rgba8())
                .ok_or_else(|| eyre!("rendered frame buffer dimensions mismatch"))?;
        let (fw, fh) = img.dimensions();
        if max_side > 0 && fw.max(fh) > max_side {
            let s = max_side as f32 / fw.max(fh) as f32;
            img = image::imageops::resize(
                &img,
                ((fw as f32 * s) as u32).max(1),
                ((fh as f32 * s) as u32).max(1),
                image::imageops::FilterType::Triangle,
            );
        }
        let (out_w, out_h) = img.dimensions();
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png)
            .map_err(|e| eyre!("PNG encode failed: {e}"))?;
        Ok((png, out_w, out_h))
    }

    fn action_doctor(&self) -> Result<Value> {
        let mut session = Session::default();
        let cmds = session
            .execute("command.list", json!({}))
            .unwrap_or_else(|_| json!([]));
        let command_count = cmds.as_array().map_or(0, Vec::len);
        Ok(json!({
            "tool_success": true,
            "runtime": "rust",
            "engine": "filmcraft",
            "engine_version": ENGINE_VERSION,
            "ffmpeg_required": false,
            "external_cli_required": false,
            "command_count": command_count,
            "workspace": self.canon_workspace.to_string_lossy()
        }))
    }

    fn action_commands(&self, request: &Value) -> Result<Value> {
        let mut session = Session::default();
        let filter = request
            .get("filter")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let enabled_only = request
            .get("enabled_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let raw = session
            .execute("command.list", json!({}))
            .map_err(|e| eyre!("command.list failed: {e}"))?;
        let commands: Vec<Value> = raw
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|c| {
                let id = c["id"].as_str().unwrap_or("").to_ascii_lowercase();
                let label = c["label"].as_str().unwrap_or("").to_ascii_lowercase();
                (filter.is_empty() || id.contains(&filter) || label.contains(&filter))
                    && (!enabled_only || c["enabled"].as_bool() == Some(true))
            })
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
        let mut session = Session::default();
        let raw = session
            .execute("command.list", json!({}))
            .map_err(|e| eyre!("command.list failed: {e}"))?;
        let all = raw.as_array().cloned().unwrap_or_default();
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
                "unknown FilmCraft command `{id}`{}",
                if similar.is_empty() {
                    String::new()
                } else {
                    format!(" (similar: {})", similar.join(", "))
                }
            )
        }
    }

    fn action_inspect(&self, request: &Value) -> Result<Value> {
        let mut session = self.open_or_new_session(request)?;
        let inspect = Self::inspect_session(&mut session)?;
        Ok(json!({
            "tool_success": true,
            "inspect": inspect
        }))
    }

    fn action_render_frame(&self, request: &Value) -> Result<FilmcraftOutput> {
        let session = self.open_or_new_session(request)?;
        let seconds = request.get("seconds").and_then(Value::as_f64);
        let max_side = request
            .get("max_side")
            .and_then(Value::as_u64)
            .unwrap_or(960) as u32;
        let (png, width, height) = Self::render_program_png(&session, seconds, max_side)?;
        let mut saved_path = None;
        if let Some(out_raw) = request.get("output").and_then(Value::as_str) {
            let resolved = self.resolve_confined_write(out_raw)?;
            std::fs::write(&resolved, &png)
                .map_err(|e| eyre!("failed to write frame `{out_raw}`: {e}"))?;
            saved_path = Some(out_raw.to_string());
        }
        let label = saved_path
            .clone()
            .unwrap_or_else(|| format!("frame@{:.2}s.png", seconds.unwrap_or(0.0)));
        Ok(FilmcraftOutput {
            result: json!({
                "tool_success": true,
                "seconds": seconds,
                "width": width,
                "height": height,
                "bytes": png.len(),
                "output": saved_path
            }),
            model_media: vec![ModelMediaItem {
                path: label,
                mime_type: "image/png".into(),
                bytes: png,
            }],
        })
    }

    fn action_run(&self, request: &Value) -> Result<FilmcraftOutput> {
        let started = Instant::now();
        let mut session = self.open_or_new_session(request)?;
        let stop_on_error = request
            .get("stop_on_error")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        if let Some(imports) = request.get("import").and_then(Value::as_array) {
            let mut resolved_paths = Vec::with_capacity(imports.len());
            for item in imports {
                let raw = item
                    .as_str()
                    .ok_or_else(|| eyre!("`import` entries must be path strings"))?;
                let resolved = self.resolve_confined_read(raw)?;
                resolved_paths.push(json!(resolved.to_string_lossy()));
            }
            if !resolved_paths.is_empty() {
                session
                    .execute("file.import", json!({ "paths": resolved_paths }))
                    .map_err(|e| eyre!("file.import failed: {e}"))?;
            }
        }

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
            match session.execute(id, params) {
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

        let mut saved_project = None;
        if let Some(save_raw) = request.get("save").and_then(Value::as_str) {
            let resolved = self.resolve_confined_write(save_raw)?;
            session
                .execute("file.saveAs", json!({ "path": resolved.to_string_lossy() }))
                .map_err(|e| eyre!("file.saveAs `{save_raw}` failed: {e}"))?;
            saved_project = Some(save_raw.to_string());
        }

        let mut model_media = Vec::new();
        let mut previews = Vec::new();
        if let Some(times) = request.get("render_frames").and_then(Value::as_array) {
            let max_side = request
                .get("max_side")
                .and_then(Value::as_u64)
                .unwrap_or(960) as u32;
            for t_val in times.iter().take(4) {
                if let Some(sec) = t_val.as_f64() {
                    let (png, width, height) =
                        Self::render_program_png(&session, Some(sec), max_side)?;
                    previews.push(json!({ "seconds": sec, "width": width, "height": height, "bytes": png.len() }));
                    model_media.push(ModelMediaItem {
                        path: format!("frame@{sec:.2}s.png"),
                        mime_type: "image/png".into(),
                        bytes: png,
                    });
                }
            }
        }

        let inspect = Self::inspect_session(&mut session)?;
        Ok(FilmcraftOutput {
            result: json!({
                "tool_success": true,
                "completed": completed,
                "total_steps": steps.len(),
                "elapsed_ms": started.elapsed().as_secs_f64() * 1000.0,
                "save": saved_project,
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
    fn doctor_commands_and_sequence_render_work_headless() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = FilmcraftRuntime::new(dir.path()).expect("runtime");

        let doc = rt.execute(&json!({ "action": "doctor" })).expect("doctor");
        assert_eq!(doc.result["tool_success"], true);
        assert!(doc.result["command_count"].as_u64().unwrap_or(0) > 20);

        let cmds = rt
            .execute(&json!({ "action": "commands", "filter": "sequence" }))
            .expect("commands");
        assert!(cmds.result["count"].as_u64().unwrap_or(0) > 0);

        let run = rt
            .execute(&json!({
                "action": "run",
                "steps": [
                    { "id": "file.newSequence", "params": { "name": "Main", "width": 640, "height": 360 } }
                ],
                "render_frames": [0.0]
            }))
            .expect("run sequence");
        assert_eq!(run.result["tool_success"], true);
        assert_eq!(run.model_media.len(), 1);
        assert!(run.model_media[0].bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
