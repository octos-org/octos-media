---
name: filmcraft
description: Pure-Rust FilmCraft nonlinear video editor (zero ffmpeg) for multi-clip timelines, transitions, captions, audio tracks, frame preview rendering, and MP4/MOV/MKV export via `filmcraft_tool`.
---

# FilmCraft Video Editing Skill

Use `mcp__media__filmcraft_tool` (provided by `octos-media`) for video editing, clip stitching, subtitles/captions, BGM/voice tracks, color grading, and MP4/MOV/MKV mastering—especially when turning Video Studio generated clips into finished multi-shot videos.

## Core Workflow

1. **Discover exact commands**:
   - `{ "action": "commands", "filter": "export" }` or `"filter": "caption"` / `"filter": "sequence"` / `"filter": "timeline"`.
   - `{ "action": "describe", "command": "file.newSequence" }` to inspect exact parameters.
2. **Import & assemble in one `run` call**:
   - Pass `"import": ["clips/shot1.mp4", "clips/shot2.mp4", "audio/bgm.wav"]`, ordered `"steps"`, `"save": "edit/project.filmcraft"`, and `"render_frames": [0.5, 3.0]` so preview PNGs are returned inline for visual QA before final export.
3. **Inspect & render frames**:
   - `{ "action": "inspect", "open": "edit/project.filmcraft" }`
   - `{ "action": "render_frame", "open": "edit/project.filmcraft", "seconds": 2.5, "output": "edit/preview.png" }`
