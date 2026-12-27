"""facet_rig_kit.py — Clean, Predictable Blender 5.3 Self-Rigging, Twist-Bone & Validation Kit.
Builds canonical humanoid rigs (with configurable forearm/thigh twist bones, consistent bone
rolls, non-deform Root/socket bones), FPS first-person arms+hands gripping a weapon socket
(no floating guns!), pure-Python headless weight pruning/limiting/normalization, named
Action clips, and objective rig/skin/loop validation ready for Godot 4.7 / Unity / Unreal glTF.
"""
import math
import bpy
from mathutils import Vector, Euler

MOBILE_MAX_BONES = 75
PC_MAX_BONES = 128
MAX_INFLUENCES_MOBILE = 4
MAX_INFLUENCES_PC = 8
WEIGHT_PRUNE_EPS = 0.01
MIN_VERTICES_PER_DEFORM_BONE = 3
DEFAULT_TWIST_FACTORS = (0.33, 0.66)
SOCKET_BONE_NAMES = frozenset({"Root", "ArmRoot", "WeaponSocket_R", "MagSocket_L"})


def _mesh_bounds(objs):
    if not objs:
        raise ValueError("no meshes supplied for rigging")
    mn = Vector((1e9, 1e9, 1e9))
    mx = Vector((-1e9, -1e9, -1e9))
    for o in objs:
        for c in o.bound_box:
            wc = o.matrix_world @ Vector(c)
            mn.x = min(mn.x, wc.x); mn.y = min(mn.y, wc.y); mn.z = min(mn.z, wc.z)
            mx.x = max(mx.x, wc.x); mx.y = max(mx.y, wc.y); mx.z = max(mx.z, wc.z)
    return mn, mx


def _has_negative_scale(obj) -> bool:
    s = obj.scale
    return s.x < 0.0 or s.y < 0.0 or s.z < 0.0


def _is_identity_scale(obj, eps: float = 1e-4) -> bool:
    s = obj.scale
    return abs(s.x - 1.0) <= eps and abs(s.y - 1.0) <= eps and abs(s.z - 1.0) <= eps


def _is_zero_rot(obj, eps: float = 1e-4) -> bool:
    r = obj.rotation_euler
    return abs(r.x) <= eps and abs(r.y) <= eps and abs(r.z) <= eps


def _iter_action_fcurves(act):
    """Yield F-Curves from either Blender 4.4+/5.x layered Actions or legacy Action.fcurves."""
    if hasattr(act, "fcurves") and act.fcurves:
        yield from act.fcurves
        return
    layers = getattr(act, "layers", None)
    if not layers:
        return
    for layer in layers:
        for strip in getattr(layer, "strips", ()):
            for cbag in getattr(strip, "channelbags", ()):
                yield from getattr(cbag, "fcurves", ())


def prepare_bind_pose(arm, target_meshes: list, apply_transforms: bool = True, ground_z0: bool = False):
    """Zero/apply rotation & scale before binding so rest pose == bind pose across DCC and engines.
    Returns dict summarizing fixes and warnings (e.g., negative scales).
    """
    neg_scaled = [o.name for o in ([arm] if arm else []) + list(target_meshes) if _has_negative_scale(o)]
    if apply_transforms:
        bpy.ops.object.select_all(action='DESELECT')
        targets = [o for o in target_meshes if o and o.type == 'MESH']
        if targets:
            for m in targets:
                m.select_set(True)
            bpy.context.view_layer.objects.active = targets[0]
            bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
        if arm is not None and arm.type == 'ARMATURE':
            bpy.ops.object.select_all(action='DESELECT')
            arm.select_set(True)
            bpy.context.view_layer.objects.active = arm
            bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
    shift_z = 0.0
    if ground_z0 and target_meshes:
        mn, _mx = _mesh_bounds(target_meshes)
        shift_z = -mn.z
        if abs(shift_z) > 1e-5:
            for m in target_meshes:
                m.location.z += shift_z
            if arm is not None:
                arm.location.z += shift_z
    return {"negative_scale_objects": neg_scaled, "ground_shift_z": round(shift_z, 5)}


def strip_existing_rigs(objs, remove_all: bool = False):
    """Remove broken imported armatures and clear parent transforms while preserving mesh visuals.
    By default removes only armatures referenced by `objs` (unless `remove_all=True`).
    """
    linked_arms = set()
    for o in objs:
        for mod in list(o.modifiers):
            if mod.type == 'ARMATURE':
                if mod.object and mod.object.type == 'ARMATURE':
                    linked_arms.add(mod.object)
                o.modifiers.remove(mod)
        if o.parent and o.parent.type == 'ARMATURE':
            linked_arms.add(o.parent)
            mw = o.matrix_world.copy()
            o.parent = None
            o.matrix_world = mw
        o.vertex_groups.clear()
    arms = [o for o in bpy.context.scene.objects if o.type == 'ARMATURE'] if remove_all else list(linked_arms)
    for a in arms:
        bpy.data.objects.remove(a, do_unlink=True)
    return len(arms)


def clean_and_normalize_weights(
    objs: list,
    max_influences: int = MAX_INFLUENCES_MOBILE,
    prune_eps: float = WEIGHT_PRUNE_EPS,
) -> dict:
    """Headless-safe vertex-group pruning, influence capping, and normalization.
    Prevents engine export culling tears (max 4 influences mobile, prune < 0.01, sum == 1.0).
    """
    pruned = 0
    capped = 0
    normalized = 0
    unweighted = 0
    for obj in objs:
        if obj.type != 'MESH' or not obj.vertex_groups:
            continue
        mesh = obj.data
        vgs = obj.vertex_groups
        for v in mesh.vertices:
            raw = [(g.group, float(g.weight)) for g in v.groups if g.weight > 0.0]
            if not raw:
                unweighted += 1
                continue
            raw.sort(key=lambda item: item[1], reverse=True)
            kept = [(gi, w) for gi, w in raw if w >= prune_eps]
            if not kept:
                # Never drop every influence on a weighted vertex; keep strongest bone.
                kept = [raw[0]]
            pruned += max(0, len(raw) - len(kept))
            if len(kept) > max_influences:
                capped += len(kept) - max_influences
                kept = kept[:max_influences]
            total = sum(w for _, w in kept)
            if total <= 1e-8:
                unweighted += 1
                continue
            if abs(total - 1.0) > 1e-4:
                normalized += 1
            kept_ids = {gi for gi, _ in kept}
            for gi, _ in raw:
                if gi not in kept_ids:
                    vgs[gi].remove([v.index])
            for gi, w in kept:
                vgs[gi].add([v.index], w / total, 'REPLACE')
    return {
        "pruned_entries": pruned,
        "capped_entries": capped,
        "normalized_verts": normalized,
        "unweighted_verts": unweighted,
        "max_influences": max_influences,
        "prune_eps": prune_eps,
    }


def _redistribute_twist_weights(arm, target_meshes: list, twist_defs: list[tuple[str, str, float]]):
    """Transfer a smooth axial gradient from each limb bone onto its twist bones so Blender's
    auto-weight heat solver doesn't leave twist bones empty (real anti-candy-wrapper skinning!).
    twist_defs entries: (parent_bone_name, twist_bone_name, axial_factor).
    """
    by_parent: dict[str, list[tuple[str, float]]] = {}
    for parent_name, tw_name, fac in twist_defs:
        by_parent.setdefault(parent_name, []).append((tw_name, fac))
    for parent_name in by_parent:
        by_parent[parent_name].sort(key=lambda item: item[1])

    arm_inv = arm.matrix_world.inverted()
    for obj in target_meshes:
        if obj.type != 'MESH' or not obj.vertex_groups:
            continue
        mw = obj.matrix_world
        for parent_name, tw_list in by_parent.items():
            p_vg = obj.vertex_groups.get(parent_name)
            p_bone = arm.data.bones.get(parent_name)
            if p_vg is None or p_bone is None:
                continue
            head = p_bone.head_local
            vec = p_bone.tail_local - head
            length = max(vec.length, 1e-5)
            axis = vec / length
            tw_vgs = [(obj.vertex_groups.get(tn) or obj.vertex_groups.new(name=tn), fac) for tn, fac in tw_list]
            p_idx = p_vg.index
            for v in obj.data.vertices:
                pw = 0.0
                for g in v.groups:
                    if g.group == p_idx:
                        pw = float(g.weight)
                        break
                if pw <= 1e-5:
                    continue
                v_arm = arm_inv @ (mw @ v.co)
                t = max(0.0, min(1.0, (v_arm - head).dot(axis) / length))
                if t <= 0.12:
                    continue
                # Smooth ramp along limb segment distributes weight to closest twist bone(s).
                n_tw = len(tw_vgs)
                if n_tw == 1:
                    share = max(0.0, min(0.85, (t - 0.15) / 0.70))
                    p_vg.add([v.index], pw * (1.0 - share), 'REPLACE')
                    tw_vgs[0][0].add([v.index], pw * share, 'REPLACE')
                else:
                    # Pick smooth Gaussian-weighted partition across twist segments.
                    raw_shares = [math.exp(-((t - fac) / 0.28) ** 2) for _, fac in tw_vgs]
                    denom = sum(raw_shares)
                    blend = max(0.0, min(0.85, (t - 0.15) / 0.65))
                    if denom > 1e-6 and blend > 0.0:
                        p_vg.add([v.index], pw * (1.0 - blend), 'REPLACE')
                        for (tvg, _), rs in zip(tw_vgs, raw_shares):
                            tw_w = pw * blend * (rs / denom)
                            if tw_w > 0.0:
                                tvg.add([v.index], tw_w, 'REPLACE')


def _add_twist_constraints(arm, twist_links: list[tuple[str, str, float, bool]]):
    """Add cycle-free local Y Copy Rotation constraints for forearm & thigh twist bones."""
    pose = arm.pose.bones
    for tw_name, src_name, influence, invert_y in twist_links:
        pb = pose.get(tw_name)
        if pb is None or src_name not in pose:
            continue
        con = pb.constraints.new('COPY_ROTATION')
        con.name = f"FacetTwist_{tw_name}"
        con.target = arm
        con.subtarget = src_name
        con.target_space = 'LOCAL'
        con.owner_space = 'LOCAL'
        con.use_x = False
        con.use_y = True
        con.use_z = False
        con.invert_y = bool(invert_y)
        con.mix_mode = 'ADD'
        con.influence = max(0.0, min(1.0, float(influence)))


def build_humanoid_rig(
    name: str,
    target_meshes: list,
    bind_weights: bool = True,
    add_twist_bones: bool = True,
    twist_factors: tuple[float, ...] = DEFAULT_TWIST_FACTORS,
    max_influences: int = MAX_INFLUENCES_MOBILE,
    prune_eps: float = WEIGHT_PRUNE_EPS,
    root_at_origin: bool = False,
):
    """Create a clean, canonical Blender 5.3 humanoid armature fitted to mesh bounds.
    Includes consistent GLOBAL_POS_Z bone roll, non-deform Root bone, optional configurable
    forearm/thigh twist bones, pre-bind transform zeroing, and weight pruning/normalization.
    """
    mn, mx = _mesh_bounds(target_meshes)
    h = max(mx.z - mn.z, 0.5)
    cx = (mn.x + mx.x) * 0.5
    cy = (mn.y + mx.y) * 0.5
    z0 = mn.z
    hw = max((mx.x - mn.x) * 0.5, h * 0.16)

    arm_data = bpy.data.armatures.new(name)
    arm = bpy.data.objects.new(name, arm_data)
    bpy.context.scene.collection.objects.link(arm)

    if bind_weights and target_meshes:
        prepare_bind_pose(arm, target_meshes, apply_transforms=True, ground_z0=False)

    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode='EDIT')
    eb = arm_data.edit_bones

    def add_bone(bname, head, tail, parent=None, connected=False, deform=True):
        b = eb.new(bname)
        b.head = Vector(head)
        b.tail = Vector(tail)
        b.use_deform = deform
        if parent is not None:
            b.parent = parent
            b.use_connect = connected
        return b

    root_pos = (0.0, 0.0, 0.0) if root_at_origin else (cx, cy, z0)
    root = add_bone("Root", root_pos, (root_pos[0], root_pos[1], root_pos[2] + h * 0.08), deform=False)
    hips = add_bone("Hips", (cx, cy, z0 + h * 0.50), (cx, cy, z0 + h * 0.58), root)
    spine = add_bone("Spine", (cx, cy, z0 + h * 0.58), (cx, cy, z0 + h * 0.70), hips, True)
    chest = add_bone("Chest", (cx, cy, z0 + h * 0.70), (cx, cy, z0 + h * 0.82), spine, True)
    neck = add_bone("Neck", (cx, cy, z0 + h * 0.82), (cx, cy, z0 + h * 0.87), chest, True)
    add_bone("Head", (cx, cy, z0 + h * 0.87), (cx, cy, z0 + h * 1.00), neck, True)

    sh_z = z0 + h * 0.80
    sh_x = min(hw * 0.36, h * 0.10)
    ua_x = min(hw * 0.56, h * 0.16)
    el_x = min(hw * 0.78, h * 0.25)
    ha_x = min(hw * 0.96, h * 0.33)
    factors = tuple(max(0.05, min(0.95, float(f))) for f in twist_factors) if add_twist_bones else ()
    twist_links: list[tuple[str, str, float, bool]] = []
    twist_defs: list[tuple[str, str, float]] = []

    for side, sgn in (("L", 1.0), ("R", -1.0)):
        sh = add_bone(f"Shoulder_{side}", (cx + sgn * sh_x * 0.4, cy, sh_z), (cx + sgn * sh_x, cy, sh_z), chest)
        ua = add_bone(f"UpperArm_{side}", (cx + sgn * sh_x, cy, sh_z), (cx + sgn * ua_x, cy, sh_z - h * 0.14), sh, True)
        la_h = Vector((cx + sgn * ua_x, cy, sh_z - h * 0.14))
        la_t = Vector((cx + sgn * el_x, cy - h * 0.04, sh_z - h * 0.26))
        la = add_bone(f"LowerArm_{side}", la_h, la_t, ua, True)
        add_bone(f"Hand_{side}", la_t, (cx + sgn * ha_x, cy - h * 0.06, sh_z - h * 0.31), la, True)

        hip_x = h * 0.055
        ul_h = Vector((cx + sgn * hip_x, cy, z0 + h * 0.50))
        ul_t = Vector((cx + sgn * hip_x, cy, z0 + h * 0.26))
        ul = add_bone(f"UpperLeg_{side}", ul_h, ul_t, hips)
        ll = add_bone(f"LowerLeg_{side}", ul_t, (cx + sgn * hip_x, cy, z0 + h * 0.05), ul, True)
        add_bone(f"Foot_{side}", (cx + sgn * hip_x, cy, z0 + h * 0.05), (cx + sgn * hip_x, cy - h * 0.10, z0 + h * 0.02), ll, True)

        # Twist bones prevent candy-wrapper collapse at wrists and hips.
        la_vec = la_t - la_h
        ul_vec = ul_t - ul_h
        seg_len = max(0.02, h * 0.04)
        for idx, fac in enumerate(factors, 1):
            ft_name = f"ForearmTwist_{idx:02d}_{side}"
            ft_pos = la_h + la_vec * fac
            add_bone(ft_name, ft_pos, ft_pos + la_vec.normalized() * seg_len, la, False, deform=True)
            twist_links.append((ft_name, f"Hand_{side}", fac, False))
            twist_defs.append((f"LowerArm_{side}", ft_name, fac))

            tt_name = f"ThighTwist_{idx:02d}_{side}"
            tt_pos = ul_h + ul_vec * fac
            add_bone(tt_name, tt_pos, tt_pos + ul_vec.normalized() * seg_len, ul, False, deform=True)
            # Counter-twist near hip diffuses UpperLeg Y-roll smoothly from pelvis to knee.
            twist_links.append((tt_name, f"UpperLeg_{side}", 1.0 - fac, True))
            twist_defs.append((f"UpperLeg_{side}", tt_name, fac))

    # Enforce consistent bone roll across all chains for clean mirroring and retargeting.
    bpy.ops.armature.select_all(action='SELECT')
    try:
        bpy.ops.armature.calculate_roll(type='GLOBAL_POS_Z')
    except Exception:
        pass

    bpy.ops.object.mode_set(mode='OBJECT')
    if twist_links:
        _add_twist_constraints(arm, twist_links)

    if bind_weights and target_meshes:
        bpy.ops.object.select_all(action='DESELECT')
        for m in target_meshes:
            m.select_set(True)
        arm.select_set(True)
        bpy.context.view_layer.objects.active = arm
        try:
            bpy.ops.object.parent_set(type='ARMATURE_AUTO')
        except Exception:
            bpy.ops.object.parent_set(type='ARMATURE_ENVELOPE')
        if twist_defs:
            _redistribute_twist_weights(arm, target_meshes, twist_defs)
        clean_and_normalize_weights(target_meshes, max_influences=max_influences, prune_eps=prune_eps)
    return arm


def _make_capsule_limb(name: str, p0: Vector, p1: Vector, r0: float, r1: float, segs: int = 16, mat=None):
    import bmesh

    bm = bmesh.new()
    axis = (p1 - p0)
    length = max(axis.length, 1e-4)
    z_dir = axis.normalized()
    up = Vector((0, 0, 1)) if abs(z_dir.z) < 0.9 else Vector((1, 0, 0))
    x_dir = up.cross(z_dir).normalized()
    y_dir = z_dir.cross(x_dir).normalized()

    steps = [0.0, 0.08, 0.25, 0.5, 0.75, 0.92, 1.0]
    radii_mul = [0.78, 1.0, 1.0, 1.0, 1.0, 1.0, 0.78]
    loops = []
    for t, rm in zip(steps, radii_mul):
        ctr = p0 + z_dir * (length * t)
        rad = (r0 * (1.0 - t) + r1 * t) * rm
        ring = []
        for s in range(segs):
            a = s / segs * math.tau
            ring.append(bm.verts.new(ctr + (x_dir * math.cos(a) + y_dir * math.sin(a)) * rad))
        loops.append(ring)
    for r in range(len(loops) - 1):
        a, b = loops[r], loops[r + 1]
        for s in range(segs):
            ns = (s + 1) % segs
            bm.faces.new((a[s], a[ns], b[ns], b[s]))
    cap0 = bmesh.ops.contextual_create(bm, geom=loops[0])
    cap1 = bmesh.ops.contextual_create(bm, geom=loops[-1])
    cap_faces = [f for f in (cap0.get("faces", []) + cap1.get("faces", [])) if len(f.verts) > 4]
    if cap_faces:
        bmesh.ops.poke(bm, faces=cap_faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)

    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    for p in mesh.polygons:
        p.use_smooth = True
    if mat is not None:
        obj.data.materials.append(mat)
    return obj


def build_fps_arms_rig(
    sleeve_mat=None,
    glove_mat=None,
    skin_mat=None,
    add_twist_bones: bool = True,
    twist_factors: tuple[float, ...] = (0.5,),
    max_influences: int = MAX_INFLUENCES_MOBILE,
    prune_eps: float = WEIGHT_PRUNE_EPS,
):
    """Build rigged first-person arms + cuffs + gloved hands positioned to hold a weapon (NO floating guns!).
    Coordinate convention: camera at (0,0,0) looking down +Y in Blender (+Z up, +X = RIGHT),
    which exports cleanly via glTF to Godot/WebGPU forward -Z (+Y up, +X = RIGHT)!
    Non-deform sockets (`ArmRoot`, `WeaponSocket_R`, `MagSocket_L`) keep auto-weights clean.
    Returns (armature, [mesh_parts]).
    """
    if sleeve_mat is None:
        sleeve_mat = bpy.data.materials.new("FPSSleeve")
        sleeve_mat.use_nodes = True
        sleeve_mat.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.20, 0.23, 0.18, 1.0)
        sleeve_mat.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.88
    if glove_mat is None:
        glove_mat = bpy.data.materials.new("FPSGlove")
        glove_mat.use_nodes = True
        glove_mat.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.10, 0.09, 0.08, 1.0)
        glove_mat.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.58

    # Right arm holds pistol grip (+X = RIGHT); left arm reaches forward under foregrip!
    parts = []
    r_sleeve = _make_capsule_limb("ArmSleeve_R", Vector((0.36, -0.02, -0.34)), Vector((0.23, 0.28, -0.22)), 0.068, 0.054, 24, sleeve_mat)
    r_cuff = _make_capsule_limb("ArmCuff_R", Vector((0.24, 0.25, -0.225)), Vector((0.22, 0.31, -0.21)), 0.059, 0.054, 24, glove_mat)
    r_hand = _make_capsule_limb("Hand_R", Vector((0.22, 0.30, -0.21)), Vector((0.20, 0.40, -0.175)), 0.047, 0.041, 20, glove_mat)
    l_sleeve = _make_capsule_limb("ArmSleeve_L", Vector((-0.34, 0.00, -0.36)), Vector((0.02, 0.40, -0.25)), 0.066, 0.052, 24, sleeve_mat)
    l_cuff = _make_capsule_limb("ArmCuff_L", Vector((0.00, 0.37, -0.255)), Vector((0.05, 0.43, -0.235)), 0.057, 0.051, 24, glove_mat)
    l_hand = _make_capsule_limb("Hand_L", Vector((0.04, 0.42, -0.235)), Vector((0.18, 0.54, -0.195)), 0.045, 0.039, 20, glove_mat)
    parts.extend([r_sleeve, r_cuff, r_hand, l_sleeve, l_cuff, l_hand])

    for o in parts:
        sd = o.modifiers.new("FacetSubsurf", 'SUBSURF')
        sd.levels = 1; sd.render_levels = 1

    arm_data = bpy.data.armatures.new("FPSArmsRig")
    arm = bpy.data.objects.new("FPSArmsRig", arm_data)
    bpy.context.scene.collection.objects.link(arm)
    prepare_bind_pose(arm, parts, apply_transforms=True, ground_z0=False)

    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode='EDIT')
    eb = arm_data.edit_bones

    def b(nm, h, t, p=None, deform=True):
        bn = eb.new(nm); bn.head = Vector(h); bn.tail = Vector(t); bn.use_deform = deform
        if p: bn.parent = p
        return bn

    root = b("ArmRoot", (0.0, 0.0, -0.30), (0.0, 0.10, -0.30), deform=False)
    fa_r_h, fa_r_t = Vector((0.36, -0.02, -0.34)), Vector((0.22, 0.31, -0.21))
    fa_r = b("Forearm_R", fa_r_h, fa_r_t, root)
    h_r = b("Hand_R", fa_r_t, (0.20, 0.40, -0.175), fa_r)
    b("WeaponSocket_R", (0.20, 0.42, -0.17), (0.20, 0.60, -0.17), h_r, deform=False)
    fa_l_h, fa_l_t = Vector((-0.34, 0.00, -0.36)), Vector((0.05, 0.43, -0.235))
    fa_l = b("Forearm_L", fa_l_h, fa_l_t, root)
    h_l = b("Hand_L", fa_l_t, (0.18, 0.54, -0.195), fa_l)
    b("MagSocket_L", (0.18, 0.54, -0.195), (0.18, 0.54, -0.30), h_l, deform=False)

    twist_links: list[tuple[str, str, float, bool]] = []
    twist_defs: list[tuple[str, str, float]] = []
    if add_twist_bones:
        factors = tuple(max(0.05, min(0.95, float(f))) for f in twist_factors)
        for side, fh, ft, parent_fa in (("R", fa_r_h, fa_r_t, fa_r), ("L", fa_l_h, fa_l_t, fa_l)):
            fv = ft - fh
            for idx, fac in enumerate(factors, 1):
                tw_n = f"ForearmTwist_{idx:02d}_{side}"
                tw_p = fh + fv * fac
                b(tw_n, tw_p, tw_p + fv.normalized() * 0.04, parent_fa, deform=True)
                twist_links.append((tw_n, f"Hand_{side}", fac, False))
                twist_defs.append((f"Forearm_{side}", tw_n, fac))

    bpy.ops.armature.select_all(action='SELECT')
    try:
        bpy.ops.armature.calculate_roll(type='GLOBAL_POS_Z')
    except Exception:
        pass

    bpy.ops.object.mode_set(mode='OBJECT')
    if twist_links:
        _add_twist_constraints(arm, twist_links)

    bpy.ops.object.select_all(action='DESELECT')
    for m in parts:
        m.select_set(True)
    arm.select_set(True)
    bpy.context.view_layer.objects.active = arm
    try:
        bpy.ops.object.parent_set(type='ARMATURE_AUTO')
    except Exception:
        bpy.ops.object.parent_set(type='ARMATURE_ENVELOPE')
    if twist_defs:
        _redistribute_twist_weights(arm, parts, twist_defs)
    clean_and_normalize_weights(parts, max_influences=max_influences, prune_eps=prune_eps)
    return arm, parts


def validate_rig(
    arm,
    target_meshes: list,
    max_bones: int = MOBILE_MAX_BONES,
    max_influences: int = MAX_INFLUENCES_MOBILE,
    prune_eps: float = WEIGHT_PRUNE_EPS,
    min_verts_per_bone: int = MIN_VERTICES_PER_DEFORM_BONE,
) -> dict:
    """Objective pre-export audit of bone budgets, transforms, rest/root pose, skin weights, and loops."""
    bones = list(arm.data.bones)
    deform_bones = [b for b in bones if b.use_deform and b.name not in SOCKET_BONE_NAMES]
    bone_vert_counts = {b.name: 0 for b in deform_bones}
    deform_names = set(bone_vert_counts.keys())

    unapplied_mesh_xform = []
    neg_scale_meshes = []
    unweighted_verts = 0
    over_inf_verts = 0
    unnorm_verts = 0
    tiny_weights = 0

    for obj in target_meshes:
        if obj.type != 'MESH':
            continue
        if _has_negative_scale(obj):
            neg_scale_meshes.append(obj.name)
        if not _is_identity_scale(obj) or not _is_zero_rot(obj):
            unapplied_mesh_xform.append(obj.name)
        vg_names = [vg.name for vg in obj.vertex_groups]
        for v in obj.data.vertices:
            ws = []
            for g in v.groups:
                w = float(g.weight)
                if w <= 0.0:
                    continue
                if 0.0 < w < prune_eps:
                    tiny_weights += 1
                if g.group < len(vg_names) and vg_names[g.group] in deform_names:
                    bone_vert_counts[vg_names[g.group]] += 1
                ws.append(w)
            if not ws or sum(ws) <= 1e-5:
                unweighted_verts += 1
                continue
            if len(ws) > max_influences:
                over_inf_verts += 1
            if abs(sum(ws) - 1.0) > 0.02:
                unnorm_verts += 1

    sparse_bones = sorted(bn for bn, cnt in bone_vert_counts.items() if 0 < cnt < min_verts_per_bone)
    unused_deform_bones = sorted(bn for bn, cnt in bone_vert_counts.items() if cnt == 0)
    root_bone = arm.data.bones.get("Root") or arm.data.bones.get("ArmRoot")
    root_dist = (arm.matrix_world @ root_bone.head_local).length if root_bone else None

    loop_mismatches = []
    anim_data = arm.animation_data
    seen_acts = set()
    acts = []
    if anim_data:
        if anim_data.action:
            acts.append(anim_data.action)
        for tr in anim_data.nla_tracks:
            for st in tr.strips:
                if st.action:
                    acts.append(st.action)
    for act in acts:
        if act.name in seen_acts:
            continue
        seen_acts.add(act.name)
        low = act.name.lower()
        if not any(k in low for k in ("idle", "walk", "run", "loop")):
            continue
        for fc in _iter_action_fcurves(act):
            kps = fc.keyframe_points
            if len(kps) < 2:
                continue
            v0 = float(kps[0].co.y)
            v1 = float(kps[-1].co.y)
            if abs(v1 - v0) > 1e-3:
                loop_mismatches.append({"action": act.name, "path": fc.data_path, "idx": fc.array_index, "start": round(v0, 4), "end": round(v1, 4)})

    issues = []
    if len(bones) > max_bones:
        issues.append(f"bone_count {len(bones)} exceeds budget {max_bones}")
    if not _is_identity_scale(arm) or not _is_zero_rot(arm):
        issues.append("unapplied armature rotation or scale")
    if neg_scale_meshes:
        issues.append(f"negative scale meshes: {neg_scale_meshes}")
    if unapplied_mesh_xform:
        issues.append(f"unapplied mesh transforms: {unapplied_mesh_xform}")
    if unweighted_verts > 0:
        issues.append(f"{unweighted_verts} unweighted vertices")
    if over_inf_verts > 0:
        issues.append(f"{over_inf_verts} vertices exceed {max_influences} influences")
    if unnorm_verts > 0:
        issues.append(f"{unnorm_verts} vertices not normalized to 1.0")
    if loop_mismatches:
        issues.append(f"{len(loop_mismatches)} looping keyframe endpoint mismatch(es)")

    return {
        "ok": len(issues) == 0,
        "armature": arm.name,
        "bone_count": len(bones),
        "deform_bone_count": len(deform_bones),
        "max_bones": max_bones,
        "twist_bones": sorted(b.name for b in bones if "Twist" in b.name),
        "root_world_dist": round(root_dist, 4) if root_dist is not None else None,
        "unweighted_verts": unweighted_verts,
        "over_influence_verts": over_inf_verts,
        "unnormalized_verts": unnorm_verts,
        "tiny_weight_entries": tiny_weights,
        "sparse_bones": sparse_bones,
        "unused_deform_bones": unused_deform_bones,
        "loop_mismatches": loop_mismatches,
        "negative_scale_meshes": neg_scale_meshes,
        "unapplied_mesh_transforms": unapplied_mesh_xform,
        "issues": issues,
    }


def bake_humanoid_idle_walk(arm):
    """Author crisp looping Idle + Walk Actions directly on the canonical humanoid rig."""
    arm.animation_data_create()
    pose = arm.pose.bones
    for pb in pose:
        pb.rotation_mode = 'XYZ'

    # Action 1: Idle (breathing chest + slight arm sway; endpoint matches frame 1)
    act_idle = bpy.data.actions.new("Idle")
    arm.animation_data.action = act_idle
    for f, chest_x, arm_x in [(1, 0.0, 0.12), (20, 0.04, 0.16), (40, 0.0, 0.12)]:
        if "Chest" in pose:
            pose["Chest"].rotation_euler = Euler((chest_x, 0, 0))
            pose["Chest"].keyframe_insert("rotation_euler", frame=f)
        for side in ("L", "R"):
            if f"UpperArm_{side}" in pose:
                pose[f"UpperArm_{side}"].rotation_euler = Euler((arm_x, 0, 0))
                pose[f"UpperArm_{side}"].keyframe_insert("rotation_euler", frame=f)

    # Action 2: Zombie Walk (swinging legs + outstretched reaching arms; endpoint matches frame 1)
    act_walk = bpy.data.actions.new("Walk")
    arm.animation_data.action = act_walk
    for f, sgn in [(1, 1.0), (12, -1.0), (24, 1.0)]:
        if "UpperLeg_L" in pose:
            pose["UpperLeg_L"].rotation_euler = Euler((0.42 * sgn, 0, 0))
            pose["UpperLeg_L"].keyframe_insert("rotation_euler", frame=f)
        if "UpperLeg_R" in pose:
            pose["UpperLeg_R"].rotation_euler = Euler((-0.42 * sgn, 0, 0))
            pose["UpperLeg_R"].keyframe_insert("rotation_euler", frame=f)
        if "UpperArm_L" in pose:
            pose["UpperArm_L"].rotation_euler = Euler((1.15 + 0.12 * sgn, 0, 0))
            pose["UpperArm_L"].keyframe_insert("rotation_euler", frame=f)
        if "UpperArm_R" in pose:
            pose["UpperArm_R"].rotation_euler = Euler((1.15 - 0.12 * sgn, 0, 0))
            pose["UpperArm_R"].keyframe_insert("rotation_euler", frame=f)
        if "Spine" in pose:
            pose["Spine"].rotation_euler = Euler((0.14, 0.06 * sgn, 0))
            pose["Spine"].keyframe_insert("rotation_euler", frame=f)

    # Push onto NLA tracks so glTF exports all clips cleanly
    for act in (act_idle, act_walk):
        tr = arm.animation_data.nla_tracks.new()
        tr.name = act.name
        tr.strips.new(act.name, 1, act)
    arm.animation_data.action = act_walk
    return ["Idle", "Walk"]


def bake_fps_actions(arm):
    """Author crisp FPS viewmodel Actions: FPS_Idle, FPS_Fire, FPS_Reload."""
    arm.animation_data_create()
    pose = arm.pose.bones
    for pb in pose:
        pb.rotation_mode = 'XYZ'
    root = pose.get("ArmRoot")
    hl = pose.get("Hand_L")

    a_idle = bpy.data.actions.new("FPS_Idle")
    arm.animation_data.action = a_idle
    if root:
        for f, dz in [(1, 0.0), (24, -0.012), (48, 0.0)]:
            root.location = Vector((0, 0, dz))
            root.keyframe_insert("location", frame=f)

    a_fire = bpy.data.actions.new("FPS_Fire")
    arm.animation_data.action = a_fire
    if root:
        for f, dy, rx in [(1, 0.0, 0.0), (3, 0.055, 0.08), (10, 0.0, 0.0)]:
            root.location = Vector((0, dy, 0))
            root.rotation_euler = Euler((rx, 0, 0))
            root.keyframe_insert("location", frame=f)
            root.keyframe_insert("rotation_euler", frame=f)

    a_rel = bpy.data.actions.new("FPS_Reload")
    arm.animation_data.action = a_rel
    if hl:
        for f, dz in [(1, 0.0), (12, -0.18), (24, 0.0)]:
            hl.location = Vector((0, 0, dz))
            hl.keyframe_insert("location", frame=f)

    for act in (a_idle, a_fire, a_rel):
        tr = arm.animation_data.nla_tracks.new()
        tr.name = act.name
        tr.strips.new(act.name, 1, act)
    arm.animation_data.action = a_idle
    return ["FPS_Idle", "FPS_Fire", "FPS_Reload"]
