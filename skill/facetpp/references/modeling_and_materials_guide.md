# High-Poly 3D Modeling, `bmesh`, Topology QA, AgX Lighting & GLB Export (v3)

When `/facetpp` is invoked **without `/3dfind`**, sculpt high-effort, **high-triangle, manifold, AI-3D-level assets** directly in Blender — never naked spheres glued onto cylinders!

## 1. Use `bmesh` + `facet_blender_hero_kit.py` (Not Raw `bpy.ops` Primitives!)
- **Loft organic forms with `bmesh`** (`hk.make_lofted_tube(...)`) for tapered limbs, torsos, rifle barrels, stocks, helmets, horns, and mascots — continuous smooth edge loops with **no ball-joint sphere seams**.
- **Modifier Stack (`hk.polish_hero_object`)**: `Solidify(offset=1.0)` on outward gear/straps/helmets → `Bevel(segments=2–4, use_clamp_overlap=True)` for crisp specular edge catchlights → `Subsurf(levels=1–2)` for high-poly smooth silhouettes!
- **Recalculate Normals After Every Destructive Op:** Mirror, boolean, extrude, or bridge ops can invert shells — always run `normals_make_consistent(inside=False)` (and never leave negative object scale!).
- **Zero Z-Fighting / Back-Side Tearing:** Offset belts, pouches, armor plates, and decals outward by `+0.015m..+0.03m`.

## 2. Shared Normalization & Conservative Repair (Critical for High/Low Bakes & External Meshes)
- **Normalize High & Low Pairs Together:** Call `hk.normalize_shared_transform([high_obj, low_obj], target_height=1.8, ground_z0=True)` so **one shared affine matrix** scales/grounds both meshes. Never normalize high and low separately — stray details shift bounds and misalign every bake ray!
- **Conservative Cleanup Only:** Never delete small disconnected components (eyes, teeth, buttons, wings, tails, hair strands) by size alone, never blindly fill garment cuffs/nostrils/mouth openings, never run blind `remove_doubles` across close-fitting cloth/fingers, and never remesh *after* skinning.

## 3. Pre-Export Topology Gates (`hk.audit_mesh_topology(obj)`)
- **Quads** are required for deforming characters; **triangles** are fine for static hard-surface props; **n-gons (`5+` verts) are banned** in final exported geometry (`ngons == 0`).
- Separate intentional open **`boundary_edges`** (hems, cuffs) from fatal interior/wire **`non_manifold_edges`** (`== 0`), and eliminate **`degenerate_faces`** (area `<= 1e-9`).
- Standardize **asset & texture naming**: `SM_` (static mesh), `SK_` (skeletal mesh), `T_` (texture), `_LOD0..3` suffixes, collision proxies named `UCX_<MeshName>` (or primitive `BoxShape3D` / convex shapes). No spaces or `final`/`new`/`copy`/`test` prefixes.
- Always enforce **power-of-two** texture sizes (`256`, `512`, `1024`, `2048`, `4096`) and consistent suffixes (`_D`, `_N`, `_R`, `_M`, `_AO`, `_H`, `_E`, `_ORM`).

## 4. Hero Triangle Budgets (High Detail Where It Counts!)
- **Viewmodel weapons (FPS):** `8,000–35,000` tris (beveled rails, sights, screws, triggers, barrel flutes, walnut/bakelite grips — NEVER flat orange boxes!).
- **Hero characters / Zombies:** `6,000–25,000` tris (sculpted jaw/cheek/brow anatomy, draped cloth folds, solid boots with soles, straps conforming to torso).
- **Props / Set-pieces:** `1,500–8,000` tris (paired with **simple `BoxShape3D` collision proxies**!).
- **Distant / background filler:** use LODs (`visibility_range`) or `MultiMeshInstance3D`.

## 5. REAL Image Textures (NO Solid Colors by Default!) → ORM Packing
- **Hard Rule:** Do **NOT** use flat solid-color materials unless the subject genuinely *is* solid-colored / flat-shaded cartoon OR the user explicitly asks for solid colors!
- **Always** generate or paint real UV image textures for recognizable surfaces (`skin`, `fabric`/hats/coats, `leather`/boots/belts, `wood`/crates/stocks, `metal`/weapons/helmets, `concrete`/walls) so they look rich inside **both** Blender AND exported `.glb` (raw procedural noise/AO node graphs get dropped by glTF!).
- Fast built-in generator (`facet_tex_gen.py` / `hk.make_textured_pbr_mat`):
  ```python
  skin_mat = hk.make_textured_pbr_mat("Skin", preset="skin", base_hex="#d2a182", tex_dir=out_dir)
  hat_mat  = hk.make_textured_pbr_mat("Hat",  preset="fabric", base_hex="#4b5342", tex_dir=out_dir)
  wood_mat = hk.make_textured_pbr_mat("Wood", preset="wood",   base_hex="#855a36", tex_dir=out_dir)
  iron_mat = hk.make_textured_pbr_mat("Iron", preset="metal",  base_hex="#5f666c", tex_dir=out_dir)
  ```
- **Preserve Pristine UV Maps:** When decimating external/AI-generated meshes, watch UV island borders for seam tearing pulling dark/background pixels onto skin — keep source 4K albedo/normal maps intact if decimation corrupts borders, and never reuse tangent normals after changing UVs!
- For custom Cycles-baked assets, use strict colorspaces (`sRGB` for Base Color/Emission, `Non-Color` for Normal/Roughness/Metallic/AO) and pack via `facet-orm-pack` (`facet_orm_pack.py --ao ... --rough ... --metal ... -o asset_orm.png`).
- Always ensure UVs exist (`hk.box_project_uv(obj)` — also run automatically by `hk.finalize_and_export()`) → `transform_apply(rotation=True, scale=True)` → export `.glb` (`export_apply=True`).

## 6. Anti-Bleaching AgX Lighting & Mandatory 4-View Verification
- **Calibrated Studio Lighting:** Avoid harsh close point lights that clip highlights and wash out skin/melanin tones. Call `hk.setup_agx_studio_lights(center, radius)` (`AgX - Medium High Contrast` + soft Area Lights: Key/Fill/Rim) when rendering skin/character reviews in Cycles/EEVEE.
- Always render `front`, `right`, `back`, and `iso` via `facet_blender_run` or `hk.finalize_and_export`.
- Run `hk.audit_mesh_topology(obj)` + `facet-vision` for exposure/NaN/manifold checks AND inspect **all 4 PNGs (especially `back`!)** via `read_file` to catch tearing, floating accessories, or plastic shaders.
