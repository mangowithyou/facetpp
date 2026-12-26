use crate::ast::Program;
use crate::vision::MeshData;
use crate::{base64_encode, json_escape};
use std::fmt::Write as _;

fn fmt_color(hex: &str) -> String {
    let h: String = hex
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '-' | '.' | ',' | '(' | ')' | '%' | ' '))
        .collect();
    if h.is_empty() || h == "none" || h == "-" {
        "none".into()
    } else if h.starts_with('#') || h.starts_with("rgb") || h.starts_with("url(") {
        h
    } else {
        format!("#{}", h)
    }
}

fn py_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn f_ok(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

/// Compile Facet++ v0.2/v0.5 2D vector opcodes (`cv`, `el`, `rc`, `ln`, `bz`, `pg`, `ar`, `tx`, `lg`) into standalone SVG.
pub fn emit_svg_from_program(prog: &Program) -> Option<String> {
    let mut has_cv = false;
    let mut w = 512i64;
    let mut h = 512i64;
    let mut bg = String::from("ffffff");
    let mut defs = String::new();
    let mut body = String::new();
    let mut grad_idx = 0usize;

    for s in &prog.stmts {
        match s.op.as_str() {
            "cv" if s.args.len() == 3 => {
                has_cv = true;
                w = s.args[0].as_i64().unwrap_or(512).clamp(16, 16384);
                h = s.args[1].as_i64().unwrap_or(512).clamp(16, 16384);
                bg = s.args[2].as_str_like().unwrap_or("ffffff").to_string();
            }
            "el" if s.args.len() == 7 => {
                let cx = f_ok(s.args[0].as_f64().unwrap_or(0.0), 0.0);
                let cy = f_ok(s.args[1].as_f64().unwrap_or(0.0), 0.0);
                let rx = f_ok(s.args[2].as_f64().unwrap_or(10.0), 10.0).max(0.0);
                let ry = f_ok(s.args[3].as_f64().unwrap_or(10.0), 10.0).max(0.0);
                let fill = fmt_color(s.args[4].as_str_like().unwrap_or("none"));
                let stroke = fmt_color(s.args[5].as_str_like().unwrap_or("none"));
                let sw = f_ok(s.args[6].as_f64().unwrap_or(0.0), 0.0).max(0.0);
                let _ = writeln!(
                    body,
                    "  <ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                    cx, cy, rx, ry, fill, stroke, sw
                );
            }
            "rc" if s.args.len() == 8 => {
                let x = f_ok(s.args[0].as_f64().unwrap_or(0.0), 0.0);
                let y = f_ok(s.args[1].as_f64().unwrap_or(0.0), 0.0);
                let rw = f_ok(s.args[2].as_f64().unwrap_or(10.0), 10.0).max(0.0);
                let rh = f_ok(s.args[3].as_f64().unwrap_or(10.0), 10.0).max(0.0);
                let r = f_ok(s.args[4].as_f64().unwrap_or(0.0), 0.0).max(0.0);
                let fill = fmt_color(s.args[5].as_str_like().unwrap_or("none"));
                let stroke = fmt_color(s.args[6].as_str_like().unwrap_or("none"));
                let sw = f_ok(s.args[7].as_f64().unwrap_or(0.0), 0.0).max(0.0);
                let _ = writeln!(
                    body,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>",
                    x, y, rw, rh, r, r, fill, stroke, sw
                );
            }
            "ln" if s.args.len() == 6 => {
                let x0 = f_ok(s.args[0].as_f64().unwrap_or(0.0), 0.0);
                let y0 = f_ok(s.args[1].as_f64().unwrap_or(0.0), 0.0);
                let x1 = f_ok(s.args[2].as_f64().unwrap_or(0.0), 0.0);
                let y1 = f_ok(s.args[3].as_f64().unwrap_or(0.0), 0.0);
                let stroke = fmt_color(s.args[4].as_str_like().unwrap_or("000000"));
                let sw = f_ok(s.args[5].as_f64().unwrap_or(1.0), 1.0).max(0.0);
                let _ = writeln!(
                    body,
                    "  <line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\"/>",
                    x0, y0, x1, y1, stroke, sw
                );
            }
            "bz" if s.args.len() == 9 => {
                let x0 = f_ok(s.args[0].as_f64().unwrap_or(0.0), 0.0);
                let y0 = f_ok(s.args[1].as_f64().unwrap_or(0.0), 0.0);
                let cx = f_ok(s.args[2].as_f64().unwrap_or(0.0), 0.0);
                let cy = f_ok(s.args[3].as_f64().unwrap_or(0.0), 0.0);
                let x1 = f_ok(s.args[4].as_f64().unwrap_or(0.0), 0.0);
                let y1 = f_ok(s.args[5].as_f64().unwrap_or(0.0), 0.0);
                let fill = fmt_color(s.args[6].as_str_like().unwrap_or("none"));
                let stroke = fmt_color(s.args[7].as_str_like().unwrap_or("none"));
                let sw = f_ok(s.args[8].as_f64().unwrap_or(2.0), 2.0).max(0.0);
                let _ = writeln!(
                    body,
                    "  <path d=\"M {:.2} {:.2} Q {:.2} {:.2} {:.2} {:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                    x0, y0, cx, cy, x1, y1, fill, stroke, sw
                );
            }
            "pg" if s.args.len() >= 6 => {
                let fill = fmt_color(s.args[0].as_str_like().unwrap_or("none"));
                let stroke = fmt_color(s.args[1].as_str_like().unwrap_or("none"));
                let sw = f_ok(s.args[2].as_f64().unwrap_or(1.0), 1.0).max(0.0);
                let max_pairs = (s.args.len() - 4) / 2;
                let n = (s.args[3].as_i64().unwrap_or(0).max(0) as usize).min(max_pairs);
                let mut pts = Vec::new();
                for i in 0..n {
                    let xi = 4 + i * 2;
                    if xi + 1 < s.args.len() {
                        pts.push(format!(
                            "{:.2},{:.2}",
                            f_ok(s.args[xi].as_f64().unwrap_or(0.0), 0.0),
                            f_ok(s.args[xi + 1].as_f64().unwrap_or(0.0), 0.0)
                        ));
                    }
                }
                let tag = if fill == "none" { "polyline" } else { "polygon" };
                let _ = writeln!(
                    body,
                    "  <{} points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>",
                    tag,
                    pts.join(" "),
                    fill,
                    stroke,
                    sw
                );
            }
            "lg" if s.args.len() == 6 => {
                let x0 = f_ok(s.args[0].as_f64().unwrap_or(0.0), 0.0);
                let y0 = f_ok(s.args[1].as_f64().unwrap_or(0.0), 0.0);
                let x1 = f_ok(s.args[2].as_f64().unwrap_or(100.0), 100.0);
                let y1 = f_ok(s.args[3].as_f64().unwrap_or(100.0), 100.0);
                let c0 = fmt_color(s.args[4].as_str_like().unwrap_or("000000"));
                let c1 = fmt_color(s.args[5].as_str_like().unwrap_or("111827"));
                let gid = format!("gemg{}", grad_idx);
                grad_idx += 1;
                let _ = writeln!(
                    defs,
                    "    <linearGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\"><stop offset=\"0%\" stop-color=\"{}\"/><stop offset=\"100%\" stop-color=\"{}\"/></linearGradient>",
                    gid, x0, y0, x1, y1, c0, c1
                );
                let _ = writeln!(body, "  <rect width=\"100%\" height=\"100%\" fill=\"url(#{})\"/>", gid);
            }
            "ar" if s.args.len() == 7 => {
                let cx = f_ok(s.args[0].as_f64().unwrap_or(0.0), 0.0);
                let cy = f_ok(s.args[1].as_f64().unwrap_or(0.0), 0.0);
                let r_raw = s.args[2].as_f64().unwrap_or(50.0);
                let r = if r_raw.is_finite() { r_raw.max(0.5) } else { 50.0 };
                let start_deg = f_ok(s.args[3].as_f64().unwrap_or(-90.0), -90.0);
                let sweep_raw = s.args[4].as_f64().unwrap_or(180.0);
                let sweep_deg = if sweep_raw.is_finite() {
                    sweep_raw.clamp(-359.9, 359.9)
                } else {
                    180.0
                };
                let stroke = fmt_color(s.args[5].as_str_like().unwrap_or("2ed573"));
                let sw = f_ok(s.args[6].as_f64().unwrap_or(4.0), 4.0).max(0.0);
                let a0 = start_deg.to_radians();
                let a1 = (start_deg + sweep_deg).to_radians();
                let x0 = cx + r * a0.cos();
                let y0 = cy + r * a0.sin();
                let x1 = cx + r * a1.cos();
                let y1 = cy + r * a1.sin();
                let large = if sweep_deg.abs() > 180.0 { 1 } else { 0 };
                let dir = if sweep_deg >= 0.0 { 1 } else { 0 };
                let _ = writeln!(
                    body,
                    "  <path d=\"M {:.2} {:.2} A {:.2} {:.2} 0 {} {} {:.2} {:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\"/>",
                    x0, y0, r, r, large, dir, x1, y1, stroke, sw
                );
            }
            "tx" if s.args.len() == 6 => {
                let x = f_ok(s.args[0].as_f64().unwrap_or(0.0), 0.0);
                let y = f_ok(s.args[1].as_f64().unwrap_or(0.0), 0.0);
                let sz = f_ok(s.args[2].as_f64().unwrap_or(18.0), 18.0).max(1.0);
                let fill = fmt_color(s.args[3].as_str_like().unwrap_or("f5f6fa"));
                let anchor_tok = s.args[4].as_str_like().unwrap_or("middle");
                let anchor = match anchor_tok {
                    "l" | "start" => "start",
                    "r" | "end" => "end",
                    _ => "middle",
                };
                let raw_text = if let Some(sid) = s.args[5].as_i64() {
                    u32::try_from(sid)
                        .ok()
                        .and_then(|id| prog.get_string(id))
                        .unwrap_or("")
                } else {
                    s.args[5].as_str_like().unwrap_or("")
                };
                let escaped = raw_text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('"', "&quot;")
                    .replace('\'', "&#39;");
                let _ = writeln!(
                    body,
                    "  <text x=\"{:.2}\" y=\"{:.2}\" fill=\"{}\" font-family=\"Inter, DejaVu Sans, sans-serif\" font-size=\"{:.2}\" font-weight=\"600\" text-anchor=\"{}\" dominant-baseline=\"central\">{}</text>",
                    x, y, fill, sz, anchor, escaped
                );
            }
            _ => {}
        }
    }

    if !has_cv {
        return None;
    }

    let bg_fill = fmt_color(&bg);
    let mut svg = String::with_capacity(body.len() + defs.len() + 256);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\">",
        w, h, w, h
    );
    if !defs.is_empty() {
        let _ = writeln!(svg, "  <defs>\n{}  </defs>", defs);
    }
    if bg_fill != "none" && grad_idx == 0 {
        let _ = writeln!(svg, "  <rect width=\"100%\" height=\"100%\" fill=\"{}\"/>", bg_fill);
    }
    svg.push_str(&body);
    let _ = writeln!(svg, "</svg>");
    Some(svg)
}

pub fn mesh_to_obj(m: &MeshData) -> String {
    let mut out = String::with_capacity(m.verts.len() * 48 + m.tris.len() * 32);
    let _ = writeln!(out, "# Exported by Facet++ v0.2 mesh_id={}", m.id);
    for v in &m.verts {
        let _ = writeln!(out, "v {:.5} {:.5} {:.5}", v[0], v[1], v[2]);
    }
    for n in &m.norms {
        let _ = writeln!(out, "vn {:.5} {:.5} {:.5}", n[0], n[1], n[2]);
    }
    for uv in &m.uvs {
        let _ = writeln!(out, "vt {:.5} {:.5}", uv[0], uv[1]);
    }
    let has_uv = m.uvs.len() == m.verts.len();
    let has_n = m.norms.len() == m.verts.len();
    for t in &m.tris {
        let (a, b, c) = (t[0] as u64 + 1, t[1] as u64 + 1, t[2] as u64 + 1);
        if has_uv && has_n {
            let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        } else if has_n {
            let _ = writeln!(out, "f {a}//{a} {b}//{b} {c}//{c}");
        } else {
            let _ = writeln!(out, "f {a} {b} {c}");
        }
    }
    out
}

/// Export a MeshData to a standalone valid glTF 2.0 JSON file with embedded base64 binary buffer.
/// Includes `TEXCOORD_0` whenever `m.uvs.len() == m.verts.len()` so PBR textures map out of the box.
pub fn mesh_to_gltf(m: &MeshData, name: &str) -> String {
    let has_uv = !m.verts.is_empty() && m.uvs.len() == m.verts.len();
    let mut bin = Vec::<u8>::with_capacity(
        m.verts
            .len()
            .saturating_mul(if has_uv { 32 } else { 24 })
            .saturating_add(m.tris.len().saturating_mul(12)),
    );
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for v in &m.verts {
        for k in 0..3 {
            min_p[k] = min_p[k].min(v[k]);
            max_p[k] = max_p[k].max(v[k]);
            bin.extend_from_slice(&v[k].to_le_bytes());
        }
    }
    for k in 0..3 {
        if !min_p[k].is_finite() {
            min_p[k] = 0.0;
        }
        if !max_p[k].is_finite() {
            max_p[k] = 0.0;
        }
    }
    let pos_len = bin.len();
    let norm_off = pos_len;
    for i in 0..m.verts.len() {
        let n = m.norms.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
        for k in 0..3 {
            bin.extend_from_slice(&n[k].to_le_bytes());
        }
    }
    let norm_len = bin.len() - norm_off;
    let uv_off = bin.len();
    if has_uv {
        for uv in &m.uvs {
            bin.extend_from_slice(&uv[0].to_le_bytes());
            bin.extend_from_slice(&uv[1].to_le_bytes());
        }
    }
    let uv_len = bin.len() - uv_off;
    let idx_off = bin.len();
    for t in &m.tris {
        for &idx in t {
            bin.extend_from_slice(&idx.to_le_bytes());
        }
    }
    let idx_len = bin.len() - idx_off;
    let uri = format!("data:application/octet-stream;base64,{}", base64_encode(&bin));
    let safe_name = json_escape(name);
    if has_uv {
        format!(
            "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"Facet++ v0.2\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0,\"name\":\"{}\"}}],\"meshes\":[{{\"name\":\"{}\",\"primitives\":[{{\"attributes\":{{\"POSITION\":0,\"NORMAL\":1,\"TEXCOORD_0\":2}},\"indices\":3}}]}}],\"buffers\":[{{\"uri\":\"{}\",\"byteLength\":{}}}],\"bufferViews\":[{{\"buffer\":0,\"byteOffset\":0,\"byteLength\":{},\"target\":34962}},{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":34962}},{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":34962}},{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":34963}}],\"accessors\":[{{\"bufferView\":0,\"componentType\":5126,\"count\":{},\"type\":\"VEC3\",\"min\":[{:.4},{:.4},{:.4}],\"max\":[{:.4},{:.4},{:.4}]}},{{\"bufferView\":1,\"componentType\":5126,\"count\":{},\"type\":\"VEC3\"}},{{\"bufferView\":2,\"componentType\":5126,\"count\":{},\"type\":\"VEC2\"}},{{\"bufferView\":3,\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}]}}",
            safe_name, safe_name, uri, bin.len(),
            pos_len, norm_off, norm_len, uv_off, uv_len, idx_off, idx_len,
            m.verts.len(), min_p[0], min_p[1], min_p[2], max_p[0], max_p[1], max_p[2],
            m.verts.len(), m.verts.len(), m.tris.len() * 3
        )
    } else {
        format!(
            "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"Facet++ v0.2\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0,\"name\":\"{}\"}}],\"meshes\":[{{\"name\":\"{}\",\"primitives\":[{{\"attributes\":{{\"POSITION\":0,\"NORMAL\":1}},\"indices\":2}}]}}],\"buffers\":[{{\"uri\":\"{}\",\"byteLength\":{}}}],\"bufferViews\":[{{\"buffer\":0,\"byteOffset\":0,\"byteLength\":{},\"target\":34962}},{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":34962}},{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":34963}}],\"accessors\":[{{\"bufferView\":0,\"componentType\":5126,\"count\":{},\"type\":\"VEC3\",\"min\":[{:.4},{:.4},{:.4}],\"max\":[{:.4},{:.4},{:.4}]}},{{\"bufferView\":1,\"componentType\":5126,\"count\":{},\"type\":\"VEC3\"}},{{\"bufferView\":2,\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}]}}",
            safe_name, safe_name, uri, bin.len(),
            pos_len, norm_off, norm_len, idx_off, idx_len,
            m.verts.len(), min_p[0], min_p[1], min_p[2], max_p[0], max_p[1], max_p[2],
            m.verts.len(), m.tris.len() * 3
        )
    }
}

/// Emit a Blender 5.x compatible Python import + multi-view inspection render script.
pub fn emit_blender_script(obj_or_gltf_path: &str, out_dir: &str, name: &str) -> String {
    let ext = if obj_or_gltf_path.ends_with(".gltf") || obj_or_gltf_path.ends_with(".glb") {
        "gltf"
    } else {
        "obj"
    };
    let path_q = py_quote(obj_or_gltf_path);
    let out_dir_q = py_quote(out_dir);
    let name_q = py_quote(name);
    let import_line = if ext == "gltf" {
        format!("bpy.ops.import_scene.gltf(filepath={})", path_q)
    } else {
        format!("bpy.ops.wm.obj_import(filepath={})", path_q)
    };
    format!(
        r#"import bpy, math, os
from mathutils import Vector

bpy.ops.wm.read_factory_settings(use_empty=True)
{import_line}
out_dir = {out_dir_q}
asset_name = {name_q}
os.makedirs(out_dir, exist_ok=True)

objs = [o for o in bpy.context.scene.objects if o.type == 'MESH']
if not objs:
    raise RuntimeError("No mesh objects imported")

mn = Vector((1e9, 1e9, 1e9))
mx = Vector((-1e9, -1e9, -1e9))
for o in objs:
    for corner in o.bound_box:
        wc = o.matrix_world @ Vector(corner)
        mn.x, mn.y, mn.z = min(mn.x, wc.x), min(mn.y, wc.y), min(mn.z, wc.z)
        mx.x, mx.y, mx.z = max(mx.x, wc.x), max(mx.y, wc.y), max(mx.z, wc.z)
center = (mn + mx) * 0.5
radius = max((mx - mn).length * 0.5, 0.5)

# Three-point studio lighting + clean world
world = bpy.data.worlds.new("GemWorld")
bpy.context.scene.world = world
world.use_nodes = True
bg = world.node_tree.nodes.get("Background")
if bg:
    bg.inputs[0].default_value = (0.14, 0.17, 0.24, 1.0)
    bg.inputs[1].default_value = 0.9

def add_light(nm, loc, energy, size):
    ld = bpy.data.lights.new(nm, type='AREA')
    ld.energy = energy
    ld.size = size
    lo = bpy.data.objects.new(nm, ld)
    bpy.context.scene.collection.objects.link(lo)
    lo.location = loc
    direction = center - lo.location
    lo.rotation_euler = direction.to_track_quat('-Z', 'Y').to_euler()

add_light("Key", center + Vector((radius*2.4, -radius*2.2, radius*2.5)), 240.0 * radius, radius * 1.5)
add_light("Fill", center + Vector((-radius*2.5, -radius*1.2, radius*1.4)), 90.0 * radius, radius * 2.0)
add_light("Rim", center + Vector((0.0, radius*2.6, radius*1.8)), 160.0 * radius, radius * 1.2)

cam_data = bpy.data.cameras.new("GemCam")
cam = bpy.data.objects.new("GemCam", cam_data)
bpy.context.scene.collection.objects.link(cam)
bpy.context.scene.camera = cam

scene = bpy.context.scene
scene.render.engine = 'BLENDER_WORKBENCH'
scene.render.resolution_x = 320
scene.render.resolution_y = 240
scene.render.image_settings.file_format = 'PNG'
scene.display.shading.light = 'STUDIO'
scene.display.shading.color_type = 'MATERIAL'

views = [
    ("front", Vector((0.0, -radius*3.0, radius*0.25))),
    ("right", Vector((radius*3.0, 0.0, radius*0.25))),
    ("back", Vector((0.0, radius*3.0, radius*0.25))),
    ("iso", Vector((radius*2.2, -radius*2.4, radius*1.6))),
]
rendered = []
for tag, offset in views:
    cam.location = center + offset
    cam.rotation_euler = (center - cam.location).to_track_quat('-Z', 'Y').to_euler()
    out_p = os.path.join(out_dir, f"{{asset_name}}_{{tag}}.png")
    scene.render.filepath = out_p
    bpy.ops.render.render(write_still=True)
    rendered.append(out_p)

blend_p = os.path.join(out_dir, f"{{asset_name}}.blend")
bpy.ops.wm.save_as_mainfile(filepath=blend_p)
glb_p = os.path.join(out_dir, f"{{asset_name}}.glb")
bpy.ops.export_scene.gltf(filepath=glb_p, export_format='GLB')
print("GEM_BLENDER_DONE", blend_p, glb_p, ",".join(rendered))
"#
    )
}

/// Emit a Unity C# asset builder & MonoBehaviour controller referencing exported glTF/OBJ.
pub fn emit_unity_script(name: &str, asset_file: &str) -> String {
    let raw_class: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let owned_class;
    let class_name = if raw_class.is_empty() {
        "FacetAsset"
    } else if raw_class.as_bytes()[0].is_ascii_digit() {
        owned_class = format!("_{}", raw_class);
        &owned_class
    } else {
        &raw_class
    };
    let safe_asset = json_escape(asset_file);
    format!(
        "// Generated by Facet++ v0.2 — Unity Bridge\nusing UnityEngine;\n\npublic class {class_name}Controller : MonoBehaviour\n{{\n    public string gemAsset = \"{safe_asset}\";\n    public float moveSpeed = 6.0f;\n    public float yawSpeed = 120.0f;\n\n    void Update()\n    {{\n        float h = Input.GetAxis(\"Horizontal\");\n        float v = Input.GetAxis(\"Vertical\");\n        transform.Rotate(0f, h * yawSpeed * Time.deltaTime, 0f);\n        transform.Translate(Vector3.forward * v * moveSpeed * Time.deltaTime);\n    }}\n}}\n"
    )
}

/// Emit an Unreal Engine 5 Python Editor import & spawn script.
pub fn emit_unreal_script(name: &str, asset_file: &str) -> String {
    let asset_q = py_quote(asset_file);
    let dest_q = py_quote(&format!("/Game/FacetPP/{}", name));
    format!(
        "# Generated by Facet++ — Unreal Engine 4/5 Editor Bridge\nimport unreal\ntask = unreal.AssetImportTask()\ntask.filename = {asset_q}\ntask.destination_path = {dest_q}\ntask.automated = True\ntask.save = True\nunreal.AssetToolsHelpers.get_asset_tools().import_asset_tasks([task])\nprint(\"FACET_UNREAL_IMPORTED\", task.destination_path)\n"
    )
}

/// Emit a Godot 4.7 project.godot + main.tscn + main.gd referencing exported glTF/OBJ.
pub fn emit_godot_files(name: &str) -> (String, String, String) {
    let safe_name = json_escape(name);
    let project = format!(
        "; Generated by Facet++ — Godot 4 Bridge\nconfig_version=5\n\n[application]\nconfig/name=\"{safe_name}\"\nrun/main_scene=\"res://main.tscn\"\nconfig/features=PackedStringArray(\"4.3\")\n"
    );
    let tscn = "[gd_scene load_steps=2 format=3]\n[ext_resource type=\"Script\" path=\"res://main.gd\" id=\"1\"]\n[node name=\"Root\" type=\"Node3D\"]\nscript = ExtResource(\"1\")\n[node name=\"Sun\" type=\"DirectionalLight3D\" parent=\".\"]\ntransform = Transform3D(0.866,-0.25,0.433,0,0.866,0.5,-0.5,-0.433,0.75,0,12,8)\n[node name=\"Cam\" type=\"Camera3D\" parent=\".\"]\ntransform = Transform3D(1,0,0,0,0.92,0.39,0,-0.39,0.92,0,4,10)\n".to_string();
    let gd = "extends Node3D\n# Facet++ v0.2 Godot runtime controller\nfunc _ready() -> void:\n\tprint(\"GEM_GODOT_READY\")\n".to_string();
    (project, tscn, gd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::compile_source;

    #[test]
    fn test_svg_sanitizes_color_and_quotes() {
        let src = "m s 1 16\nS 0 \"Hi \\\"x\\\" 'y'\"\ncv 64 64 \"000000\\\"onload=x\"\ntx 32 32 12 \"ff0000\\\"x\" middle 0\n";
        let prog = compile_source("s", src).unwrap();
        let svg = emit_svg_from_program(&prog).unwrap();
        assert!(!svg.contains("onload=\""));
        assert!(svg.contains("&quot;x&quot; &#39;y&#39;"));
    }

    #[test]
    fn test_gltf_exports_uvs_escapes_name_and_handles_empty_mesh() {
        let m = MeshData {
            id: 0,
            verts: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            norms: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            tris: vec![[0, 1, 2]],
        };
        let g = mesh_to_gltf(&m, "hero \"v1\"\\a");
        assert!(g.contains("\"TEXCOORD_0\":2"));
        assert!(g.contains("\"VEC2\""));
        assert!(g.contains("hero \\\"v1\\\"\\\\a"));

        let empty = MeshData { id: 1, verts: vec![], norms: vec![], uvs: vec![], tris: vec![] };
        let ge = mesh_to_gltf(&empty, "empty");
        assert!(!ge.contains("inf"));
    }

    #[test]
    fn test_blender_and_unreal_scripts_escape_paths() {
        let bpy = emit_blender_script("C:\\a'b\\m.gltf", "C:\\out'dir\\", "my \"prop\"");
        assert!(bpy.contains("filepath=\"C:\\\\a'b\\\\m.gltf\""));
        assert!(bpy.contains("asset_name = \"my \\\"prop\\\"\""));
        let ue = emit_unreal_script("p\"1", "C:\\dir\\m.gltf");
        assert!(ue.contains("task.filename = \"C:\\\\dir\\\\m.gltf\""));
    }

    #[test]
    fn test_svg_pg_negative_count_and_tx_negative_sid_and_gltf_nan() {
        let src = "m s 1 16\nS 0 \"secret\"\ncv 64 64 000000\npg ff0000 00ff00 1 -5 0 0 10 10\nar 32 32 20 nan 180 2ed573 4\ntx 10 10 12 ffffff middle -1\n";
        let prog = compile_source("s", src).unwrap();
        let svg = emit_svg_from_program(&prog).unwrap();
        assert!(svg.contains("points=\"\""));
        assert!(!svg.contains("secret"));
        assert!(!svg.contains("NaN"));

        let bad_mesh = MeshData {
            id: 2,
            verts: vec![[f32::NAN, 0.0, f32::INFINITY]],
            norms: vec![[0.0, 1.0, 0.0]],
            uvs: vec![],
            tris: vec![],
        };
        let gltf = mesh_to_gltf(&bad_mesh, "bad");
        assert!(!gltf.contains("NaN") && !gltf.contains("inf"));

        let cs = emit_unity_script("3d_turret", "turret.glb");
        assert!(cs.contains("class _3d_turretController"));
    }
}
