"""facet_rig_kit.py — Clean, Predictable Blender 5.3 Self-Rigging & Animation Kit.
Builds canonical humanoid rigs, FPS first-person arms+hands gripping a weapon socket
(no floating guns!), automatic weights with safe fallback, and named Action clips
ready for Godot 4.7 / Unity / Unreal glTF export.
"""
import math
import bpy
import bmesh
from mathutils import Vector, Euler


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


def build_humanoid_rig(name: str, target_meshes: list, bind_weights: bool = True):
    """Create a clean, canonical Blender 5.3 humanoid armature fitted to mesh bounds."""
    mn, mx = _mesh_bounds(target_meshes)
    h = max(mx.z - mn.z, 0.5)
    cx = (mn.x + mx.x) * 0.5
    cy = (mn.y + mx.y) * 0.5
    z0 = mn.z
    hw = max((mx.x - mn.x) * 0.5, h * 0.16)

    arm_data = bpy.data.armatures.new(name)
    arm = bpy.data.objects.new(name, arm_data)
    bpy.context.scene.collection.objects.link(arm)
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode='EDIT')
    eb = arm_data.edit_bones

    def add_bone(bname, head, tail, parent=None, connected=False):
        b = eb.new(bname)
        b.head = Vector(head)
        b.tail = Vector(tail)
        if parent is not None:
            b.parent = parent
            b.use_connect = connected
        return b

    root = add_bone("Root", (cx, cy, z0), (cx, cy, z0 + h * 0.08))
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
    for side, sgn in (("L", 1.0), ("R", -1.0)):
        sh = add_bone(f"Shoulder_{side}", (cx + sgn * sh_x * 0.4, cy, sh_z), (cx + sgn * sh_x, cy, sh_z), chest)
        ua = add_bone(f"UpperArm_{side}", (cx + sgn * sh_x, cy, sh_z), (cx + sgn * ua_x, cy, sh_z - h * 0.14), sh, True)
        la = add_bone(f"LowerArm_{side}", (cx + sgn * ua_x, cy, sh_z - h * 0.14), (cx + sgn * el_x, cy - h * 0.04, sh_z - h * 0.26), ua, True)
        add_bone(f"Hand_{side}", (cx + sgn * el_x, cy - h * 0.04, sh_z - h * 0.26), (cx + sgn * ha_x, cy - h * 0.06, sh_z - h * 0.31), la, True)

        hip_x = h * 0.055
        ul = add_bone(f"UpperLeg_{side}", (cx + sgn * hip_x, cy, z0 + h * 0.50), (cx + sgn * hip_x, cy, z0 + h * 0.26), hips)
        ll = add_bone(f"LowerLeg_{side}", (cx + sgn * hip_x, cy, z0 + h * 0.26), (cx + sgn * hip_x, cy, z0 + h * 0.05), ul, True)
        add_bone(f"Foot_{side}", (cx + sgn * hip_x, cy, z0 + h * 0.05), (cx + sgn * hip_x, cy - h * 0.10, z0 + h * 0.02), ll, True)

    bpy.ops.object.mode_set(mode='OBJECT')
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
    return arm


def _make_capsule_limb(name: str, p0: Vector, p1: Vector, r0: float, r1: float, segs: int = 16, mat=None):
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
    bmesh.ops.contextual_create(bm, geom=loops[0])
    bmesh.ops.contextual_create(bm, geom=loops[-1])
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


def build_fps_arms_rig(sleeve_mat=None, glove_mat=None, skin_mat=None):
    """Build rigged first-person arms + cuffs + gloved hands positioned to hold a weapon (NO floating guns!).
    Coordinate convention: camera at (0,0,0) looking down +Y in Blender (+Z up, +X = RIGHT),
    which exports cleanly via glTF to Godot/WebGPU forward -Z (+Y up, +X = RIGHT)!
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

    # Build canonical FPS viewmodel armature with WeaponSocket_R & MagSocket_L
    arm_data = bpy.data.armatures.new("FPSArmsRig")
    arm = bpy.data.objects.new("FPSArmsRig", arm_data)
    bpy.context.scene.collection.objects.link(arm)
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode='EDIT')
    eb = arm_data.edit_bones

    def b(nm, h, t, p=None):
        bn = eb.new(nm); bn.head = Vector(h); bn.tail = Vector(t)
        if p: bn.parent = p
        return bn

    root = b("ArmRoot", (0.0, 0.0, -0.30), (0.0, 0.10, -0.30))
    fa_r = b("Forearm_R", (0.36, -0.02, -0.34), (0.22, 0.31, -0.21), root)
    h_r = b("Hand_R", (0.22, 0.31, -0.21), (0.20, 0.40, -0.175), fa_r)
    b("WeaponSocket_R", (0.20, 0.42, -0.17), (0.20, 0.60, -0.17), h_r)
    fa_l = b("Forearm_L", (-0.34, 0.00, -0.36), (0.05, 0.43, -0.235), root)
    h_l = b("Hand_L", (0.05, 0.43, -0.235), (0.18, 0.54, -0.195), fa_l)
    b("MagSocket_L", (0.18, 0.54, -0.195), (0.18, 0.54, -0.30), h_l)

    bpy.ops.object.mode_set(mode='OBJECT')
    bpy.ops.object.select_all(action='DESELECT')
    for m in parts:
        m.select_set(True)
    arm.select_set(True)
    bpy.context.view_layer.objects.active = arm
    try:
        bpy.ops.object.parent_set(type='ARMATURE_AUTO')
    except Exception:
        bpy.ops.object.parent_set(type='ARMATURE_ENVELOPE')
    return arm, parts


def bake_humanoid_idle_walk(arm):
    """Author crisp Idle + Walk Actions directly on the canonical humanoid rig."""
    arm.animation_data_create()
    pose = arm.pose.bones
    for pb in pose:
        pb.rotation_mode = 'XYZ'

    # Action 1: Idle (breathing chest + slight arm sway)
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

    # Action 2: Zombie Walk (swinging legs + outstretched reaching arms!)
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
