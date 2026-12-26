---
name: facetpp
description: >-
  Cross-platform AI-native programming language (.fpp/.gpp -> .gemb / .gwasm / C11 /
  WGSL / GLSL / SVG) and engineering skill covering deterministic compilation,
  self-healing diagnostics, headless vision verification, reference-driven 3D
  modeling & PBR materials, rigging, cross-engine optimization, universal bug
  fixing, hardware-aware power tuning, and stereo procedural audio.
---

# Facet++ — Language & AI Engineering Skill

Works across **Linux, macOS, Windows, OpenBSD, FreeBSD, NetBSD, Solaris/illumos, WSL, and Termux**, and integrates with any AI coding assistant or LLM (Antigravity, Claude Code, OpenAI Codex / ChatGPT, Gemini CLI, Cursor, Windsurf, Copilot, Cline, Roo Code, Continue, Aider, OpenCode, Zed, Goose, Ollama, LM Studio, and custom agents).

Core binaries (`~/.facet++/bin` or `%USERPROFILE%\.facet++\bin`): `facetc`, `facet-vision`, `facet-lift`, `facet-ipc`, `facet-mcp`.
Companion CLI tools: `facet-ref`, `facet-perf-audit`, `facet-unreal`, `facet-video-sheet`, `facet-game-opt`, `facet-clock-tune`, `facet-shader`, `facet-atlas`, `facet-tex-gen`, `facet-sfx-gen`, `facet-orm-pack`, `facet-xml`, `facet-android`, `facet-3dfind-prep`, `facet-doctor`.

## Engineering Discipline

- **No cutting corners — guessing is cutting corners.** Never invent APIs, file contents, compiler errors, metrics, or test outcomes. Inspect, compile, measure, or read the actual output first.
- **Verify both "it works" and "it can't be done."** Before claiming success, run the compiler, test, or inspection tool and check the real output. Before claiming a task is impossible, verify the exact technical blocker (missing opcode, runtime/dependency gap, missing source/license, or hardware limit) — never guess a refusal either.
- **Honesty over silent substitutions.** Never silently replace what the user asked for with a simplified clone or "your own version." For example, if asked to port an entire existing project (such as rewriting Minecraft from Java into Facet++), first verify whether a faithful port is actually possible with the available tooling; if it is not, state clearly that you cannot do it and why (and what *is* feasible) instead of quietly building a lookalike the user never requested. Only narrow scope after explicit approval.
- **No invented preferences.** Keep work scoped to the request and ask before destructive changes or trade-offs.

## Model-Tier & Swarm Scaling

- **Small / Local LLMs:** Load only `adapters/SYSTEM_PROMPT.md` + 1 reference file; make 1-file/1-block edits; run `facetc check` + `facetc patch` after every change; prefer deterministic generators (`facet-unreal scaffold`, `facet-shader`, `facet-tex-gen`, `facet-sfx-gen`) over hand-written boilerplate.
- **Fast / Lightweight AI:** Follow strict `read -> edit -> run -> verify` milestones (blockout → verify → PBR → verify → rig/physics → verify → audio → audit). Never skip `facet-vision` or `facet-perf-audit`.
- **Frontier / High-Reasoning AI:** Design multi-file architecture, custom shaders, Blender `bpy` hard-surface sculpting, and rigs freely under Facet++'s hard gates (`facetc check`, `facet-vision`, zero bloat, real PBR, honesty).
- **Swarm / Multi-Agent:** Assign disjoint file ownership, isolate parallel authors in separate branches/worktrees, keep shared manifests/lockfiles (`Cargo.toml`, `Cargo.lock`, `project.godot`, `*.uproject`, `*.tscn`, `SKILL.md`, `README.md`) single-writer (coordinator only), use worker-scoped temp dirs, never run parallel `cargo build` on one `target/`, and report exact files/checks/unverified items. See [references/ai_model_tiers_and_swarm.md](references/ai_model_tiers_and_swarm.md).

## Core Workflow

1. **Compact `.fpp`/`.gpp` Code First:** Prefer Facet++ flat-SSA opcodes when emitting scenes, shaders, HUDs, or deterministic sims (`facetc check <file.fpp>` → inspect JSON diagnostic → `facetc patch <file.fpp> -o <fixed.fpp>` → `facetc build`; legacy `.gpp` also supported).
2. **Self-Healing Diagnostics:** Never guess compiler errors; parse JSON diagnostics (`E_TYPE_MISMATCH`, `E_USE_AFTER_MOVE`, `E_ARENA_OOB`, `E_CAP_DENIED`, `E_SHADER_PARAM`, `E_VRAM_BUDGET`) and apply `patch` automatically.
3. **Headless Visual & Video Verification:** Always inspect generated images (`.png`/`.ppm`/`.jpg`), OBJ meshes, and `.fpp`/`.gpp` scenes using `facet-vision` (or MCP `facet_vision_inspect`). When generating or reviewing **animations, games, cutscenes, or videos**, produce **3–5 FPS timestamped contact sheets ("spreadsheets")** via `facet-video-sheet --fps 3|4|5 --vision` (`3` FPS slow scenes, `4` FPS standard, `5` FPS fast combat/pans) and inspect every sheet — **UNLESS** the AI natively supports watching videos directly without converting to images.
4. **Reference-Driven Visuals & Real PBR:** Fetch 4–8 visual references before modeling recognizable subjects (`facet-ref fetch "<query>" --count 6`) and use tileable PBR textures (`facet-tex-gen`, 16 presets) instead of flat solid colors unless stylized shading is requested.
5. **Clean Self-Rigging & Interactive Physics:** Strip broken pre-rigs (`facet-3dfind-prep --strip-rig`), generate clean armatures (`facet_rig_kit.py`), attach rigged arms/hands for FPS viewmodels, and wire real rigidbody/destruction physics for action games.
6. **Cross-Engine Performance Hygiene:** Run `facet-perf-audit <project_dir>` on Godot 4, Unity, and Unreal Engine 4/5 projects to remove shadow-light spam, uncompressed VRAM textures, and hot-loop allocations.
7. **Universal Bug Fixing & Power Tuning:** Use `facet-game-opt` (read-only logs, UTF-16LE-safe backup-first XML/JSON/INI editing, MangoHud CSV stats, `mem-tune`) and `facet-clock-tune` (Linux Intel/AMD AC-vs-battery tuning with thermal hysteresis and stock restore on battery/exit). Never bypass anti-cheat/DRM or touch voltages/MSRs.
8. **Stereo Procedural Audio:** Generate 48 kHz 16-bit stereo WAV assets (`facet-sfx-gen --pack all`), never low-rate mono beeps.

## Tool & Reference Routing

| Capability | Command | Reference |
|---|---|---|
| Facet++ Language & Opcodes | `facetc <check\|build\|run\|inspect\|outline\|patch\|fmt [--check]\|stats\|test\|export\|render\|disasm\|doc>` | [references/opcodes_and_bridges.md](references/opcodes_and_bridges.md) |
| Headless Vision & Topology | `facet-vision <image\|mesh\|diff\|selftest>` | [references/native_vs_gempp_vision.md](references/native_vs_gempp_vision.md) |
| Transpilation (JS/Py/GD/C#/UE C++/Rust/WGSL/bpy) | `facet-lift <input> -o <out.fpp>` | [references/code_conversion_and_scripting.md](references/code_conversion_and_scripting.md) |
| Universal Bug Fixing & Diagnostics | `facet-game-opt <sysinfo\|gamemode\|mem-tune\|find-configs\|thermals\|shader-cache\|launch-opts\|config\|log\|csv\|mods\|legacy\|compare\|html-report>` | [references/pc_game_optimization_and_debugging.md](references/pc_game_optimization_and_debugging.md) |
| CPU & GPU Power Tuning (All OSes) | `facet-clock-tune <status\|audit\|profiles\|apply\|daemon\|export-rules>` | [references/cpu_igpu_clock_tuning.md](references/cpu_igpu_clock_tuning.md) |
| Tileable PBR Textures & ORM | `facet-tex-gen --preset <p> -o <dir>` / `facet-orm-pack -o orm.png` | [references/modeling_and_materials_guide.md](references/modeling_and_materials_guide.md) |
| Rigging, Physics & FPS Arms | `facet-3dfind-prep <file> --strip-rig` / `facet_rig_kit.py` | [references/rigging_and_fps_viewmodel_guide.md](references/rigging_and_fps_viewmodel_guide.md) |
| Destruction & Physics Templates | `scripts/templates/breakable_prop.gd` / `BreakableProp.cs` | [references/physics_and_destruction_guide.md](references/physics_and_destruction_guide.md) |
| Stereo SFX Packs (48 kHz) | `facet-sfx-gen --pack zombies\|ui\|souls\|charging\|retro\|all -o <dir>` | [references/audio_design_guide.md](references/audio_design_guide.md) |
| Shaders, Atlases & Budgets | `facet-shader <list\|gen ...>` / `facet-atlas <dir> -o atlas.png` | [references/perf_and_gpu_budgets.md](references/perf_and_gpu_budgets.md) |
| Unreal Engine 4 & 5 (No UE Install Needed) | `facet-unreal <scaffold [--engine-ver X.Y]\|cvars\|audit\|shader>` | [references/unreal_engine_guide.md](references/unreal_engine_guide.md) |
| Godot 4, Unity & UE4/UE5 Perf Audit | `facet-perf-audit <project_dir>` | [references/unity_guide.md](references/unity_guide.md) |
| Video & Multi-View Rendering | `facetc render <scene.fpp\|.gpp> -o out.mp4` | [references/video_and_rendering_guide.md](references/video_and_rendering_guide.md) |
| Video / Animation Spreadsheets (3–5 FPS) | `facet-video-sheet <video_or_frames> -o <dir> --fps 3\|4\|5 [--vision]` | [references/video_and_rendering_guide.md](references/video_and_rendering_guide.md) |
| Android APK & ADB Inspection | `facet-android <apk\|devices\|perf\|logcat\|install>` | [references/android_adb_apk_guide.md](references/android_adb_apk_guide.md) |
| XML Utilities (UTF-16 safe, entity-guarded) | `facet-xml <validate\|query\|diff\|format\|set [--dry-run] [--no-indent]>` | [references/pc_game_optimization_and_debugging.md](references/pc_game_optimization_and_debugging.md) |
| Visual Reference Fetcher | `facet-ref <fetch\|analyze\|clean>` | [references/native_vs_gempp_vision.md](references/native_vs_gempp_vision.md) |
| Model Tiers & Swarm Coordination | MCP `facet_design_guide` (`tier`: `local\|fast\|frontier\|swarm\|all`) | [references/ai_model_tiers_and_swarm.md](references/ai_model_tiers_and_swarm.md) |
| Toolchain Health Audit | `facet-doctor [--deep]` | — |
