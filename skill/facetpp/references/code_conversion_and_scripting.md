# Code Conversion & General Scripting Guide (`facet-lift` v0.3)

## Supported Conversion Modes (Auto-Detected by Extension & Content)
1. **Python Compute Scripts (`*.py`) → Native C11 `-O3` Facet++**
   - Detects loop/bitwise/accumulator scripts (e.g., Collatz, hash-mix, range sums) and emits real runnable `.fpp` (legacy `.gpp`) functions (`D`, `lp`/`nl`, `wl`/`nw`, `B`/`L`/`J`, `add`/`sub`/`mul`/`ban`/`bor`/`xor`/`shl`/`shr`, `R`).
   - Compile natively: `facetc build out.fpp -o build` (legacy `.gpp` also accepted) → ~2 MB RSS, ~30–200× faster than CPython!
2. **Game & Shader Scripts (`*.gd`, `*.cs`, `*.cpp`, `*.h`, `*.hpp`, `*.rs`, `*.wgsl`) → Canonical SoA ECS Facet++**
   - Maps `_physics_process`, `Update()`, Unreal `UCLASS`/`AActor`/`Tick`/`LineTraceSingleByChannel`/`AddImpulse`, Rust Bevy/`wgpu`, and WGSL into `E` SoA tables + `et` fixed timestep + `D 0` tick + `eb`/`gp`/`gr`/`go` + streaming hints.
3. **3D/UI Apps (`*.js` Three.js / Electron) → Facet++ + `.gwasm` + `facet-load.js`**
   - Drops Chromium/Node overhead (`< 40 MB` native target vs 500 MB+ Electron; `5.7 KB gz` web bridge).

## Typed Arena Arrays (Critical for Speed & RAM!)
Always pick the **tightest element type** for `a <dst> <aid> <type> <count>`:
- `b` → `uint8_t*` (**1 B/elem** — use for Sieves, occupancy grids, voxel flags!)
- `i` / `u` → `int32_t*` / `uint32_t*` (**4 B/elem**)
- `l` → `int64_t*` (**8 B/elem** — FNV-1a, large indices, 64-bit hashes)
- `f` / `d` → `float*` / `double*` (**4 B / 8 B** — physics, audio DSP, math!)

## Scripting I/O Opcodes (Capability-Gated)
- `ps <str_id>` | `pi <reg>` | `pf <reg>` — stdout string / int64 / float64 print.
- `io <dst_len:reg> <str_id>` — query file byte size (requires `FS_RO=128` in `P`).
- `iw <str_id> <reg>` — write int64 checkpoint to file (requires `FS_RW=256` in `P`).
