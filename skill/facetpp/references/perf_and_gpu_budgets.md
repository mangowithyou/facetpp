# High-Quality, Zero-Bloat GPU Performance (Godot 4.7 / Game Engines)

*Why a laptop that runs **MW2 on max graphics + AA** lags on a naive Godot game:* it is **not** polygon count! Modern engines ship **high-poly hero art** paired with **zero wasted passes**. Naive Godot setups stall on **pure bloat** that adds zero visual quality.

## Keep HIGH Visual Quality vs Kill PURE Bloat

| Keep High Quality (Looks AAA!) | Kill Pure Bloat (Zero Visual Gain, Massive FPS Hit!) |
|---|---|
| High-poly hero viewmodel guns (`8k–35k` tris), characters (`6k–25k` tris), smooth bevels & normal maps | `4×` shadow-casting `OmniLight3D`s (**each = 6 cubemap shadow passes/frame = 24 passes!**) |
| Crisp `1024px–2048px` textures using **VRAM Compression** (`BPTC`/`S3TC` desktop, `ETC2`/`ASTC` mobile) | Uncompressed raw PNGs eating VRAM bandwidth & separate `AO + Rough + Metal` samplers (pack into **1 ORM texture** via `facet-orm-pack` / `scripts/facet_orm_pack.py`!) |
| **`LightmapGI`** baked static bounce light + moody fog + ACES tonemap + subtle bloom | Real-time `SDFGI`/`SSIL`/`SSAO` + `msaa_3d=2` (4× MSAA) stacked on `forward_plus` on iGPU |
| **Simple `BoxShape3D`/`CapsuleShape3D` physics** under high-poly visual meshes | `create_trimesh_collision()` on decorative high-poly props & static architecture |
| **`MultiMeshInstance3D`** (1 draw call for hundreds of sandbags/debris/grass!) | Hundreds of individual `MeshInstance3D` nodes & un-shared material duplicates |
| **`OccluderInstance3D`** + `use_occlusion_culling=true` + `visibility_range` LODs | Rendering hidden rooms, corridors & props behind solid bunker walls |
| Pre-pooled bullets, decals, muzzle flashes & zombies | Calling `.new()` / `load()` inside `_process()` or `_physics_process()` |

## Fast Verification Gate
Always run before finishing any Godot 4 build:
```bash
python3 scripts/facet_perf_audit.py <godot_project_dir>
```
Fix every `CRITICAL` and `HIGH` issue without gutting silhouette quality or lighting mood.
