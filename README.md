# Facet++

**A zero-dependency, cross-platform AI-native programming language (`.fpp` / legacy `.gpp`) and universal agent skill.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/mangowithyou/facetpp/actions/workflows/ci.yml/badge.svg)](https://github.com/mangowithyou/facetpp/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mangowithyou/facetpp)](https://github.com/mangowithyou/facetpp/releases/latest)
[![Rust: 0 Dependencies](https://img.shields.io/badge/Rust%20Deps-0-success.svg)](Cargo.toml)

Facet++ (formerly Gem++) pairs a compact flat-SSA language (`.fpp` / `.gpp` → `.gemb` / `.gwasm` / C11 / WGSL / GLSL / SVG) and deterministic headless toolchain with a **single-command installer** that automatically downloads the right prebuilt binary for your OS & CPU architecture (or builds from source on BSDs/Termux/Solaris), detects your hardware & workspace, and wires **21+ AI coding apps & local/cloud LLMs**.

> **100% Legacy Gem++ Compatibility:** Existing `.gpp` scripts, `.gemb`/`.gwasm` builds, `gem_rt.h` C includes, `gemc`/`gem-*` CLI commands, `gem_*` MCP tool calls, and `GEMPP_HOME` env vars continue to work out of the box through built-in compatibility aliases.

---

## Universal One-Line Install

- **Linux, macOS, OpenBSD, FreeBSD, NetBSD, DragonFlyBSD, Solaris/illumos, WSL, Termux (`sh` / `bash` / `zsh` / `ksh`):**
  ```sh
  curl -fsSL https://raw.githubusercontent.com/mangowithyou/facetpp/main/install.sh | sh
  ```
- **Windows (`PowerShell 5.1+ / 7+`):**
  ```powershell
  irm https://raw.githubusercontent.com/mangowithyou/facetpp/main/install.ps1 | iex
  ```
- **Any OS with Git & Python 3 (Clone + Setup):**
  ```sh
  git clone --depth 1 https://github.com/mangowithyou/facetpp.git && cd facetpp && python3 setup.py
  ```

---

## Direct Downloads (Latest Release)

Choose a native installer (`.deb`, `.rpm`, `.AppImage`, `.exe`, `.pkg`) or a portable archive (`.tar.gz` / `.zip`). Every release includes `facetc`, `facet-vision`, `facet-lift`, `facet-ipc`, `facet-mcp` (plus legacy `gemc`/`gem-*` aliases), CLI tools, `skill/facetpp/`, `adapters/`, `spec/`, and `setup.py` / `facetpp-setup` — **no Rust compiler required**.

### Native Installers
| OS / Format | Architecture | Download |
|---|---|---|
| **Debian / Ubuntu / Mint** (`.deb`) | `x86_64` (`amd64`) | [facetpp_0.1.0_amd64.deb](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp_0.1.0_amd64.deb) |
| **Debian / Ubuntu** (`.deb`) | `arm64` (`aarch64`) | [facetpp_0.1.0_arm64.deb](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp_0.1.0_arm64.deb) |
| **Debian / Ubuntu** (`.deb`, 32-bit) | `x86` (`i386`) | [facetpp_0.1.0_i386.deb](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp_0.1.0_i386.deb) |
| **Debian / Raspberry Pi OS** (`.deb`, 32-bit) | `armhf` (`armv7`) | [facetpp_0.1.0_armhf.deb](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp_0.1.0_armhf.deb) |
| **Fedora / RHEL / openSUSE** (`.rpm`) | `x86_64` | [facetpp-0.1.0-1.x86_64.rpm](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-0.1.0-1.x86_64.rpm) |
| **Fedora / RHEL / openSUSE** (`.rpm`) | `arm64` (`aarch64`) | [facetpp-0.1.0-1.aarch64.rpm](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-0.1.0-1.aarch64.rpm) |
| **Universal Linux** (`.AppImage`) | `x86_64` | [facetpp-x86_64.AppImage](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-x86_64.AppImage) |
| **Windows Setup** (`.exe`) | `x86_64` / `x64` | [facetpp-setup-windows-x86_64.exe](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-setup-windows-x86_64.exe) |
| **Windows Setup** (`.exe`) | `arm64` | [facetpp-setup-windows-arm64.exe](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-setup-windows-arm64.exe) |
| **Windows Setup** (`.exe`, 32-bit) | `x86` (`i686`) | [facetpp-setup-windows-x86.exe](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-setup-windows-x86.exe) |
| **macOS Installer** (`.pkg`, Apple Silicon) | `arm64` | [facetpp-0.1.0-macos-arm64.pkg](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-0.1.0-macos-arm64.pkg) |
| **macOS Installer** (`.pkg`, Intel) | `x86_64` | [facetpp-0.1.0-macos-x86_64.pkg](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-0.1.0-macos-x86_64.pkg) |

### Portable Archives & Checksums
| OS | Architecture | Download |
|---|---|---|
| **Linux** (glibc) | `x86_64` / `x64` | [facetpp-linux-x86_64.tar.gz](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-linux-x86_64.tar.gz) |
| **Linux** (static musl / Alpine / Nix) | `x86_64` / `x64` | [facetpp-linux-x86_64-musl.tar.gz](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-linux-x86_64-musl.tar.gz) |
| **Linux** (32-bit) | `x86` (`i686`) | [facetpp-linux-x86.tar.gz](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-linux-x86.tar.gz) |
| **Linux** | `arm64` (`aarch64`) | [facetpp-linux-arm64.tar.gz](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-linux-arm64.tar.gz) |
| **Linux** (32-bit ARM) | `armv7` (`armhf`) | [facetpp-linux-armv7.tar.gz](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-linux-armv7.tar.gz) |
| **macOS** (Apple Silicon) | `arm64` (`M1–M4`) | [facetpp-macos-arm64.tar.gz](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-macos-arm64.tar.gz) |
| **macOS** (Intel) | `x86_64` / `x64` | [facetpp-macos-x86_64.tar.gz](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-macos-x86_64.tar.gz) |
| **Windows** | `x86_64` / `x64` | [facetpp-windows-x86_64.zip](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-windows-x86_64.zip) |
| **Windows** | `arm64` (`aarch64`) | [facetpp-windows-arm64.zip](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-windows-arm64.zip) |
| **Windows** (32-bit) | `x86` (`i686`) | [facetpp-windows-x86.zip](https://github.com/mangowithyou/facetpp/releases/latest/download/facetpp-windows-x86.zip) |
| **Checksums** | All assets | [SHA256SUMS.txt](https://github.com/mangowithyou/facetpp/releases/latest/download/SHA256SUMS.txt) |
| **OpenBSD / FreeBSD / NetBSD / Solaris / Termux** | Source (`install.sh`) | [Latest Source Release](https://github.com/mangowithyou/facetpp/releases/latest) |

After installing a `.deb`, `.rpm`, `.pkg`, or `.exe`, run `facetpp-setup` to auto-detect and wire your AI coding apps (with `.AppImage`, run `./facetpp-x86_64.AppImage setup`).

---

## Compatible AI Coding Apps & LLMs

| Category | Supported Assistants & Formats | Integration |
|---|---|---|
| **Agentic IDEs & CLIs** | Google Antigravity, Claude Code, OpenAI Codex CLI / ChatGPT, Gemini CLI, OpenCode, Goose, Amp | Native `SKILL.md` / `AGENTS.md` / `CLAUDE.md` / `GEMINI.md` + local stdio MCP (`facet-mcp`) |
| **Editors & Extensions** | Cursor, Windsurf, VS Code / GitHub Copilot, Cline, Roo Code, Kilo Code, Continue.dev, Zed, Trae, JetBrains AI, Aider, Amazon Q Developer | Workspace rules + MCP config merging |
| **Any LLM / Local Models** | Ollama, LM Studio, llama.cpp, ChatGPT Projects, Claude Projects, OpenAI / Anthropic / OpenRouter APIs | [adapters/SYSTEM_PROMPT.md](adapters/SYSTEM_PROMPT.md), [llms.txt](llms.txt), [adapters/openai_tools.json](adapters/openai_tools.json), [adapters/anthropic_tools.json](adapters/anthropic_tools.json), [adapters/Modelfile.facetpp](adapters/Modelfile.facetpp) |
| **Any Custom App** | Anything else | Interactive `[m] Add manual app` or `--manual-app "Name:path[:mcp_json]"` |

---

## What Is Included

### Zero-Dependency Rust Core (`crates/`)
| Binary (Legacy Alias) | Purpose |
|---|---|
| `facetc` (`gemc`) | Flat-SSA `.fpp`/`.gpp` compiler, deterministic VM, self-healing JSON diagnostics + `patch`, `outline`, `fmt [--check]`, `stats`, `disasm`, `doc --json`, `.gemb` / `.gwasm` / C11 / WGSL / GLSL / SVG emission, and `ffmpeg` video render |
| `facet-vision` (`gem-vision`) | Headless image histogram/NaN/exposure inspection (`.ppm`, `.png`, `.jpg`, `.webp`, `.bmp`, `.tga`, incl. 16-bit P6 PPM), frame diffs, and OBJ manifold/topology checks |
| `facet-lift` (`gem-lift`) | Transpiler lifting JS/Three.js, Python, GDScript, `.tscn`, C#, Unreal C++ (`.cpp`/`.h`), Rust Bevy/`wgpu`, WGSL/GLSL/HLSL/USF shaders, and Blender `bpy` snippets to canonical `.fpp`/`.gpp` |
| `facet-ipc` (`gem-ipc`) | Capability-gated local IPC (`loopback` Unix sockets on POSIX, `tcp-loopback` on all OSes, and built-in WebSocket server) |
| `facet-mcp` (`gem-mcp`) | Zero-dependency JSON-RPC 2.0 stdio MCP server exposing **17** `facet_*` tools (also dispatches legacy `gem_*` tool names) |

### Compact Headless CLI Tools (`tools/`)
Pure-CLI companion utilities routed by [skill/facetpp/SKILL.md](skill/facetpp/SKILL.md) (legacy `gem-*` aliases installed automatically):
- `facet-video-sheet` — 3–5 FPS timestamped contact-sheet ("spreadsheet") generator with optional `--vision` (`facet-vision` luma/contrast/NaN stats) for animations, gameplay clips, and videos (used whenever an AI lacks native video input).
- `facet-unreal` — Zero-download **Unreal Engine 4 & 5** scaffolder (`.uproject` with `--engine-ver`, `DefaultEngine.ini`, `DefaultScalability.ini`, C++ `BreakableProp.{h,cpp}`, `.usf` HLSL shaders), CVar profiles, and static project audits — no UE install required.
- `facet-game-opt` — Cross-platform bug fixing & performance diagnostics (Linux, Windows, macOS, BSD; UTF-16LE-safe `.bak` config editing, shader caches, MangoHud CSV stats, `mem-tune`, standalone HTML report).
- `facet-clock-tune` — Cross-platform CPU & GPU AC-vs-battery power tuner & advisory (Linux sysfs/RAPL with thermal hysteresis, macOS `pmset`, Windows `powercfg`, OpenBSD `apm`, FreeBSD `powerd`).
- `facet-tex-gen` / `facet-orm-pack` / `facet-atlas` — 16 tileable PBR presets, ORM channel packing, and tight sprite/texture atlas packing.
- `facet-shader` / `facet-sfx-gen` — Lightweight Godot 4 / Unity / **UE4 & UE5 (`.usf` HLSL)** / WGSL shaders and 48 kHz 16-bit stereo WAV SFX packs.
- `facet-perf-audit` / `facet-xml` / `facet-android` / `facet-ref` / `facet-3dfind-prep` / `facet-doctor` — Godot 4 / Unity / **UE4 & UE5** bloat audits, UTF-16-safe XML, pure-Python APK inspection, `http(s)`-only visual references, Zip-Slip-safe 3D asset prep, and cross-platform health checks.

---

## Engineering Discipline, Model Tiers & Swarm Safety
- **No cutting corners — guessing is cutting corners.** Inspect, compile, or measure before stating facts, APIs, causes, or results.
- **Verify both success and impossibility.** Never claim code works without running it, and never claim a task cannot be done without verifying the exact technical blocker.
- **Honesty over silent substitutions.** If asked to port or rework an existing project and a faithful port is not feasible with current tooling, say clearly that you cannot and why — never quietly build a simplified clone the user didn't ask for.
- **3–5 FPS video/animation spreadsheets:** Use `facet-video-sheet` (`3`=slow, `4`=standard, `5`=fast action) whenever generating/reviewing animations, gameplay clips, or videos — unless the AI supports native video input directly.
- **Model tiers & collision-free swarms:** Tailored workflows for small/local LLMs, fast models, and frontier models plus 8-rule parallel swarm coordination — see [ai_model_tiers_and_swarm.md](skill/facetpp/references/ai_model_tiers_and_swarm.md).

---

## Quick Example

```sh
facetc check examples/openworld_slice.gpp   # legacy .gpp & .fpp both work
facetc build examples/openworld_slice.gpp -o out
facetc patch examples/broken_repair.gpp -o out/repaired.gpp
facet-doctor --deep
```

---

## Contributing & License
- See [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), and [SECURITY.md](SECURITY.md).
- Released under the OSI-approved [MIT License](LICENSE) (`Copyright (c) 2026 mangowithyou`).
