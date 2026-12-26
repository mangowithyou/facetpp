# Facet++ v0.1 Formal Language & Runtime Specification

Status: v0.1 Implemented Reference Spec
Target Audience: Autonomous LLM/agent code generators, compilers, verifiers (zero human ergonomics).

---

## 1. Design Thesis & BPE Token-Density Rules

Facet++ eliminates syntactic elements that exist solely for human aesthetics and instead optimizes directly for:

1. **Minimal BPE token count per semantic operation**
   - Every opcode is a 1-to-3-character pure ASCII identifier (`m`, `P`, `A`, `E`, `G`, `F`, `k`, `add`, `es`, `eb`, `gm`, `gs`, `vi`, `vm`, `vc`, `ow`, `oc`, etc.).
   - No symbol soup (`~!@#$%^&*{}[];:()`). Modern BPE tokenizers (cl100k_base, o200k_base, SentencePiece variants) encode ` <single-ascii-letter>` and `<1..3-digit-int>` as 1 token each, while punctuation chains split into 1 token per glyph.
   - Exactly **one valid syntactic form** per operation (canonical determinism). Zero synonyms, zero optional semicolons, zero optional commas, zero comments inside `.fpp` / legacy `.gpp` source units.
2. **Flat, context-free SSA / Polish linear structure**
   - Every statement occupies exactly one line: `<opcode> <operand_0> <operand_1> ...`.
   - Zero nested expressions, zero indentation sensitivity, zero brace matching across 100k-line files.
   - All registers are plain non-negative integers (`0`, `1`, `2`, ...) — no `r` prefix, no arbitrary variable names. Opcodes have fixed typed operand slots so register IDs and immediates are never ambiguous.
   - Functions use flat numeric IDs (`D 0 ...`), numeric labels (`L 0`), and a single `Q` terminator.
3. **LLM-trivial memory safety without Rust lifetimes**
   - Zero garbage collector, zero hidden heap allocations, zero lifetime parameters (`'a`, `'b`).
   - All dynamic data lives inside explicitly declared **Arenas** (`A <id> <bytes> <kind>`).
   - Handles carry static ownership state: `Live`, `Moved` (after `mv`), `Borrowed` (after `br`), `Dropped` (after `dr` or `rs <arena_id>`). Violations emit deterministic one-turn JSON repair patches.
4. **Why this scales to AAA open-world games (e.g., *GTA 6*-class)**
   - **Data-Oriented ECS (`E`)**: Structure-of-Arrays (SoA) column storage in contiguous arenas enables SIMD batch updates (`eb`) with zero pointer chasing and predictable L1/L2 cache lines.
   - **Deterministic Async Streaming (`gd`/`gu`)**: Space is partitioned into fixed-size chunks with radial LOD rings (`LOD 0..N-1`) and a hard arena/VRAM budget (`lk`). As the camera moves, far chunks evict in O(1) without GC pauses.
   - **Zero-copy AI verification (`V`)**: Headless execution steps any seed-locked simulation by `N` frames and emits a compact machine-readable manifest (entity AABBs, frustum visibility, clipping pairs, mesh manifold/normal checks, exposure/luminance histograms, NaN shader flags) in milliseconds instead of decoding PNG screenshots.
   - **Zero-overhead OS & Web reach**: Native C11/machine-code backend targets < 40 MB RAM everyday GUI/overlay apps (no bundled Chromium/JVM), while `facet-load.js` (<= 15 KB gzipped) mounts `.gwasm`/`.gemb` bundles in any browser via WebGPU (with automatic WebGL2/Canvas2D fallback).

### Deleted Human Features (Exhaustive)
- Comments (`//`, `/* */`, `#`) — human annotations live in external sidecar docs (`ANNOTATIONS.md`).
- Variable/function/class naming in executable IR — replaced by integer IDs + optional string-intern table (`S`).
- Braces, parentheses, semicolons, commas, colons, indentation blocks.
- Implicit coercions, operator precedence rules, method chaining, OOP inheritance, exceptions, closures with hidden heap captures, garbage collection, borrow-checker lifetime annotations.

---

## 2. Formal EBNF Grammar

```ebnf
program    := { line NL } [ line ] EOF ;
line       := opcode { SP atom } ;
opcode     := ALPHA [ ALPHA | DIGIT ] [ ALPHA | DIGIT ] ;   (* canonical fixed table in §3 *)
atom       := int | float | ident | string ;
int        := [ "-" ] DIGIT { DIGIT } ;
float      := [ "-" ] DIGIT { DIGIT } "." DIGIT { DIGIT } [ ("e"|"E") [ "-" ] DIGIT { DIGIT } ] ;
ident      := ALPHA { ALPHA | DIGIT | "_" } ;
string     := DQUOTE { char_no_quote | ESC } DQUOTE ;
SP         := " " ;                       (* strictly single ASCII space *)
NL         := "\n" ;
```

Rules:
- Leading spaces, trailing spaces, tabs, multiple consecutive spaces, and empty lines are forbidden in strict canonical mode (the lexer records exact byte/token offset and emits `E_FORMAT` when violated, with one-turn patch; `facetc --lenient` is not permitted for strict `.fpp`/`.gpp` modules so every AI emits identical output).
- Note: a single trailing `\n` at EOF is canonical POSIX standard and permitted.
- String literals are restricted to `S <str_id> "<text>"` (module metadata, asset keys, IPC paths, FFI symbol names).

---

## 3. Canonical Opcode Reference

### 3.1 Type Codes (1 token each)
| Code | Type | Size (bytes) | Alignment |
|---|---|---:|---:|
| `i` | `i32` | 4 | 4 |
| `l` | `i64` | 8 | 8 |
| `u` | `u32` | 4 | 4 |
| `f` | `f32` | 4 | 4 |
| `d` | `f64` | 8 | 8 |
| `h` | `f16` | 2 | 2 |
| `b` | `bool` | 1 | 1 |
| `z` | `vec2<f32>` | 8 | 8 |
| `v` | `vec3<f32>` | 12 | 16 (SoA padded) |
| `w` | `vec4<f32>` / `quat` / `rgba` | 16 | 16 |
| `x` | `mat4<f32>` | 64 | 16 |
| `t` | `tensor<f32>` | 16 (ptr+len) | 8 |
| `p` | `ptr<arena>` | 8 | 8 |
| `s` | `str_ref` | 4 | 4 |

### 3.2 Module, Capabilities & String Table
| Opcode | Operands | Semantics |
|---|---|---|
| `m` | `<id:ident> <ver:int> <flags:int>` | Module header. `ver=1`. `flags`: 1=native, 2=wasm, 4=webgpu, 8=ipc, 16=headless_v. |
| `P` | `<mask:int>` | Sandbox capability mask: 1=window, 2=overlay, 4=input_read, 8=input_inject, 16=ipc, 32=audio, 64=net, 128=fs_ro, 256=fs_rw, 512=gpu. |
| `S` | `<str_id:int> <val:string\|ident>` | Intern static string into slot `str_id` (zero heap alloc). |

### 3.3 Memory, Arenas & Linear Ownership (`A`)
| Opcode | Operands | Semantics |
|---|---|---|
| `A` | `<aid:int> <bytes:int> <kind:int>` | Declare arena (`kind`: 0=scratch, 1=persistent, 2=gpu_staging, 3=stream_chunk, 4=ipc_ring). |
| `lk` | `<aid:int> <budget_bytes:int>` | Lock hard RAM/VRAM budget ceiling on arena `aid`. |
| `a` | `<dst:reg> <aid:int> <type> <count:int>` | Allocate linear slice handle in arena `aid` (checked against capacity). |
| `mv` | `<dst:reg> <src:reg>` | Linear ownership move; marks `src` moved. |
| `cp` | `<dst:reg> <src:reg>` | Explicit value copy (`src` remains live). |
| `br` | `<dst:reg> <src:reg>` | Immutable borrow token of `src`; forbids `wr` on `src` until `dr <dst>`. |
| `rw` | `<dst:reg> <ptr:reg> <idx:int>` | Bounds-checked read at `idx`. |
| `wr` | `<ptr:reg> <idx:int> <val:reg>` | Bounds-checked write at `idx` (forbids moved/borrowed targets). |
| `dr` | `<ptr:reg>` | Explicit linear drop (or release borrow token). |
| `rs` | `<aid:int>` | O(1) arena reset; invalidates all live handles belonging to `aid`. |

### 3.4 Constants, Scalar, Vector, SIMD & Tensor Ops
| Opcode | Operands | Semantics |
|---|---|---|
| `k` | `<dst:reg> <type> <imm...>` | Load immediate scalar/vec2/vec3/vec4/str/bool constant. |
| `add` `sub` `mul` `div` `mod` | `<dst> <a> <b>` | Typed arithmetic (scalars & elementwise vectors). |
| `fma` | `<dst> <a> <b> <c>` | Fused multiply-add `a*b+c`. |
| `min` `max` | `<dst> <a> <b>` | Component-wise min/max. |
| `cl` | `<dst> <x> <lo> <hi>` | Clamp `x` to `[lo, hi]`. |
| `sin` `cos` `sq` `ab` `fl` | `<dst> <a>` | Trig, sqrt, abs, floor. |
| `dot` `crs` | `<dst> <a> <b>` | Vector dot/cross product. |
| `nrm` | `<dst> <a>` | Normalize vector (safe epsilon guard against div-by-zero). |
| `lrp` | `<dst> <a> <b> <t>` | Linear interpolation `a + (b-a)*t`. |
| `eq` `ne` `lt` `le` `gt` `ge` | `<dst> <a> <b>` | Comparison producing `b`. |
| `and` `or` | `<dst> <a> <b>` | Logical binary op on `b`. |
| `not` | `<dst> <a>` | Logical negation. |
| `pk` | `<dst> <x> <y> <z>` | Pack 3 `f` regs into `v` (`vec3<f32>`). |
| `pk4` | `<dst> <x> <y> <z> <w>` | Pack 4 `f` regs into `w` (`vec4<f32>`). |
| `up` | `<dst> <vec_reg> <lane:int>` | Unpack scalar lane `0..3`. |
| `tm` | `<dst> <a> <b>` | SIMD tensor elementwise multiply (checks matching lengths). |
| `tr` | `<dst> <a> <op:int>` | Tensor reduction (`0`=sum, `1`=min, `2`=max, `3`=mean). |

### 3.5 Functions & Flat Control Flow
| Opcode | Operands | Semantics |
|---|---|---|
| `D` | `<fn_id:int> <ret_type\|0> <n_params:int> {type}` | Start function (`0` = void return). Params bind to regs `0..n-1`. |
| `L` | `<lbl:int>` | Numeric basic block label. |
| `J` | `<lbl:int>` | Unconditional jump to `lbl` within same function. |
| `B` | `<cond:reg> <then_lbl:int> <else_lbl:int>` | Branch on bool register `cond`. |
| `lp` | `<idx:reg> <count:reg>` | Begin counted loop (`idx = 0..count-1`). |
| `nl` | (none) | End innermost `lp` loop. |
| `C` | `<dst:reg> <fn_id:int> <argc:int> {arg_reg}` | Call function (arity & types statically checked). |
| `R` | `<reg>` | Return register value. |
| `rv` | (none) | Void return. |
| `Q` | (none) | End function body. |

### 3.6 Data-Oriented SoA ECS (`E`)
| Opcode | Operands | Semantics |
|---|---|---|
| `E` | `<tid:int> <cap:int> <aid:int> <ncols:int> {col}` | Declare SoA ECS table inside arena `aid`. Columns: `p`(pos v), `v`(vel v), `r`(rot v), `s`(scale v), `h`(half_extents v), `c`(color w), `k`(kind u), `f`(flags u), `e`(energy f), `m`(mesh u), `g`(chunk u). |
| `et` | `<hz:int>` | Fixed-timestep tick frequency (1..480 Hz). |
| `es` | `<dst_eid:reg> <tid:int> <kind:int>` | Spawn entity slot in table `tid`. |
| `ef` | `<tid:int> <count:int> <seed:int> <mode:int>` | Deterministic procedural batch spawn (`0`=city_vehicles, `1`=npcs_grid, `2`=city_blocks, `3`=terrain_tiles, `4`=sparkles_ring). |
| `ep` | `<tid:int> <eid:reg> <col> <val:reg>` | Set component column for entity `eid`. |
| `eg` | `<dst:reg> <tid:int> <eid:reg> <col>` | Read component column for entity `eid`. |
| `eb` | `<tid:int> <op:int> <dt:reg>` | SIMD batch update (`0`=integrate pos+=vel*dt, `1`=gravity, `2`=ground_clamp, `3`=city_bounds_wrap, `4`=hover_bob, `5`=orbit_sparkle). |
| `ek` | `<tid:int> <eid:reg>` | Kill/despawn entity slot. |
| `ec` | `<dst:reg> <tid:int>` | Active entity count in table `tid`. |

### 3.7 GPU, Procedural Geometry, Physics, Audio, Netcode & Streaming (`G`)
| Opcode | Operands | Semantics |
|---|---|---|
| `G` | `<backend:int> <w:int> <h:int> <flags:int>` | Init GPU (`0`=auto/webgpu, `1`=vulkan, `2`=dx12, `3`=metal, `4`=webgl2, `5`=canvas2d, `6`=headless_sw). |
| `gm` | `<mid:int> <kind:int> <aid:int> <p0:int> <p1:int> <p2:int>` | Synthesize mesh into arena (`0`=box, `1`=terrain_grid, `2`=cylinder, `3`=sphere, `4`=city_tower, `5`=vehicle_hull, `6`=npc_capsule, `7`=cursor_shard, `8`=torus, `9`=cone, `10`=mascot_shell). |
| `gs` | `<sid:int> <kind:int> <p0:int> <p1:int> <p2:int>` | Synthesize shader (`0`=pbr_lit, `1`=unlit_emissive, `2`=terrain_triplanar, `3`=cursor_glow_sdf, `4`=sky_atm). Params: `p0`=roughness 0..100, `p1`=metallic 0..100, `p2`=exposure 1..1000. |
| `gl` | `<lid:int> <kind:int> <x:f> <y:f> <z:f> <intensity:f>` | Light (`0`=dir, `1`=point, `2`=spot, `3`=ambient). |
| `gc` | `<px:f> <py:f> <pz:f> <tx:f> <ty:f> <tz:f> <fov:f> <near:f> <far:f>` | Camera intrinsics/extrinsics. |
| `gi` | `<tid:int> <mid:int> <sid:int>` | Register instanced draw batch bound to ECS table `tid`. |
| `gd` | `<aid:int> <chunk_sz:int> <grid_r:int> <lod_n:int> <vram_mb:int>` | Configure open-world async chunk/LOD streamer + VRAM budget. |
| `gu` | `<cx:f> <cy:f> <cz:f>` | Step streamer focus; computes active/evicted chunks & LOD bands. |
| `gb` | `<tid:int>` | Build/update BVH over table `tid` AABBs. |
| `gr` | `<dst:reg> <ox:f> <oy:f> <oz:f> <dx:f> <dy:f> <dz:f> <maxd:f>` | BVH raycast query returning nearest hit distance (`-1.0` on miss). |
| `gp` | `<tid:int> <mode:int>` | Physics broadphase/response (`0`=record contacts, `1`=resolve bounce, `2`=ground clamp). |
| `gn` | `<tid:int> <tick:reg>` | Netcode delta-sync frame encoder; records changed entity count. |
| `ga` | `<aid_snd:int> <kind:int> <freq:f> <gain:f>` | Procedural audio cue (`0`=sine, `1`=engine_hum, `2`=ui_chime, `3`=click_pulse). |
| `go` | `<tid:int> <mode:int>` | Render frame (`0`=opaque_pbr, `1`=overlay_2d, `2`=sky+opaque+overlay). |
| `gx` | `<dst_ms:reg> <steps:int>` | Advance simulation deterministically by `steps` fixed ticks. |
| `gw` | `<sid:int> <x:f> <y:f> <z:f>` | Shader compute probe (guards against NaN/Inf). |

### 3.8 Vision, 3D Mesh & Headless Introspection (`V`)
| Opcode | Operands | Semantics |
|---|---|---|
| `vs` | `<slot:int>` | Snapshot active framebuffer into diff slot `0` or `1`. |
| `vi` | `<dst:reg> <target:int>` | Image stats (luminance 16-bin histogram, RGB mean, edge density, dark/bright flags, NaN pixels). |
| `vm` | `<dst:reg> <mid:int>` | 3D mesh check (tris, verts, degenerate tris, non-manifold edges, flipped normals, watertight, UV coverage, LOD ratio). |
| `vd` | `<dst:reg> <slot_a:int> <slot_b:int>` | Frame-to-frame perceptual diff (MSE, PSNR, SSIM-lite, changed %, changed AABB). |
| `vf` | `<dst:reg> <tid:int>` | Frustum culling & occlusion visibility report. |
| `vc` | `<dst:reg> <tid:int>` | Pairwise AABB clipping, penetration depth, z-fighting candidates, physics contacts. |
| `ve` | `<str_id:int>` | Emit full compact `V` manifest JSON to sink designated by `str_id` (or `"-"` for stdout). |

### 3.9 OS Control, Overlay & Agent IPC (`O` — capability-gated!)
| Opcode | Operands | Cap Bit | Semantics |
|---|---|---|---|
| `ow` | `<w:int> <h:int> <flags:int>` | 1 (or 2 if overlay flag `16`) | Create window/overlay (`1`=transparent, `2`=click_through, `4`=topmost, `8`=borderless, `16`=overlay). |
| `oc` | `<x:f> <y:f> <glow:f> <trail:int> <state:int>` | 2 | Update floating cursor visual state. |
| `oi` | `<dst:reg> <str_id:int>` | 16 | Bind IPC endpoint (`unix://`, `tcp://`, `ws://`). |
| `op` | `<dst:reg> <tid:int>` | 16 | Poll incoming IPC commands into state/cursor table. |
| `ox` | `<kind:int> <x:f> <y:f>` | 8 | Inject input event (`0`=move, `1`=click, `2`=key). |
| `om` | `<dst:reg> <str_id:int>` | 16 | Publish telemetry packet to connected agent. |

### 3.10 C-ABI & Web FFI (`F`)
| Opcode | Operands | Semantics |
|---|---|---|
| `F` | `<fid:int> <str_id:int> <ret_type\|0> <n_args:int> {type}` | Declare foreign C-ABI / WASM host import. |
| `fc` | `<dst:reg> <fid:int> <argc:int> {arg_reg}` | Invoke foreign function with checked signature. |
| `fw` | `<fid:int> <str_id:int>` | Export Facet++ function `fid` under symbol `str_id`. |

### 3.11 Facet++ v0.3 Video Timeline, Cycles Rendering & Scripting I/O
| Opcode | Operands | Semantics |
|---|---|---|
| `kf` | `<track:int> <frame:int> <px:f> <py:f> <pz:f> <tx:f> <ty:f> <tz:f>` | Smoothstep-interpolated camera/target keyframe. |
| `an` | `<fps:int> <frames:int> <w:int> <h:int> <codec:int> <sid:int>` | Render sequence (`0`=H.264 MP4, `1`=VP9 WebM, `2`=GIF). |
| `rt` | `<samples:int> <bounces:int> <denoise:int>` | Offline Blender Cycles path-tracing hints. |
| `au` | `<track:int> <start_frame:int> <sid:int>` | Attach WAV audio track muxed by `ffmpeg`. |
| `ps` `pi` `pf` | `<sid\|reg>` | Print interned string / int64 / float64 to stdout. |
| `io` `iw` | `<dst_len> <sid>` / `<sid> <reg>` | Read file size (`FS_RO=128`) / write int64 checkpoint (`FS_RW=256`). |

### 3.12 Facet++ v0.5 Extended 2D Vector HUD & CLI Subcommands
| Opcode | Operands | Semantics |
|---|---|---|
| `ar` | `<cx:f> <cy:f> <r:f> <start_deg:f> <sweep_deg:f> <stroke> <sw:f>` | Rounded-cap circular SVG arc / gauge (progress, battery, HP rings). |
| `tx` | `<x:f> <y:f> <size:f> <color> <anchor> <str_id\|tok>` | XML-escaped SVG text label (resolves interned `S` IDs when integer). |
| `lg` | `<x0:f> <y0:f> <x1:f> <y1:f> <c0> <c1>` | Linear gradient backdrop definition + full-canvas fill rect. |

Key `facetc` subcommands: `outline`, `fmt [--write|--check]`, `stats`, `test <file|dir>`, `disasm`, `doc [--json]`.

---

## 4. Arena Memory Safety Contract

1. Every arena `aid` has a fixed upper byte ceiling `bytes` declared at module scope and an optional tighter budget lock `lk`.
2. Static allocations `a` bump the compile-time high-water mark `used[aid]`. If `used[aid] + align(sizeof(type) * count, 16) > bytes`, compilation fails with `E_ARENA_OOB`.
3. Every register holding an arena handle tracks `(arena_id, type, len, epoch, state)` where `state ∈ {Live, Moved, Borrowed(owner), Dropped}`.
4. `rs <aid>` increments `epoch[aid]`. Any subsequent access to a handle with an older `epoch[aid]` fails with `E_USE_AFTER_RESET`.
5. `mv dst src` transitions `src` to `Moved`. Any subsequent read/write/move/borrow of `src` fails with `E_USE_AFTER_MOVE`.
6. `br dst src` marks `src` as borrowed (incrementing borrow count). `wr` on `src` while `borrows > 0` fails with `E_ALIAS_MUT` until `dr dst`.
7. Zero garbage collector, zero reference-counting atomics on hot paths, zero hidden `malloc`.

---

## 5. Open-World Chunk/LOD Streaming Budget Model

For `gd <aid> <chunk_sz> <grid_r> <lod_n> <vram_mb>`:
- Total resident grid diameter: `D = 2 * grid_r + 1`, active chunk count: `N_c = D * D`.
- Per-chunk estimated resident GPU/CPU footprint model (v0.1 reference):
  - `LOD 0` (Chebyshev ring `<= 1`): 100% base budget (2.0 MB/chunk default budget unit)
  - `LOD 1` (ring `2`): 35% (0.7 MB/chunk)
  - `LOD 2` (ring `3`): 12% (0.24 MB/chunk)
  - `LOD k >= 3`: `2.0 / 4^k` MB/chunk
- `facetc` sums the worst-case resident footprint across all `N_c` active chunks. If it exceeds `min(vram_mb, arena_budget_mb)`, compilation fails with `E_VRAM_BUDGET` and proposes a deterministic reduced `grid_r` or increased `vram_mb` patch.
- On `gu cx cy cz`, chunks are keyed by `(floor(cx / chunk_sz), floor(cz / chunk_sz))`; newly entering cells load deterministically, exiting cells evict in O(1), and draw counters track active instances per LOD ring.

*(Note: Production AAA titles substitute actual measured compressed BC7/ASTC texture mip & meshlet byte budgets into the same ring equation.)*

---

## 6. Multi-Target Native & Web Matrix

| Target | Emitter / Runtime | Graphics Backend | Status in v0.1 |
|---|---|---|---|
| Linux x86_64/ARM64 | `.c` (C11) -> `cc -O3` + `.gemb` VM | Vulkan (ABI contract) / Headless SW | **Implemented & natively compiled/benchmarked** |
| Windows x86_64 | `.c` (C11) + Win32 layered overlay ABI (`gem_os_overlay.h`, legacy ABI name) | DX12 (ABI contract) / Headless SW | **Target contract + C11 source emitted** |
| macOS ARM64/x86_64 | `.c` (C11) + AppKit `NSPanel` ABI (`gem_os_overlay.h`, legacy ABI name) | Metal (ABI contract) / Headless SW | **Target contract + C11 source emitted** |
| Android / iOS / Consoles | `.c` (C11) + C-ABI FFI (`gem_ffi.h`, legacy ABI name) | Vulkan / Metal / Console RHI | **Target contract + C-ABI header** |
| Web (Browser) | `.gwasm` (valid WASM module + `gempp.gemb` custom section) + `facet-load.js` | WebGPU (WGSL emitted) -> WebGL2 -> Canvas2D auto fallback | **Implemented & validated** |

---

## 7. Binary Formats (`.gemb` & `.gwasm`)

### `.gemb` Compact Bytecode Bundle (little-endian)
1. Header (24 bytes):
   - Magic `b"GEMB"` (4B), Version `1u16` (2B), Flags `u16` (2B), Caps `u32` (4B)
   - StringCount `u16`, ArenaCount `u16`, EcsTableCount `u16`, FnCount `u16`
   - BodyLen `u32`
2. Interned string table (`u16 len` + UTF-8 bytes per entry).
3. Arenas, ECS schemas, Shader descriptors, Mesh descriptors, Streaming config.
4. Encoded instruction stream (compact 1-byte opcode tag + typed LE operands).
5. Footer: IEEE CRC32 checksum (`u32`) over header + body.

### `.gwasm` Browser-Loadable Bundle
A **100% valid WebAssembly v1 binary** (`\0asm\x01\0\0\0`) containing:
- Standard `type`, `function`, `export` sections exporting legacy-compatible symbols `gem_version() -> i32`, `gem_caps() -> i32`, `gem_tick_hash(seed: i32, steps: i32) -> i32`, and linear `memory` (1 page = 64 KB) so `WebAssembly.validate()` and `WebAssembly.instantiate()` succeed natively in every browser/Node runtime.
- A standard WASM **custom section** named `"gempp.gemb"` embedding the exact `.gemb` payload for full ECS/G/V/O execution inside `facet-load.js`.

---

## 8. Machine-Only Self-Healing Diagnostic JSON Schema

Every compiler failure emits one compact JSON object per line (no ANSI prose):

```json
{
  "v": 1,
  "ok": false,
  "err": "E_SHADER_PARAM",
  "sev": "error",
  "file": "examples/broken_repair.gpp",
  "line": 12,
  "col": 1,
  "tok": 31,
  "byte": 102,
  "op": "gs",
  "id": {"shader": 0},
  "got": "roughness=150",
  "want": "0..100",
  "patch": {
    "kind": "replace_line",
    "line": 12,
    "old": "gs 0 0 150 20 100",
    "new": "gs 0 0 100 20 100",
    "why": "clamp roughness to [0,100]"
  }
}
```

Diagnostic error codes:
`E_FORMAT`, `E_SYNTAX`, `E_UNKNOWN_OP`, `E_ARITY`, `E_TYPE_MISMATCH`, `E_ARENA_UNKNOWN`, `E_ARENA_OOB`, `E_USE_AFTER_MOVE`, `E_USE_AFTER_RESET`, `E_ALIAS_MUT`, `E_ECS_UNKNOWN`, `E_ECS_COL`, `E_SHADER_PARAM`, `E_VRAM_BUDGET`, `E_CAP_DENIED`, `E_UNKNOWN_FN`, `E_UNKNOWN_LBL`, `E_BAD_REG`.

---

## 9. `V` Headless Spatial & Visual Manifest Format

Emitted by `ve` or `facetc inspect`:

```json
{
  "v": 1,
  "module": "ow_slice",
  "seed": 42,
  "frames": 12,
  "sim_ms": 0.41,
  "cam": {"pos": [0.0, 14.0, 32.0], "tgt": [0.0, 2.0, 0.0], "fov": 60.0},
  "stream": {"focus": [0, 0], "active_chunks": 25, "evicted": 0, "lod_counts": [9, 16, 0], "est_vram_mb": 29.2, "budget_mb": 128.0},
  "ecs": {"entities": 144, "tables": 2, "net_delta_ents": 48},
  "raycast": {"nearest_hit": 28.4},
  "vision": {
    "w": 160, "h": 90,
    "luma_mean": 0.44, "luma_min": 0.06, "luma_max": 0.96,
    "luma_hist16": [412, 890, "..."],
    "rgb_mean": [0.42, 0.45, 0.49],
    "edge_density": 0.142,
    "nan_pixels": 0,
    "exposure_flag": "ok"
  },
  "meshes": [
    {"id": 0, "tris": 12, "verts": 8, "degen": 0, "non_manifold": 0, "flipped_norm": 0, "watertight": true, "uv_cov": 1.0, "lod_ratio": 1.0}
  ],
  "visibility": {"total": 144, "visible": 92, "culled": 52, "occluded_est": 11},
  "contacts": {"clipping_pairs": 0, "z_fight_pairs": 0, "samples": []},
  "shaders": {"count": 3, "nan_flags": 0},
  "diff": {"mse": 0.0112, "psnr": 19.51, "ssim_lite": 0.874, "changed_pct": 18.2, "changed_aabb": [12, 24, 148, 76]},
  "alerts": []
}
```

### One-Pass AI Triage Rules
- **Clipping / Z-fighting**: `contacts.clipping_pairs > 0` or `contacts.z_fight_pairs > 0` -> inspect `contacts.samples` entity IDs & penetration depth `d`.
- **Bad normals / broken mesh**: `meshes[i].flipped_norm > 0` or `non_manifold > 0` or `degen > 0` -> fix winding / remove zero-area tris.
- **Dark / blown exposure**: `vision.exposure_flag` in `{"dark", "overexposed"}` -> adjust `gs` exposure or `gl` light intensity.
- **NaN shader**: `shaders.nan_flags > 0` or `vision.nan_pixels > 0` -> inspect offending shader ID from `gw` probe.
- **Budget overrun**: `stream.est_vram_mb > stream.budget_mb` -> lower `grid_r` or increase LOD compression ratio.
