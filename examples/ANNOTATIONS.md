# Human Annotations for Pure Zero-Comment `.fpp`/`.gpp` Examples

Facet++ source units strictly forbid inline comments to minimize BPE token overhead and keep the grammar canonical. Human explanations live here. Legacy `.gpp` filenames remain fully supported alongside `.fpp`.

## `examples/openworld_slice.gpp`
- `m ow_slice 1 31` / `P 545`: module flags (native+wasm+webgpu+ipc+headless_v) and caps (`window + audio + gpu`).
- `A 0 262144 1` / `A 1 131072 0` / `A 2 65536 3`: persistent ECS/mesh arena, frame scratch arena, chunk-streaming metadata arena, locked via `lk 0 262144`.
- `E 0 128 0 6 p v s h c k`: vehicles & city towers SoA table; `E 1 64 0 5 p v h c k`: NPC SoA table.
- `gm 0..3`: procedural watertight meshes (vehicle hull, city tower, NPC capsule proxy, terrain slab).
- `gs 0..2`: PBR lit, triplanar terrain, and atmospheric sky shaders (validated roughness/metallic/exposure).
- `gd 2 64 2 3 40`: 5×5 chunk grid (`grid_r=2`, `chunk_size=64`, 3 LOD rings, 40 MB budget vs 29.2 MB worst-case).
- `ef 0 24 42 0`, `ef 0 12 99 2`, `ef 1 16 17 1`: deterministic seed-locked spawns for vehicles, perimeter towers, and NPCs.
- `D 0 0 1 f ... Q`: fixed-timestep update loop (integrate, city wrap, physics resolve, BVH rebuild, raycast, render).
- `gw`, `vs`, `vi`, `vm`, `vf`, `vc`, `ve`: shader NaN probe + headless `V` inspection manifest output.

## `examples/gemini_cursor.gpp`
- `P 563`: grants `window(1) + overlay(2) + ipc(16) + audio(32) + gpu(512)`.
- `S 0 "unix:///tmp/gempp_cursor.sock"`: default Unix-socket IPC endpoint (retains the legacy socket name for backward compatibility).
- `ow 320 320 23`: transparent (`1`) + click-through (`2`) + topmost (`4`) + cursor overlay (`16`).
- `oc 0.5 0.5 1.05 20 1`: initial normalized cursor position, glow, trail length, expression state.
- `ef 0 12 7 4`: 12 orbiting sparkle entities updated via `eb 0 5 0`.
- See `runtime/gem_os_overlay.h` (legacy ABI header) for native Win32/AppKit/Wayland/X11 bindings.

## `examples/broken_repair.gpp`
Deliberately injects 6 compile-time errors covering shader bounds, VRAM budget, capability denial, use-after-move, type mismatch, and static arena OOB — all auto-repaired in one pass by `facetc patch`.
