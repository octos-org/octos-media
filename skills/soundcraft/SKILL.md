---
name: soundcraft
description: Pure-Rust SoundCraft digital audio workstation (zero ffmpeg/sox) for multi-track podcast mixing, intro/outro BGM, ducking, EQ/compression, loudness normalization, and WAV/FLAC/OGG/MP3 bounce via `soundcraft_tool`.
---

# SoundCraft Audio DAW Skill

Use `mcp__media__soundcraft_tool` (provided by `octos-media`) for multi-track audio editing and mastering—especially polishing Podcast Studio voiceovers with intro/outro music, voice ducking, EQ, fades, and broadcast loudness normalization.

## Core Workflow

1. **Discover commands**:
   - `{ "action": "commands", "filter": "bounce" }` / `"filter": "track"` / `"filter": "import"` / `"filter": "effect"`.
   - `{ "action": "describe", "command": "track.add" }` to check parameters.
2. **Assemble & master**:
   - Run ordered `"steps"` inside `{ "action": "run", "open": ..., "steps": [...], "save": "mix/episode.scraft" }` with workspace-relative paths.
3. **Inspect session state**:
   - `{ "action": "inspect", "open": "mix/episode.scraft", "detail": "full" }`.
