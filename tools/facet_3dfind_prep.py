#!/usr/bin/env python3
"""facet_3dfind_prep.py — Extract, Inspect, Strip Broken Rigs, Normalize & 4-View Sheet Prep (Blender 5.x).
Supports .glb, .gltf, .fbx, .obj, .blend, and .zip archives downloaded from Sketchfab/Poly Haven.
ALWAYS outputs a labeled 2x2 contact_sheet.png so the AI visually confirms the model MATCHES
what was requested (rejecting unrelated downloads!) before importing into any game.
"""
import argparse
import json
import math
import os
import re
import shutil
import stat
import subprocess
import sys
import zipfile


def find_3d_file(path: str, work_dir: str) -> str:
    if path.lower().endswith(".zip"):
        ext_dir = os.path.join(work_dir, "_extracted")
        if os.path.exists(ext_dir):
            shutil.rmtree(ext_dir)
        os.makedirs(ext_dir, exist_ok=True)
        with zipfile.ZipFile(path, "r") as zf:
            base = os.path.realpath(ext_dir)
            total_unpacked = 0
            max_unpacked = 512 * 1024 * 1024  # 512 MiB zip-bomb cap
            for info in zf.infolist():
                if stat.S_ISLNK(info.external_attr >> 16):
                    raise RuntimeError(f"Unsafe zip symlink rejected: {info.filename}")
                total_unpacked += max(0, info.file_size)
                if total_unpacked > max_unpacked:
                    raise RuntimeError(f"Zip archive exceeds 512 MiB unpacked safety limit: {info.filename}")
                dest = os.path.realpath(os.path.join(ext_dir, info.filename))
                if not (dest == base or dest.startswith(base + os.sep)):
                    raise RuntimeError(f"Unsafe zip member rejected (path traversal): {info.filename}")
            zf.extractall(ext_dir)
        priority = [".glb", ".gltf", ".fbx", ".blend", ".obj"]
        found = []
        for r, _, files in os.walk(ext_dir):
            for fn in files:
                el = os.path.splitext(fn)[1].lower()
                if el in priority:
                    found.append((priority.index(el), os.path.join(r, fn)))
        if not found:
            raise RuntimeError("No supported 3D file (.glb/.gltf/.fbx/.blend/.obj) inside zip")
        found.sort()
        return found[0][1]
    return path


def make_2x2_sheet(views: list[str], out_path: str, title: str):
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError as imp_err:
        raise RuntimeError(f"optional dependency missing: {imp_err} (install pillow)") from imp_err
    labels = ["FRONT", "RIGHT", "BACK", "ISO (3/4)"]
    tile_w, tile_h = 384, 288
    sheet = Image.new("RGB", (tile_w * 2 + 24, tile_h * 2 + 80), (14, 18, 28))
    draw = ImageDraw.Draw(sheet)
    font = ImageFont.load_default()
    draw.text((12, 8), f"3DFIND IDENTITY CHECK - {title}", fill=(250, 204, 21), font=font)
    for i, vp in enumerate(views[:4]):
        with Image.open(vp) as raw_im:
            img = raw_im.convert("RGB").resize((tile_w, tile_h), Image.Resampling.LANCZOS)
        r, c = divmod(i, 2)
        x0 = 8 + c * (tile_w + 8)
        y0 = 30 + r * (tile_h + 24)
        sheet.paste(img, (x0, y0))
        draw.text((x0 + 6, y0 + tile_h + 4), labels[i], fill=(186, 230, 253), font=font)
    sheet.save(out_path, format="PNG")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("input", help="Downloaded .glb/.gltf/.fbx/.obj/.blend/.zip")
    ap.add_argument("--out-dir", required=True)
    ap.add_argument("--name", default="")
    ap.add_argument("--expect", default="", help="Expected subject description/keywords for identity check")
    ap.add_argument("--strip-rig", action="store_true", help="Strip imported armature so you can self-rig cleanly with facet_rig_kit.py")
    ap.add_argument("--target-height", type=float, default=0.0, help="Normalize height in meters (0 = keep)")
    ap.add_argument("--max-tris", type=int, default=0, help="Decimate if total tris exceed this (0 = keep full poly)")
    args = ap.parse_args()

    out_dir = os.path.abspath(args.out_dir)
    try:
        os.makedirs(out_dir, exist_ok=True)
        in_abs = os.path.abspath(args.input)
        if not os.path.exists(in_abs):
            raise FileNotFoundError(f"input not found: {args.input}")
        src = find_3d_file(in_abs, out_dir)
    except Exception as e:
        print(json.dumps({"ok": False, "err": str(e)}))
        sys.exit(1)
    raw_stem = args.name or os.path.splitext(os.path.basename(src))[0]
    stem = re.sub(r"[^A-Za-z0-9_.-]+", "_", os.path.basename(raw_stem)).strip("._") or "model"
    bpy_script = os.path.join(out_dir, f"_prep_{stem}.py")

    src_lit = json.dumps(src)
    out_lit = json.dumps(out_dir)
    stem_lit = json.dumps(stem)
    target_h = args.target_height if (math.isfinite(args.target_height) and args.target_height > 0.0) else 0.0
    max_tris = max(0, int(args.max_tris))
    strip_flag = "True" if args.strip_rig else "False"
    code = f"""import bpy, math, os, json
from mathutils import Vector

src = {src_lit}
out_dir = {out_lit}
stem = {stem_lit}
target_h = {target_h}
max_tris = {max_tris}
strip_rig = {strip_flag}

bpy.ops.wm.read_factory_settings(use_empty=True)
ext = os.path.splitext(src)[1].lower()
if ext in ('.glb', '.gltf'):
    bpy.ops.import_scene.gltf(filepath=src)
elif ext == '.fbx':
    bpy.ops.import_scene.fbx(filepath=src)
elif ext == '.obj':
    bpy.ops.wm.obj_import(filepath=src)
elif ext == '.blend':
    bpy.ops.wm.open_mainfile(filepath=src)
else:
    raise RuntimeError("Unsupported format: " + ext)

meshes = [o for o in bpy.context.scene.objects if o.type == 'MESH']
if not meshes:
    raise RuntimeError("No meshes found in " + src)

armatures_found = [o.name for o in bpy.context.scene.objects if o.type == 'ARMATURE']
stripped_rigs = 0
if strip_rig and armatures_found:
    for o in meshes:
        for mod in list(o.modifiers):
            if mod.type == 'ARMATURE':
                o.modifiers.remove(mod)
        if o.parent and o.parent.type == 'ARMATURE':
            mw = o.matrix_world.copy()
            o.parent = None
            o.matrix_world = mw
        o.vertex_groups.clear()
    for an in armatures_found:
        ao = bpy.data.objects.get(an)
        if ao:
            bpy.data.objects.remove(ao, do_unlink=True)
            stripped_rigs += 1
    # Also remove Blender glTF bone-custom-shape helper meshes (e.g. Icosphere)
    for o in list(meshes):
        if o.name.startswith("Icosphere") and len(o.data.polygons) <= 100:
            bpy.data.objects.remove(o, do_unlink=True)
            meshes.remove(o)
if not meshes:
    raise RuntimeError("No meshes remain after stripping helper objects in " + src)

bpy.ops.object.select_all(action='DESELECT')
for o in meshes:
    o.select_set(True)
bpy.context.view_layer.objects.active = meshes[0]
bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)

def bounds(objs):
    mn = Vector((1e9, 1e9, 1e9)); mx = Vector((-1e9, -1e9, -1e9))
    for o in objs:
        for c in o.bound_box:
            wc = o.matrix_world @ Vector(c)
            mn.x=min(mn.x,wc.x); mn.y=min(mn.y,wc.y); mn.z=min(mn.z,wc.z)
            mx.x=max(mx.x,wc.x); mx.y=max(mx.y,wc.y); mx.z=max(mx.z,wc.z)
    return mn, mx

def root_ancestors(objs):
    seen = set()
    roots = []
    for o in objs:
        r = o
        while r.parent is not None:
            r = r.parent
        if r.name not in seen:
            seen.add(r.name)
            roots.append(r)
    return roots

mn, mx = bounds(meshes)
h = max(mx.z - mn.z, 1e-4)
if target_h > 0.0:
    sc = target_h / h
    for r in root_ancestors(meshes):
        r.scale *= sc
    bpy.context.view_layer.update()
    bpy.ops.object.select_all(action='DESELECT')
    for o in meshes:
        o.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    mn, mx = bounds(meshes)

cx, cy, bz = (mn.x + mx.x) * 0.5, (mn.y + mx.y) * 0.5, mn.z
for r in root_ancestors(meshes):
    r.location -= Vector((cx, cy, bz))
bpy.context.view_layer.update()

total_tris = sum(sum(max(0, len(p.vertices) - 2) for p in o.data.polygons) for o in meshes)
if max_tris > 0 and total_tris > max_tris:
    ratio = max(0.05, max_tris / float(total_tris))
    for o in meshes:
        mod = o.modifiers.new("FacetLOD", 'DECIMATE')
        mod.ratio = ratio
        bpy.context.view_layer.objects.active = o
        bpy.ops.object.modifier_apply(modifier=mod.name)
    total_tris = sum(sum(max(0, len(p.vertices) - 2) for p in o.data.polygons) for o in meshes)

mn, mx = bounds(meshes)
center = (mn + mx) * 0.5
radius = max((mx - mn).length * 0.5, 0.25)

world = bpy.data.worlds.new("PrepWorld")
bpy.context.scene.world = world
world.use_nodes = True
bg = world.node_tree.nodes.get("Background")
if bg: bg.inputs[0].default_value = (0.14, 0.17, 0.24, 1.0)
scene = bpy.context.scene
scene.render.engine = 'BLENDER_WORKBENCH'
scene.render.resolution_x = 384
scene.render.resolution_y = 288
scene.render.image_settings.file_format = 'PNG'
scene.display.shading.light = 'STUDIO'
scene.display.shading.color_type = 'MATERIAL'

cd = bpy.data.cameras.new('PrepCam')
cam = bpy.data.objects.new('PrepCam', cd)
scene.collection.objects.link(cam)
scene.camera = cam

views = []
for tag, off in [('front',(0,-radius*3.8,radius*0.18)),('right',(radius*3.8,0,radius*0.18)),('back',(0,radius*3.8,radius*0.18)),('iso',(radius*2.8,-radius*3.1,radius*1.8))]:
    cam.location = center + Vector(off)
    cam.rotation_euler = (center - cam.location).to_track_quat('-Z','Y').to_euler()
    vp = os.path.join(out_dir, f"{{stem}}_{{tag}}.png")
    scene.render.filepath = vp
    bpy.ops.render.render(write_still=True)
    views.append(vp)

out_glb = os.path.join(out_dir, f"{{stem}}_ready.glb")
bpy.ops.export_scene.gltf(filepath=out_glb, export_format='GLB')
sx, sy, sz = mx.x-mn.x, mx.y-mn.y, mx.z-mn.z
info = {{
    "ok": True, "source": src, "glb": out_glb,
    "mesh_names": [o.name for o in meshes[:16]],
    "meshes": len(meshes), "tris": total_tris,
    "size_m": [round(sx,3), round(sy,3), round(sz,3)],
    "aspect_xyz": [round(sx/max(sz,1e-4),2), round(sy/max(sz,1e-4),2), 1.0],
    "materials": len(bpy.data.materials),
    "armatures_found": armatures_found,
    "stripped_rigs": stripped_rigs,
    "warning_prerigged": (len(armatures_found) > 0 and stripped_rigs == 0),
    "views": views,
}}
print("GEM_3DFIND_JSON:" + json.dumps(info))
"""
    with open(bpy_script, "w", encoding="utf-8") as bf:
        bf.write(code)
    try:
        proc = subprocess.run(["blender", "--background", "--python", bpy_script], capture_output=True, text=True, timeout=180)
    except FileNotFoundError:
        print(json.dumps({"ok": False, "err": "blender not found on PATH"}))
        sys.exit(1)
    except subprocess.TimeoutExpired:
        print(json.dumps({"ok": False, "err": "blender prep timed out after 180s"}))
        sys.exit(1)
    for line in proc.stdout.splitlines():
        if line.startswith("GEM_3DFIND_JSON:"):
            try:
                info = json.loads(line.split("GEM_3DFIND_JSON:", 1)[1])
                sheet = os.path.join(out_dir, f"{stem}_contact_sheet.png")
                make_2x2_sheet(info["views"], sheet, f"{stem} (expect: {args.expect or 'verify manually!'})")
            except Exception as e:
                print(json.dumps({"ok": False, "err": f"post-prep failed: {e}"}))
                sys.exit(1)
            info["contact_sheet"] = sheet
            if args.expect:
                kws = [k.strip().lower() for k in args.expect.split() if len(k.strip()) > 2]
                hay = (" ".join(info["mesh_names"]) + " " + stem + " " + src).lower()
                hits = [k for k in kws if k in hay]
                info["expect_check"] = {
                    "expected": args.expect,
                    "keyword_hits": hits,
                    "must_verify_visually": True,
                }
            print(json.dumps(info, indent=2))
            return
    print(json.dumps({"ok": False, "err": "blender prep failed", "stderr_tail": proc.stderr[-800:]}))
    sys.exit(1)


if __name__ == "__main__":
    main()
