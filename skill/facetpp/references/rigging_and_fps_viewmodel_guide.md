# Self-Rigging & Mandatory FPS Arms/Viewmodel Guide

## 1. Rule: Do NOT Trust Pre-Rigged Downloaded Models
Pre-rigged Sketchfab / web assets almost always break AI game pipelines (wrong scale `0.01`, flipped twist bones, Mixamo/Rigify/UE naming mismatches, broken rest poses, or detached skin weights).
- **Default:** Prefer **static, un-rigged A-pose / T-pose meshes**. If a downloaded model ships with a messy armature, run `gem_3dfind_prep.py --strip-rig` to delete the external armature while keeping clean meshes & textures, then **rig it yourself** using `scripts/facet_rig_kit.py`.
- **Exception:** Keep a pre-rigged model's skeleton ONLY if the user explicitly asks to preserve it AND you inspect its bone names, rest pose, and animation clips in Blender 5.3 first.

## 2. Mandatory FPS Viewmodel Rule: ALWAYS Show Arms Holding the Gun!
**Never ship a floating gun in midair in any first-person game.**
- Use `rk.build_fps_arms_rig(sleeve_mat, glove_mat)` from `scripts/facet_rig_kit.py`:
  - **Right arm + cuff + gloved hand** grips the weapon handle (`WeaponSocket_R`).
  - **Left arm + cuff + gloved hand** reaches forward beneath the foregrip/barrel (`MagSocket_L` for reload drop).
  - Match sleeve/cuff colors to the game's faction (e.g., olive drab wool sleeves + dark scuffed leather gloves for WWII zombies).
  - Bake `FPS_Idle`, `FPS_Fire`, and `FPS_Reload` Actions so Godot 4.7 `AnimationPlayer` plays real recoil, sway, and left-hand reload motion!
  - Prevent arm/gun wall clipping using `near = 0.03` or a dedicated viewmodel layer / tighter camera-space scale (`0.55x` pulled slightly closer to eye!).

## 3. Canonical Self-Rigging Checklist (`scripts/facet_rig_kit.py`)
1. Ground mesh bottom to `Z=0`, apply rotation & scale (`transform_apply`), center X/Y.
2. Call `arm = rk.build_humanoid_rig("HeroRig", mesh_list)` — fits bones directly to the **real bounding box** with canonical names (`Root`, `Hips`, `Spine`, `Chest`, `Neck`, `Head`, `Shoulder_L/R`, `UpperArm_L/R`, `LowerArm_L/R`, `Hand_L/R`, `UpperLeg_L/R`, `LowerLeg_L/R`, `Foot_L/R`).
3. Bake real Actions (`rk.bake_humanoid_idle_walk(arm)`).
4. **Verify Deformed Poses Before Export!** Always inspect the posed mid-walk/reach frame in Blender 4-view render via `read_file` to catch collapsing knees, candy-wrapper wrists, or detached sleeves.
5. Export `.glb` with `export_animations=True, export_nla_strips=True`.
