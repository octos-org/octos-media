---
name: effectcraft
description: Pure-Rust EffectCraft motion-graphics and compositing engine for keyframed compositions, animated typography/charts, Lottie JSON / MP4 / PNG sequence export, and inline frame preview via `effectcraft_tool`.
---

# EffectCraft Motion Graphics Skill

Use `mcp__media__effectcraft_tool` (provided by `octos-media`) to create keyframed motion graphics, title cards, animated diagrams, Lottie JSON animations, and composited video overlays.

## Core Workflow

1. **Discover commands**:
   - `{ "action": "commands", "filter": "layer" }` / `"filter": "comp"` / `"filter": "lottie"` / `"filter": "renderQueue"`.
   - `{ "action": "describe", "command": "comp.new" }`.
2. **Build & visually verify**:
   - Pass `"steps"` + `"render_frames": [0.0, 1.5]` + optional `"save": "motion/intro.ecraft"` to inspect rendered PNG frames inline before queueing final video/Lottie export.
