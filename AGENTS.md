# Facet++ Repository Instructions (AGENTS.md)

This repository contains the **Facet++** programming language (`.gpp`), its zero-dependency Rust toolchain (`facetc`, `facet-vision`, `facet-lift`, `facet-ipc`, `facet-mcp`), universal AI adapters (`adapters/`), and cross-platform installer (`setup.py`, `install.sh`, `install.ps1`).

- **Build:** `cargo build --release --workspace`
- **Verify examples:** `./target/release/facetc check examples/*.gpp` (or `facetc test examples`)
- **Language spec:** `spec/FACETPP_SPEC.md`
- **Skill guide:** `skill/facetpp/SKILL.md`
- **Zero bloat:** Do not introduce external Cargo dependencies, GUI frameworks, benchmarks, or platform-locked shell code. Keep `install.sh` strictly POSIX `#!/bin/sh` (OpenBSD/FreeBSD/NetBSD/macOS/Linux compatible).
- **Discipline (no cutting corners):** Guessing is cutting corners. Never fabricate outputs, APIs, or results. Verify with real tool output before claiming success or impossibility. Never silently substitute a simplified clone when asked to port/rework an existing project — if a faithful port is not feasible, verify why and tell the user honestly instead of building something unrequested.
- **Model tiers & swarm:** Adapt step size to capability (`local`: tiny edits + `facetc patch` + generators; `fast`: strict `read -> edit -> run -> verify` milestones; `frontier`: architecture + 3D/shaders under hard gates). In parallel swarms, enforce disjoint file ownership, isolated worktrees/branches, single-writer manifests/lockfiles, worker-scoped temp dirs, and serialized final builds (`skill/facetpp/references/ai_model_tiers_and_swarm.md`).
- **Video / animation inspection:** Use **3–5 FPS timestamped contact sheets** (`facet-video-sheet --fps 3|4|5`) when generating/reviewing animations, games, or videos — unless the AI supports native video input directly.
- **Safety:** `facet-game-opt` and `facet-clock-tune` must remain non-invasive (no anti-cheat bypass, no voltage/MSR writes, backups before config edits).
