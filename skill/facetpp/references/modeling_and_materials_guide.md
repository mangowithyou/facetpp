# High-Poly 3D Modeling, `bmesh`, Cycles PBR Baking & GLB Export (v2)

When `/facetpp` is invoked **without `/3dfind`**, sculpt high-effort, **high-triangle, manifold, AI-3D-level assets** directly in Blender — never naked spheres glued onto cylinders!

## 1. Use `bmesh` + `scripts/facet_blender_hero_kit.py` (Not Raw `bpy.ops` Primitives!)
- Learned from top GitHub repos (`arjun988/blender-skills`, `awesome-blender`, `sanjaya3d/Mat-Baker`):
  - **Loft organic forms with `bmesh`** (`hk.make_lofted_tube(...)`) for tapered limbs, torsos, rifle barrels, stocks, helmets, horns, and mascots — continuous smooth edge loops with **no ball-joint sphere seams**.
  - **Modifier Stack (`hk.polish_hero_object`)**: `Solidify(offset=1.0)` on outward gear/straps/helmets → `Bevel(segments=2–4, use_clamp_overlap=True)` for crisp specular edge catchlights → `Subsurf(levels=1–2)` for high-poly smooth silhouettes!
  - **Zero Z-Fighting / Back-Side Tearing**: Offset belts, pouches, armor plates, and decals outward by `+0.015m..+0.03m`. Always run `bpy.ops.mesh.normals_make_consistent(inside=False)` before export.

## 2. Hero Triangle Budgets (High Detail Where It Counts!)
- **Viewmodel weapons (FPS):** `8,000–35,000` tris (beveled rails, sights, screws, triggers, barrel flutes, walnut/bakelite grips — NEVER flat orange boxes!).
- **Hero characters / Zombies:** `6,000–25,000` tris (sculpted jaw/cheek/brow anatomy, draped cloth folds, solid boots with soles, straps conforming to torso).
- **Props / Set-pieces:** `1,500–8,000` tris (paired with **simple `BoxShape3D` collision proxies**!).
- **Distant / background filler:** use LODs (`visibility_range`) or `MultiMeshInstance3D`.

## 3. REAL Image Textures (NO Solid Colors by Default!) → ORM Packing
- **Hard Rule:** Do **NOT** use flat solid-color materials unless the subject genuinely *is* solid-colored / flat-shaded cartoon OR the user explicitly asks for solid colors!
- **Always** generate or paint real UV image textures for recognizable surfaces (`skin`, `fabric`/hats/coats, `leather`/boots/belts, `wood`/crates/stocks, `metal`/weapons/helmets, `concrete`/walls) so they look rich inside **both** Blender AND exported `.glb` (remember: raw procedural Blender noise/AO node graphs get dropped by glTF!).
- Fast built-in generator (`scripts/facet_tex_gen.py` / `hk.make_textured_pbr_mat`):
  ```python
  skin_mat = hk.make_textured_pbr_mat("Skin", preset="skin", base_hex="#d2a182", tex_dir=out_dir)
  hat_mat  = hk.make_textured_pbr_mat("Hat",  preset="fabric", base_hex="#4b5342", tex_dir=out_dir)
  wood_mat = hk.make_textured_pbr_mat("Wood", preset="wood",   base_hex="#855a36", tex_dir=out_dir)
  iron_mat = hk.make_textured_pbr_mat("Iron", preset="metal",  base_hex="#5f666c", tex_dir=out_dir)
  ```
- Presets emit **tileable** `albedo` (sRGB), `rough` (Non-Color), `normal` (Non-Color OpenGL), and `orm` (`R=AO, G=Rough, B=Metal`) PNGs wired straight into `ShaderNodeTexImage`!
- For custom Cycles-baked assets, use strict colorspaces (`sRGB` for Base Color/Emission, `Non-Color` for Normal/Roughness/Metallic/AO) and pack via `facet-orm-pack` (`scripts/facet_orm_pack.py --ao ... --rough ... --metal ... -o asset_orm.png`).
- Always ensure UVs exist (`hk.box_project_uv(obj)` — also run automatically by `hk.finalize_and_export()`) → `transform_apply(rotation=True, scale=True)` → export `.glb` (`export_apply=True`).

## 4. Mandatory 4-View Dual Verification
- Always render `front`, `right`, `back`, and `iso` via `facet_blender_run` or `hk.finalize_and_export`.
- Run `facet-vision` for exposure/NaN/manifold checks AND inspect **all 4 PNGs (especially `back`!)** via `read_file` to catch tearing, floating accessories, or plastic shaders.
