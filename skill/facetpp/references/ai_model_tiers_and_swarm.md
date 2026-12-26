# AI Model-Tier Scaling & Collision-Free Swarm Protocol

Facet++ adapts to **any** model capability tier — from compact local LLMs to fast lightweight assistants and frontier reasoning models — and prevents breakage when multiple agents work in parallel.

---

## 1. Model-Tier Adaptation

| Tier | Typical Models | Working Strategy |
|---|---|---|
| **Local / Small LLM** | Quantized 3B–14B open models (Ollama, LM Studio, llama.cpp) | **Tiny deterministic steps.** Load only `adapters/SYSTEM_PROMPT.md` plus **one** reference file at a time (never dump every doc). Edit 1 file / 1 opcode block per step. Run `facetc check` after every edit and rely on `facetc patch` JSON repairs instead of free-form debugging. Prefer generators (`facet-unreal scaffold`, `facet-shader`, `facet-tex-gen`, `facet-sfx-gen`, `facet-lift`) over hand-writing large boilerplate. |
| **Fast / Lightweight AI** | Flash / mini / haiku-class coding models | **Checkpoint-driven execution.** Fast at scaffolding, audits, and repetitive edits, but prone to rushing, skipping multi-angle checks, or guessing APIs. Split work into discrete milestones (`blockout -> verify -> PBR -> verify -> rig/physics -> verify -> audio -> audit`). Enforce `read -> edit -> run -> verify` on every step, fetch references before modeling, and never skip `facet-vision` or `facet-perf-audit`. |
| **Frontier / High-Reasoning AI** | Flagship coding & 3D/multimodal reasoning models | **Constraint- and outcome-driven execution.** Capable of multi-file architecture, custom shaders, hard-surface Blender `bpy` sculpting, procedural rigging, C++/Rust systems, and critical visual review. Provide goals, budgets, interfaces, and acceptance criteria instead of micromanaged recipes — while keeping the exact same hard gates (`facetc check`, `facet-vision`, `facet-perf-audit`, zero bloat, real PBR, and honesty over silent substitutions). |

*Tip:* Call MCP tool `facet_design_guide` with `{"tier": "local" | "fast" | "frontier" | "swarm" | "all"}` to pull only the rules relevant to the current agent.

---

## 2. Collision-Free Swarm & Multi-Agent Protocol

When running subagents, worktrees, or a multi-agent swarm on a shared repository or game project, follow these **8 invariants** to prevent overwrites, broken builds, and silent drift:

1. **Disjoint File Ownership:** Assign non-overlapping files/directories *before* spawning workers (e.g., Worker A owns `assets/textures/`, Worker B owns `src/audio/`, Worker C owns `src/physics/`, Coordinator owns scene wiring). Two writers must never touch the same file at the same time.
2. **Workspace Isolation:** Give concurrent code/asset authors isolated branches or git worktrees (`share` / `branch` workspace mode). Reserve the shared working copy strictly for read-only auditors, researchers, and reviewers.
3. **Single-Writer Shared Manifests & Lockfiles:** Only **one** designated coordinator/integrator may edit shared registries: `Cargo.toml`, `Cargo.lock`, `project.godot`, `*.uproject`, `*.tscn`, `*.unity`, `SKILL.md`, `README.md`, `CHANGELOG.md`, `adapters/*.json`, and MCP config files. Workers emit patch notes or standalone files for the integrator to wire in.
4. **Contract-First Interfaces:** Lock down function signatures, struct fields, `.fpp`/`.gpp` capability masks, bone names, asset filenames, and JSON schemas *before* fanning out parallel work.
5. **Worker-Scoped Temp & Output Paths:** Never write to shared scratch paths like `/tmp/out.png` or `build/temp/`. Prefix every scratch directory with `<worker_id>` (e.g., `<temp>/facetpp_<worker_id>/...`).
6. **Serialize Contended Tooling:** Do not run concurrent `cargo build` jobs against the same `target/` directory or concurrent writes to the same config file. Use per-worker `CARGO_TARGET_DIR` (or run only fast syntax checks per worker and let the coordinator execute the final workspace build once).
7. **Re-Check Before Merge & Safe Conflict Recovery:** Re-read `git status` / `git diff` before integrating each slice. If a merge conflict or build failure happens, **pause parallel writes**, isolate the failing slice, fix and verify on one branch, then resume. Never blindly overwrite another worker's changes or run destructive `git reset --hard`.
8. **Honest Structured Handoffs:** Every worker reports:
   - **Files changed** (exact paths)
   - **Commands run & exit status** (no unrun claims)
   - **Blockers / interface requests** (for the coordinator)
   - **Unverified items** (explicitly flagged rather than guessed)

### Recommended Swarm Role Split
- **Coordinator / Integrator** *(Frontier tier)* — defines contracts, owns manifests/lockfiles, merges slices sequentially, runs final build/CI verification.
- **Specialists** *(Frontier or Fast tier)* — isolated modules (3D asset scripts, shaders, physics, audio, language crates) with disjoint paths.
- **Small / Local Workers** *(Local tier)* — narrow mechanical tasks (single-file `.fpp`/`.gpp` edits validated via `facetc patch`, running `facet-tex-gen` / `facet-sfx-gen`, read-only `facet-perf-audit` / `facet-vision` checks).
- **Verifier / Reviewer** *(Read-only)* — runs audits, inspects screenshots/logs, and flags regressions without editing author files.
