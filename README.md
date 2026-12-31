# octos-media

Standalone pure-Rust StoryTold Media CLI & MCP server for [Octos](https://github.com/octos-org/octos) (`forbid(unsafe_code)`, zero `ffmpeg`/`sox` external CLI dependencies).

## Embedded Engines

| MCP Tool | CLI Subcommand | StoryTold Engine | Capabilities |
| --- | --- | --- | --- |
| `filmcraft_tool` | `octos-media filmcraft-tool` | `storytold/filmcraft` | Multi-clip timeline editing, transitions, captions, color, audio tracks, inline frame PNG preview, MP4/MOV/MKV/WAV export |
| `soundcraft_tool` | `octos-media soundcraft-tool` | `storytold/soundcraft` | Multi-track DAW mixing, podcast intro/outro + ducking, DSP/EQ/compression, LUFS normalization, WAV/FLAC/OGG/MP3 bounce |
| `effectcraft_tool` | `octos-media effectcraft-tool` | `storytold/effectcraft` | Keyframed motion graphics, expressions, compositing, Lottie JSON / MP4 / PNG sequence export, inline frame PNG preview |

## Build & Test

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --bin octos-media
```

## Usage

```bash
# Stdio MCP server (for Octos MCP connector)
octos-media mcp --workspace /path/to/workspace

# HTTP MCP server (POST /mcp, GET /health)
octos-media serve --bind 127.0.0.1:8788 --workspace /path/to/workspace

# Check all embedded engines
octos-media doctor
```
