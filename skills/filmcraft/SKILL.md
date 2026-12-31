---
name: filmcraft
description: Pure-Rust FilmCraft nonlinear video editor (zero ffmpeg) for multi-clip timelines, transitions, captions, audio tracks, frame preview rendering, and MP4/MOV/MKV export via `filmcraft_tool`.
---

# FilmCraft Video Editing Skill

Use `mcp__media__filmcraft_tool` (provided by `octos-media`) for video editing, clip stitching, subtitles/captions, BGM/voice tracks, graphics overlays, and pure-Rust MP4/MOV/MKV mastering.

## Important Rules
- **Stateless per `run`**: Every `action: "run"` runs in a fresh FilmCraft session. Chain `import`, `file.newSequence`, `timeline.place`, `graphics.newText`, `file.exportMedia` (automatically waits until finished), `file.exportFrame`, and `render_frames` in **ONE `steps` array** (or pass `"open": "edit/project.filmcraft"`).

## One-Shot Recipe (New 1080p Sequence -> Graphics/Clips -> Export MP4 & Preview PNG)

```json
{
  "action": "run",
  "import": ["demo/launch-cover.png"],
  "steps": [
    { "id": "file.newSequence", "params": { "name": "Promo", "width": 1920, "height": 1080, "fps": 30 } },
    { "id": "graphics.newShape", "params": { "shape": "rectangle", "size": [1920, 1080], "position": [960, 540] } },
    { "id": "graphics.newText", "params": { "text": "OctoSpace Studio", "position": [960, 540] } },
    { "id": "file.exportFrame", "params": { "path": "out/promo-frame.png", "format": "png" } },
    { "id": "file.exportMedia", "params": { "path": "out/promo.mp4", "format": "h264", "wait": true } }
  ],
  "render_frames": [0.5],
  "save": "out/promo.filmcraft"
}
```
To capture a preview frame composited over an opaque black background (matching MP4 output), prefer `{ "action": "render_frame", "open": "out/promo.filmcraft", "seconds": 0.5, "output": "out/promo-frame.png" }` (`file.exportFrame` writes straight alpha PNG). Use `{ "action": "commands", "filter": "timeline." }` or `"filter": "transition"` only when you need additional commands.
