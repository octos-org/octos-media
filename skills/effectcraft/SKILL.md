---
name: effectcraft
description: Pure-Rust EffectCraft motion-graphics and compositing engine for keyframed compositions, animated typography/charts, Lottie JSON / MP4 / PNG sequence export, and inline frame preview via `effectcraft_tool`.
---

# EffectCraft Motion Graphics Skill

Use `mcp__media__effectcraft_tool` (provided by `octos-media`) to build keyframed compositions, animated graphics/typography, Lottie JSON exports, MP4 renders, and inline frame previews.

## Important Rules
- **Stateless per `run`**: Every `action: "run"` runs in a fresh EffectCraft session. Chain `comp.new`, `layer.newSolid` / `layer.newShape` / `layer.newText`, `prop.addKey`, `file.exportLottie` (or `renderQueue.add` + `renderQueue.setOutput` + `renderQueue.render`), and `render_frames` in **ONE `steps` array** (or pass `"open": "motion/intro.ecraft"`).

## One-Shot Recipe (New 1080p Comp -> Animated Shape + Text -> Export Lottie JSON + Render Frame PNG)

```json
{
  "action": "run",
  "steps": [
    { "id": "comp.new", "params": { "name": "Intro", "width": 1920, "height": 1080, "frameRate": 30, "duration": 3.0, "background": "#0B1220" } },
    { "id": "layer.newSolid", "params": { "name": "BG", "color": "#0B1220", "width": 1920, "height": 1080 } },
    { "id": "layer.newShape", "params": { "kind": "ellipse", "name": "Pulse", "size": [320, 320], "fill": "#22D3EE" } },
    { "id": "prop.addKey", "params": { "prop": "scale", "time": 0.0, "value": [20, 20] } },
    { "id": "prop.addKey", "params": { "prop": "scale", "time": 1.2, "value": [100, 100] } },
    { "id": "layer.newText", "params": { "text": "OctoSpace", "name": "Title" } },
    { "id": "file.exportLottie", "params": { "path": "out/intro-lottie.json" } }
  ],
  "render_frames": [1.5],
  "save": "out/intro.ecraft"
}
```
To write a preview PNG file directly to disk, follow up with `{ "action": "render_frame", "open": "out/intro.ecraft", "time": 1.5, "output": "out/intro-frame.png" }`.
