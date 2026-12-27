# Self-Rigging & Mandatory FPS Arms/Viewmodel Guide

## 1. Rule: Do NOT Trust Pre-Rigged Downloaded Models
Pre-rigged Sketchfab / web assets almost always break AI game pipelines (wrong scale `0.01`, flipped twist bones, Mixamo/Rigify/UE naming mismatches, broken rest poses, or detached skin weights).
- **Default:** Prefer **static, un-rigged A-pose / T-pose meshes**. If a downloaded model ships with a messy armature, run `facet-3dfind-prep --strip-rig` to delete the external armature while keeping clean meshes & textures, then **rig it yourself** using `facet_rig_kit.py`.
- **Exception:** Keep a pre-rigged model's skeleton ONLY if the user explicitly asks to preserve it AND you inspect its bone names, rest pose, and animation clips in Blender first.

## 2. Mandatory FPS Viewmodel Rule: ALWAYS Show Arms Holding the Gun!
**Never ship a floating gun in midair in any first-person game.**
- Use `rk.build_fps_arms_rig(sleeve_mat, glove_mat)` from `facet_rig_kit.py`:
  - **Right arm + cuff + gloved hand** grips the weapon handle (`WeaponSocket_R`, non-deform).
  - **Left arm + cuff + gloved hand** reaches forward beneath the foregrip/barrel (`MagSocket_L`, non-deform, for reload drop).
  - Includes forearm twist bones (`ForearmTwist_01_L/R`) and non-deform `ArmRoot` so auto-weights stay clean.
  - Match sleeve/cuff colors to the game's faction (e.g., olive drab wool sleeves + dark scuffed leather gloves for WWII zombies).
  - Bake `FPS_Idle`, `FPS_Fire`, and `FPS_Reload` Actions so Godot 4.7 `AnimationPlayer` plays real recoil, sway, and left-hand reload motion!
  - Prevent arm/gun wall clipping using `near = 0.03` or a dedicated viewmodel layer / tighter camera-space scale (`0.55x` pulled slightly closer to eye!).

## 3. Core Rigging Discipline (AAA Standards)
1. **Joint Orientation Is Sacred:** Enforce consistent bone roll (`calculate_roll(type='GLOBAL_POS_Z')`) across chains and mirrored left/right naming (`_L` / `_R`) so mirroring, retargeting, and IK never flip.
2. **Zero Transforms & Rest == Bind Pose:** Call `rk.prepare_bind_pose(arm, meshes, apply_transforms=True)` before skinning. Check for **negative scale** first — never bind to a mirrored negatively-scaled mesh. Keep `Root` at world origin `(0, 0, 0)` (or grounded base) with `use_deform = False` on `Root` and socket bones.
3. **Twist Bones Eliminate Candy-Wrapper Collapse:** Use configurable `twist_factors` (`(0.5,)` on mobile / 1 twist; `(0.33, 0.66)` on PC / 2 twists — never hardcoded magic ratios) on forearms (`ForearmTwist_*`) and thighs (`ThighTwist_*`) with cycle-free local-Y `Copy Rotation` constraints.
4. **Weight Hygiene Before Export:** Engines silently cull small weights and cap influences per vertex (causing mesh spikes/tears). Always run `rk.clean_and_normalize_weights(meshes, max_influences=4, prune_eps=0.01)` so every weighted vertex sums to `1.0` with `<= 4` influences (mobile) or `<= 8` (PC) and zero stray `< 0.01` entries.
5. **Named Platform Bone Budgets:** Respect `MOBILE_MAX_BONES = 75` and `PC_MAX_BONES = 128` (constants in `facet_rig_kit.py`). Flag sparse deform bones driving `< 3` vertices (causes harsh pinching/popping).
6. **Runtime Joint Limits Live in Engine:** Unity, Unreal, and Godot ignore DCC (Blender/Maya) joint rotation limits. Enforce IK angle clamps inside the engine (Godot `SkeletonIK3D` / Unity Animation Rigging / UE Control Rig) or bake safe angles into source clips.
7. **Loop & Export Bake Discipline:** Verify looping clips (`Idle`, `Walk`, `Run`, `FPS_Idle`) match first and last keyframes exactly (`loop_mismatches == []`) and export with baked animations/NLA tracks (`export_animations=True, export_nla_strips=True, export_bake_anim=True` / FBX `bake_anim=True`). Keep validation test poses separate from deliverable clips.
8. **Facial Rigs (When Needed):** Never fake a smile by pulling lip corners alone — coordinate mouth corner parabolic lift (Zygomaticus), cheek elevation (malar fat pads), and lower eyelid squint (Orbicularis oculi / Duchenne smile) via jaw/cheek/lip deform bones + `Basis`/`Smile` shape keys.

## 4. Canonical Self-Rigging Checklist (`facet_rig_kit.py`)
1. Ground mesh bottom to `Z=0`, apply rotation & scale (`hk.normalize_shared_transform(...)` or `rk.prepare_bind_pose(...)`), center X/Y.
2. Call `arm = rk.build_humanoid_rig("HeroRig", mesh_list)` — fits bones to the **real bounding box**, adds twist bones, sets bone roll, marks `Root` non-deform, binds weights, and cleans/normalizes to `<= 4` influences.
3. Bake real Actions (`rk.bake_humanoid_idle_walk(arm)`).
4. **Run Objective Validation:** `report = rk.validate_rig(arm, mesh_list)` — confirm `report["ok"] is True` (zero unweighted verts, zero unnormalized verts, zero loop mismatches, within bone budget, no unapplied transforms).
5. **Verify Deformed Poses Visually!** Always inspect the posed mid-walk/reach frame in Blender 4-view render via `read_file` to catch collapsing knees, candy-wrapper wrists, or detached sleeves.
6. Export `.glb` with `export_animations=True, export_nla_strips=True`.
