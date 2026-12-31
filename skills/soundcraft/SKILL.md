---
name: soundcraft
description: Pure-Rust SoundCraft digital audio workstation (zero ffmpeg/sox) for multi-track podcast mixing, intro/outro BGM, ducking, EQ/compression, loudness normalization, and WAV/FLAC/OGG/MP3 bounce via `soundcraft_tool`.
---

# SoundCraft Audio DAW Skill

Use `mcp__media__soundcraft_tool` (provided by `octos-media`) for multi-track audio editing, podcast mastering, MIDI/audio clips, fades, loudness normalization, and WAV/AIFF/FLAC bounce.

## Important Rules
- **Stateless per `run`**: Every `action: "run"` runs in a fresh SoundCraft session. Chain track creation, `file.import_audio` (or `midi.new_clip` + `midi.note_add`), processing, and `file.bounce_mix` in **ONE `steps` array** (or pass `"open": "mix/session.scraft"`).

## One-Shot Recipe (New Tracks -> Import/Build Clips -> Bounce WAV)

```json
{
  "action": "run",
  "steps": [
    { "id": "track.new", "params": { "count": 1, "kind": "audio", "format": "stereo", "name": "Voice" } },
    { "id": "track.new", "params": { "count": 1, "kind": "midi", "name": "Chime" } },
    { "id": "file.bounce_mix", "params": { "path": "out/podcast-mix.wav", "format": "wav", "bit_depth": 16, "sample_rate": 48000 } }
  ],
  "save": "out/podcast-mix.scraft"
}
```
To import an existing audio clip onto a track, add `{ "id": "file.import_audio", "params": { "path": "audio/voice.wav" } }` before `file.bounce_mix`. Use `{ "action": "describe", "command": "file.bounce_mix" }` for exact range/start/end options.
