use facet_core::checker::compile_source;
use facet_core::export2d3d::{
    emit_blender_script, emit_godot_files, emit_svg_from_program, emit_unity_script,
    emit_unreal_script, mesh_to_gltf, mesh_to_obj,
};
use facet_core::json_escape;
use facet_core::vision::{analyze_image, analyze_mesh, ImageBuffer, MeshData};
use facet_core::vm::{make_procedural_mesh, run_headless};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Minimal zero-dependency JSON parser supporting objects, arrays, strings, numbers, bools, null.
#[allow(dead_code)]
#[derive(Clone, Debug)]
enum JVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    fn get(&self, key: &str) -> Option<&JVal> {
        match self {
            JVal::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            JVal::Num(n) => Some(*n as i64),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

struct JParser<'a> {
    b: &'a [u8],
    p: usize,
    depth: usize,
}

impl<'a> JParser<'a> {
    fn skip_ws(&mut self) {
        while self.p < self.b.len() && self.b[self.p].is_ascii_whitespace() {
            self.p += 1;
        }
    }
    fn parse(&mut self) -> Option<JVal> {
        if self.depth > 64 {
            return None;
        }
        self.skip_ws();
        let &c = self.b.get(self.p)?;
        match c {
            b'"' => self.parse_str().map(JVal::Str),
            b'{' => {
                self.depth += 1;
                let res = self.parse_obj();
                self.depth -= 1;
                res
            }
            b'[' => {
                self.depth += 1;
                let res = self.parse_arr();
                self.depth -= 1;
                res
            }
            b't' if self.b[self.p..].starts_with(b"true") => { self.p += 4; Some(JVal::Bool(true)) }
            b'f' if self.b[self.p..].starts_with(b"false") => { self.p += 5; Some(JVal::Bool(false)) }
            b'n' if self.b[self.p..].starts_with(b"null") => { self.p += 4; Some(JVal::Null) }
            b'-' | b'0'..=b'9' => self.parse_num().map(JVal::Num),
            _ => None,
        }
    }
    fn parse_str(&mut self) -> Option<String> {
        if self.b.get(self.p) != Some(&b'"') { return None; }
        self.p += 1;
        let mut raw = Vec::<u8>::new();
        while self.p < self.b.len() {
            let c = self.b[self.p];
            self.p += 1;
            if c == b'"' {
                return String::from_utf8(raw).ok();
            }
            if c == b'\\' {
                let esc = *self.b.get(self.p)?;
                self.p += 1;
                match esc {
                    b'"' => raw.push(b'"'),
                    b'\\' => raw.push(b'\\'),
                    b'/' => raw.push(b'/'),
                    b'b' => raw.push(0x08),
                    b'f' => raw.push(0x0C),
                    b'n' => raw.push(b'\n'),
                    b'r' => raw.push(b'\r'),
                    b't' => raw.push(b'\t'),
                    b'u' => {
                        if self.p + 4 > self.b.len() { return None; }
                        let hex = std::str::from_utf8(&self.b[self.p..self.p + 4]).ok()?;
                        self.p += 4;
                        let code = u16::from_str_radix(hex, 16).ok()?;
                        let ch_opt = if (0xD800..=0xDBFF).contains(&code)
                            && self.p + 6 <= self.b.len()
                            && self.b[self.p] == b'\\'
                            && self.b[self.p + 1] == b'u'
                        {
                            let lo_hex = std::str::from_utf8(&self.b[self.p + 2..self.p + 6]).ok()?;
                            let lo = u16::from_str_radix(lo_hex, 16).ok()?;
                            if (0xDC00..=0xDFFF).contains(&lo) {
                                self.p += 6;
                                let cp = 0x10000 + (((code - 0xD800) as u32) << 10) + ((lo - 0xDC00) as u32);
                                char::from_u32(cp)
                            } else {
                                None
                            }
                        } else {
                            char::from_u32(code as u32)
                        };
                        if let Some(ch) = ch_opt {
                            let mut buf = [0u8; 4];
                            raw.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                    }
                    x => raw.push(x),
                }
            } else {
                raw.push(c);
            }
        }
        None
    }
    fn parse_num(&mut self) -> Option<f64> {
        let start = self.p;
        while self.p < self.b.len() && (self.b[self.p].is_ascii_digit() || b"-+.eE".contains(&self.b[self.p])) {
            self.p += 1;
        }
        std::str::from_utf8(&self.b[start..self.p]).ok()?.parse().ok()
    }
    fn parse_arr(&mut self) -> Option<JVal> {
        self.p += 1;
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.b.get(self.p) == Some(&b']') { self.p += 1; return Some(JVal::Arr(items)); }
            items.push(self.parse()?);
            self.skip_ws();
            if self.b.get(self.p) == Some(&b',') { self.p += 1; }
            else if self.b.get(self.p) == Some(&b']') { self.p += 1; return Some(JVal::Arr(items)); }
            else { return None; }
        }
    }
    fn parse_obj(&mut self) -> Option<JVal> {
        self.p += 1;
        let mut entries = Vec::new();
        loop {
            self.skip_ws();
            if self.b.get(self.p) == Some(&b'}') { self.p += 1; return Some(JVal::Obj(entries)); }
            let k = self.parse_str()?;
            self.skip_ws();
            if self.b.get(self.p) != Some(&b':') { return None; }
            self.p += 1;
            let v = self.parse()?;
            entries.push((k, v));
            self.skip_ws();
            if self.b.get(self.p) == Some(&b',') { self.p += 1; }
            else if self.b.get(self.p) == Some(&b'}') { self.p += 1; return Some(JVal::Obj(entries)); }
            else { return None; }
        }
    }
}

fn facetpp_home() -> PathBuf {
    if let Ok(h) = std::env::var("FACETPP_HOME").or_else(|_| std::env::var("GEMPP_HOME")) {
        if !h.is_empty() {
            return PathBuf::from(h);
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".facet++")
}

fn default_tmp_dir(sub: &str) -> PathBuf {
    std::env::temp_dir().join(sub)
}

fn cmd_output_text(o: &std::process::Output) -> String {
    let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
    if !out.is_empty() {
        return out;
    }
    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
    if !err.is_empty() {
        return format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&err));
    }
    format!("{{\"ok\":false,\"err\":\"command exited with status {}\"}}", o.status)
}

fn find_py_tool(script_name: &str) -> PathBuf {
    let primary = facetpp_home().join("tools").join(script_name);
    if primary.is_file() {
        return primary;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in ["../tools", "../../tools"] {
                let cand = dir.join(rel).join(script_name);
                if cand.is_file() {
                    return cand;
                }
            }
        }
    }
    primary
}

fn run_py_tool(script_name: &str, args: &[&str]) -> io::Result<std::process::Output> {
    let script = find_py_tool(script_name);
    match Command::new("python3").arg(&script).args(args).output() {
        Ok(o) => Ok(o),
        Err(_) => Command::new("python").arg(&script).args(args).output(),
    }
}

fn tool_which(bin: &str, ver_flag: &str) -> String {
    match Command::new(bin).arg(ver_flag).output() {
        Ok(o) if o.status.success() => {
            let txt = String::from_utf8_lossy(&o.stdout);
            let first = txt.lines().next().unwrap_or("").trim();
            format!("{{\"available\":true,\"version\":\"{}\"}}", json_escape(first))
        }
        _ => "{\"available\":false,\"version\":\"\"}".into(),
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

fn safe_stem(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() || trimmed.contains("..") {
        fallback.into()
    } else {
        trimmed.into()
    }
}

fn inspect_any_image(path: &Path) -> Result<String, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let img = if ext == "ppm" {
        ImageBuffer::read_ppm(path)?
    } else {
        let tmp = std::env::temp_dir().join(format!("facet_mcp_{}.ppm", std::process::id()));
        let converter = if Command::new("magick").arg("-version").output().map(|o| o.status.success()).unwrap_or(false) {
            "magick"
        } else {
            "convert"
        };
        let st = Command::new(converter)
            .args([path.as_os_str(), std::ffi::OsStr::new("-resize"), std::ffi::OsStr::new("320x320>"), tmp.as_os_str()])
            .status()
            .map_err(|e| format!("failed to run {}: {}", converter, e))?;
        if !st.success() {
            let _ = fs::remove_file(&tmp);
            return Err("image conversion to PPM failed".into());
        }
        let res = ImageBuffer::read_ppm(&tmp);
        let _ = fs::remove_file(&tmp);
        res?
    };
    Ok(analyze_image(&img).to_json())
}

fn load_source(args: &JVal) -> Result<(String, String), String> {
    if let Some(src) = args.get("source").and_then(|v| v.as_str()) {
        return Ok(("inline.gpp".into(), src.to_string()));
    }
    if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
        let src = fs::read_to_string(path).map_err(|e| e.to_string())?;
        return Ok((path.to_string(), src));
    }
    Err("provide either 'source' or 'path'".into())
}

fn handle_tool_call(name: &str, args: &JVal) -> (bool, String) {
    let canon = name.strip_prefix("gem_").map(|r| format!("facet_{}", r)).unwrap_or_else(|| name.to_string());
    match canon.as_str() {
        "facet_capabilities" => {
            let txt = format!(
                "{{\"ok\":true,\"server\":\"facetpp-mcp/0.2.0\",\"tools\":{{\"blender\":{},\"godot\":{},\"inkscape\":{},\"magick\":{},\"ffmpeg\":{},\"gcc\":{},\"gpp\":{},\"unity\":{}}}}}",
                tool_which("blender", "--version"),
                tool_which("godot", "--version"),
                tool_which("inkscape", "--version"),
                tool_which("magick", "-version"),
                tool_which("ffmpeg", "-version"),
                tool_which("cc", "--version"),
                tool_which("g++", "--version"),
                tool_which("unity", "--version"),
            );
            (false, txt)
        }
        "facet_design_guide" => {
            let tier = args.get("tier").and_then(|v| v.as_str()).unwrap_or("all").to_ascii_lowercase();
            let core = concat!(
                "Facet++ Engineering Discipline & Zero-Blindness Loop:\n",
                "0. NO CUTTING CORNERS: Guessing is cutting corners. Never invent APIs, file contents, causes, or results. Verify with real tool output before claiming success OR impossibility. Never silently build a simplified clone when asked to port/rework an existing codebase — verify whether a faithful port is feasible, and if not, state clearly that you cannot and why.\n",
                "1. REFERENCE FIRST: Before drawing or modeling any recognizable subject (character, mascot, weapon, vehicle, building, game HUD), use web search / reference images to verify exact silhouette, proportions, colors, and signature details.\n",
                "2. BLOCKOUT -> REFINE: Build primary silhouette primitives first, export/render multi-view contact sheets (front, right, back, 3/4 iso) via facet_blender_run or facet_draw_2d.\n",
                "3. SEE WITH V + PIXELS: Always run facet_vision_inspect for exposure, NaN pixels, edge density, clipping pairs, non-manifold edges, or flipped normals. For videos/animations/gameplay clips, generate 3-5 FPS timestamped contact sheets via facet_video_sheet UNLESS the target AI supports native video input directly.\n",
                "4. ENGINE TARGETS: Blender, Godot 4, Unity, Unreal UE4/UE5 (zero-download facet_unreal), WebGPU/Canvas2D (.gwasm + facet-load.js <= 15KB gz).\n",
                "5. SELF-HEAL: If facet_compile returns diagnostics, apply the exact 'patch' field in one turn and re-verify.\n"
            );
            let local = "TIER [local/small LLM]: Use 1-file/1-block edits, run facetc check + facetc patch after every step, load only 1 reference file at a time, and prefer generators (facet_unreal, facet_shader, facet_tex_gen, facet_sfx_gen, facet_lift) over hand-written boilerplate.\n";
            let fast = "TIER [fast/lightweight AI]: Follow strict read -> edit -> run -> verify checkpoints (blockout -> verify -> PBR -> verify -> rig/physics -> verify -> audio -> audit). Never skip facet_vision_inspect or facet_perf_audit.\n";
            let frontier = "TIER [frontier/high-reasoning AI]: Own multi-file architecture, custom shaders, Blender bpy hard-surface sculpting, and procedural rigging freely while enforcing all Facet++ hard verification, zero-bloat, real-PBR, and honesty gates.\n";
            let swarm = "SWARM PROTOCOL: (1) Disjoint file ownership per worker; (2) Isolated branch/worktree for parallel writers; (3) Single-writer manifests/lockfiles (Cargo.toml, Cargo.lock, project.godot, *.uproject, *.tscn, SKILL.md, README.md); (4) Contract-first interfaces; (5) Worker-scoped temp dirs; (6) Serialize final cargo build (or per-worker CARGO_TARGET_DIR); (7) Re-check git diff/status before merge; (8) Honest handoffs (exact files, commands + exit codes, blockers, unverified items).\n";
            let txt = match tier.as_str() {
                "local" => format!("{}{}", core, local),
                "fast" => format!("{}{}", core, fast),
                "frontier" => format!("{}{}", core, frontier),
                "swarm" => format!("{}{}", core, swarm),
                _ => format!("{}{}{}{}{}", core, local, fast, frontier, swarm),
            };
            (false, txt)
        }
        "facet_compile" => {
            let (fname, src) = match load_source(args) {
                Ok(v) => v,
                Err(e) => return (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e))),
            };
            match compile_source(&fname, &src) {
                Ok(p) => (
                    false,
                    format!(
                        "{{\"ok\":true,\"module\":\"{}\",\"arenas\":{},\"ecs_tables\":{},\"meshes\":{},\"shaders\":{},\"caps\":{},\"stmts\":{}}}",
                        json_escape(&p.header.id), p.arenas.len(), p.ecs_tables.len(), p.meshes.len(), p.shaders.len(), p.caps, p.stmts.len()
                    ),
                ),
                Err(diags) => {
                    let list: Vec<String> = diags.iter().map(|d| d.to_json()).collect();
                    (true, format!("[{}]", list.join(",")))
                }
            }
        }
        "facet_draw_2d" => {
            let (fname, src) = match load_source(args) {
                Ok(v) => v,
                Err(e) => return (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e))),
            };
            let out_dir = args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| default_tmp_dir("facetpp_2d"));
            let stem_s = safe_stem(args.get("name").and_then(|v| v.as_str()).unwrap_or("drawing"), "drawing");
            let stem = stem_s.as_str();
            let _ = fs::create_dir_all(&out_dir);
            let prog = match compile_source(&fname, &src) {
                Ok(p) => p,
                Err(diags) => return (true, diags.iter().map(|d| d.to_json()).collect::<Vec<_>>().join("\n")),
            };
            let Some(svg) = emit_svg_from_program(&prog) else {
                return (true, "{\"ok\":false,\"err\":\"no 2D cv canvas opcode in source\"}".into());
            };
            let p_svg = out_dir.join(format!("{}.svg", stem));
            let p_png = out_dir.join(format!("{}.png", stem));
            if let Err(e) = fs::write(&p_svg, svg) {
                return (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string())));
            }
            let out_arg = format!("--export-filename={}", p_png.display());
            let png_ok = Command::new("inkscape")
                .args([p_svg.as_os_str(), std::ffi::OsStr::new("--export-type=png"), std::ffi::OsStr::new(&out_arg)])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            let v_json = if png_ok {
                inspect_any_image(&p_png).unwrap_or_else(|e| format!("{{\"err\":\"{}\"}}", json_escape(&e)))
            } else {
                "null".into()
            };
            (
                false,
                format!(
                    "{{\"ok\":true,\"svg\":\"{}\",\"png\":\"{}\",\"png_rendered\":{},\"vision\":{}}}",
                    json_escape(&p_svg.display().to_string()),
                    if png_ok { json_escape(&p_png.display().to_string()) } else { "".into() },
                    png_ok,
                    v_json
                ),
            )
        }
        "facet_export_3d" => {
            let (fname, src) = match load_source(args) {
                Ok(v) => v,
                Err(e) => return (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e))),
            };
            let out_dir = args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| default_tmp_dir("facetpp_3d"));
            let stem_s = safe_stem(args.get("name").and_then(|v| v.as_str()).unwrap_or("model"), "model");
            let stem = stem_s.as_str();
            let engine = args.get("engine").and_then(|v| v.as_str()).unwrap_or("all");
            let _ = fs::create_dir_all(&out_dir);
            let prog = match compile_source(&fname, &src) {
                Ok(p) => p,
                Err(diags) => return (true, diags.iter().map(|d| d.to_json()).collect::<Vec<_>>().join("\n")),
            };
            let decl = prog.meshes.first().cloned().unwrap_or(facet_core::ast::MeshDecl {
                id: 0, kind: 10, arena_id: 0, p0: 16, p1: 12, p2: 1,
            });
            let mesh = make_procedural_mesh(&decl);
            let rep = analyze_mesh(&mesh, None);
            let p_obj = out_dir.join(format!("{}.obj", stem));
            let p_gltf = out_dir.join(format!("{}.gltf", stem));
            let _ = fs::write(&p_obj, mesh_to_obj(&mesh));
            let _ = fs::write(&p_gltf, mesh_to_gltf(&mesh, stem));
            if engine == "blender" || engine == "all" {
                let _ = fs::write(
                    out_dir.join(format!("{}_blender.py", stem)),
                    emit_blender_script(&p_gltf.display().to_string(), &out_dir.display().to_string(), stem),
                );
            }
            if engine == "godot" || engine == "all" {
                let gd = out_dir.join(format!("{}_godot", stem));
                let _ = fs::create_dir_all(&gd);
                let (proj, tscn, script) = emit_godot_files(stem);
                let _ = fs::write(gd.join("project.godot"), proj);
                let _ = fs::write(gd.join("main.tscn"), tscn);
                let _ = fs::write(gd.join("main.gd"), script);
                let _ = fs::copy(&p_gltf, gd.join(format!("{}.gltf", stem)));
            }
            if engine == "unity" || engine == "all" {
                let _ = fs::write(out_dir.join(format!("{}Controller.cs", stem)), emit_unity_script(stem, &format!("{}.gltf", stem)));
            }
            if engine == "unreal" || engine == "all" {
                let _ = fs::write(out_dir.join(format!("{}_unreal.py", stem)), emit_unreal_script(stem, &p_gltf.display().to_string()));
            }
            (
                false,
                format!(
                    "{{\"ok\":true,\"obj\":\"{}\",\"gltf\":\"{}\",\"out_dir\":\"{}\",\"mesh\":{}}}",
                    json_escape(&p_obj.display().to_string()),
                    json_escape(&p_gltf.display().to_string()),
                    json_escape(&out_dir.display().to_string()),
                    rep.to_json()
                ),
            )
        }
        "facet_blender_run" => {
            let out_dir = args
                .get("out_dir")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| default_tmp_dir("facetpp_blender"));
            let _ = fs::create_dir_all(&out_dir);
            let name_s = safe_stem(args.get("name").and_then(|v| v.as_str()).unwrap_or("scene"), "scene");
            let name = name_s.as_str();
            let render_views = args.get("render_views").and_then(|v| v.as_bool()).unwrap_or(true);
            let script_path = if let Some(sp) = args.get("script_path").and_then(|v| v.as_str()) {
                PathBuf::from(sp)
            } else if let Some(bpy) = args.get("bpy_code").and_then(|v| v.as_str()) {
                let p = out_dir.join(format!("{}_run.py", name));
                let mut code = bpy.to_string();
                if render_views && !code.contains("GEM_BLENDER_DONE") {
                    let out_dir_q = py_quote(&out_dir.display().to_string());
                    let name_q = py_quote(name);
                    code.push_str(&format!(
                        "\n# Auto multi-view inspection appended by facet-mcp\nimport mathutils, os\n_objs = [o for o in bpy.context.scene.objects if o.type == 'MESH']\nif _objs:\n    _mn = mathutils.Vector((1e9,1e9,1e9)); _mx = mathutils.Vector((-1e9,-1e9,-1e9))\n    for _o in _objs:\n        for _c in _o.bound_box:\n            _wc = _o.matrix_world @ mathutils.Vector(_c)\n            _mn.x=min(_mn.x,_wc.x); _mn.y=min(_mn.y,_wc.y); _mn.z=min(_mn.z,_wc.z)\n            _mx.x=max(_mx.x,_wc.x); _mx.y=max(_mx.y,_wc.y); _mx.z=max(_mx.z,_wc.z)\n    _ctr = (_mn+_mx)*0.5; _rad = max((_mx-_mn).length*0.5, 0.5)\n    _sc = bpy.context.scene\n    _sc.render.engine = 'BLENDER_WORKBENCH'; _sc.render.resolution_x = 320; _sc.render.resolution_y = 240\n    _sc.render.image_settings.file_format = 'PNG'\n    _cd = bpy.data.cameras.new('GemMcpCam'); _cam = bpy.data.objects.new('GemMcpCam', _cd)\n    _sc.collection.objects.link(_cam); _sc.camera = _cam\n    _od = {out_dir_q}; _nm = {name_q}\n    for _tag, _off in [('front',(0,-_rad*3,_rad*0.25)),('right',(_rad*3,0,_rad*0.25)),('back',(0,_rad*3,_rad*0.25)),('iso',(_rad*2.2,-_rad*2.4,_rad*1.6))]:\n        _cam.location = _ctr + mathutils.Vector(_off)\n        _cam.rotation_euler = (_ctr - _cam.location).to_track_quat('-Z','Y').to_euler()\n        _sc.render.filepath = os.path.join(_od, f'{{_nm}}_{{_tag}}.png')\n        bpy.ops.render.render(write_still=True)\n    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(_od, f'{{_nm}}.blend'))\n    bpy.ops.export_scene.gltf(filepath=os.path.join(_od, f'{{_nm}}.glb'), export_format='GLB')\n    print('GEM_BLENDER_DONE')\n"
                    ));
                }
                if let Err(e) = fs::write(&p, code) {
                    return (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string())));
                }
                p
            } else {
                return (true, "{\"ok\":false,\"err\":\"provide 'bpy_code' or 'script_path'\"}".into());
            };
            let out = match Command::new("blender")
                .args(["--background", "--python", script_path.to_str().unwrap_or("")])
                .output()
            {
                Ok(o) => o,
                Err(e) => return (true, format!("{{\"ok\":false,\"err\":\"blender launch failed: {}\"}}", json_escape(&e.to_string()))),
            };
            let mut views = Vec::new();
            for tag in ["front", "right", "back", "iso"] {
                let vp = out_dir.join(format!("{}_{}.png", name, tag));
                if vp.exists() {
                    let vj = inspect_any_image(&vp).unwrap_or_else(|_| "null".into());
                    views.push(format!("{{\"view\":\"{}\",\"png\":\"{}\",\"vision\":{}}}", tag, json_escape(&vp.display().to_string()), vj));
                }
            }
            let stdout_tail: String = String::from_utf8_lossy(&out.stdout)
                .lines()
                .rev()
                .take(8)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            (
                !out.status.success(),
                format!(
                    "{{\"ok\":{},\"out_dir\":\"{}\",\"blend\":\"{}\",\"glb\":\"{}\",\"views\":[{}],\"log_tail\":\"{}\"}}",
                    out.status.success(),
                    json_escape(&out_dir.display().to_string()),
                    json_escape(&out_dir.join(format!("{}.blend", name)).display().to_string()),
                    json_escape(&out_dir.join(format!("{}.glb", name)).display().to_string()),
                    views.join(","),
                    json_escape(&stdout_tail)
                ),
            )
        }
        "facet_vision_inspect" => {
            let Some(path_s) = args.get("path").and_then(|v| v.as_str()) else {
                return (true, "{\"ok\":false,\"err\":\"missing 'path'\"}".into());
            };
            let p = Path::new(path_s);
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            match ext.as_str() {
                "obj" => match MeshData::load_obj(0, p) {
                    Ok(m) => (false, analyze_mesh(&m, None).to_json()),
                    Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e))),
                },
                "fpp" | "gpp" => match fs::read_to_string(p).and_then(|s| Ok(compile_source(path_s, &s))) {
                    Ok(Ok(prog)) => {
                        let frames = args.get("frames").and_then(|v| v.as_i64()).unwrap_or(12).max(1) as usize;
                        let res = run_headless(&prog, 42, frames);
                        (false, res.manifest_json)
                    }
                    _ => (true, "{\"ok\":false,\"err\":\"failed to compile gpp\"}".into()),
                },
                "png" | "ppm" | "jpg" | "jpeg" | "webp" => match inspect_any_image(p) {
                    Ok(j) => (false, j),
                    Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e))),
                },
                _ => (true, format!("{{\"ok\":false,\"err\":\"unsupported ext {}\"}}", json_escape(&ext))),
            }
        }
        "facet_doctor" => match run_py_tool("facet_doctor.py", &[]) {
            Ok(o) => (!o.status.success(), cmd_output_text(&o)),
            Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
        },
        "facet_clock_tune" => {
            let sub = args.get("cmd").and_then(|v| v.as_str()).unwrap_or("audit");
            if !matches!(sub, "status" | "audit" | "profiles" | "apply") {
                return (true, "{\"ok\":false,\"err\":\"cmd must be status|audit|profiles|apply\"}".into());
            }
            let mut argv = vec![sub];
            let prof_s;
            if sub == "apply" {
                prof_s = args.get("profile").and_then(|v| v.as_str()).unwrap_or("ac_performance").to_string();
                if prof_s.starts_with('-') {
                    return (true, "{\"ok\":false,\"err\":\"invalid profile\"}".into());
                }
                argv.push(&prof_s);
                argv.push("--dry-run");
            }
            match run_py_tool("facet_clock_tune.py", &argv) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_game_opt" => {
            let sub = args.get("cmd").and_then(|v| v.as_str()).unwrap_or("sysinfo");
            if sub.is_empty() || sub.starts_with('-') {
                return (true, "{\"ok\":false,\"err\":\"invalid subcommand\"}".into());
            }
            let mut argv = vec![sub];
            if let Some(target) = args.get("target").and_then(|v| v.as_str()) {
                argv.push(target);
            }
            if sub == "launch-opts" {
                if let Some(g) = args.get("game").and_then(|v| v.as_str()) {
                    argv.push("--game");
                    argv.push(g);
                }
            }
            match run_py_tool("facet_game_opt.py", &argv) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_shader" => {
            let tmp_out = default_tmp_dir("facetpp_shaders").display().to_string();
            let argv_owned: Vec<String> = if let Some(preset) = args.get("preset").and_then(|v| v.as_str()) {
                let engine = args.get("engine").and_then(|v| v.as_str()).unwrap_or("all");
                if preset.starts_with('-') || engine.starts_with('-') {
                    return (true, "{\"ok\":false,\"err\":\"invalid preset or engine\"}".into());
                }
                let out_dir = args.get("out_dir").and_then(|v| v.as_str()).unwrap_or(&tmp_out);
                vec!["gen".into(), preset.into(), "--engine".into(), engine.into(), "-o".into(), out_dir.into()]
            } else {
                vec!["list".into()]
            };
            let argv: Vec<&str> = argv_owned.iter().map(|s| s.as_str()).collect();
            match run_py_tool("facet_shader_gen.py", &argv) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_tex_gen" => {
            let tmp_out = default_tmp_dir("facetpp_textures").display().to_string();
            let mut argv_owned: Vec<String> = if let Some(preset) = args.get("preset").and_then(|v| v.as_str()) {
                let name = args.get("name").and_then(|v| v.as_str()).unwrap_or(preset);
                let out_dir = args.get("out_dir").and_then(|v| v.as_str()).unwrap_or(&tmp_out);
                let size = args.get("size").and_then(|v| v.as_i64()).unwrap_or(256).clamp(64, 2048).to_string();
                vec!["--preset".into(), preset.into(), "--name".into(), name.into(), "--size".into(), size, "-o".into(), out_dir.into()]
            } else {
                vec!["--list".into()]
            };
            if let Some(col) = args.get("color").and_then(|v| v.as_str()) {
                if args.get("preset").is_some() {
                    argv_owned.push("--color".into());
                    argv_owned.push(col.into());
                }
            }
            let argv: Vec<&str> = argv_owned.iter().map(|s| s.as_str()).collect();
            match run_py_tool("facet_tex_gen.py", &argv) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_perf_audit" => {
            let Some(proj) = args.get("project_dir").and_then(|v| v.as_str()) else {
                return (true, "{\"ok\":false,\"err\":\"missing 'project_dir'\"}".into());
            };
            match run_py_tool("facet_perf_audit.py", &[proj]) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_unreal" => {
            let sub = args.get("cmd").and_then(|v| v.as_str()).unwrap_or("cvars");
            let ue = args.get("ue").and_then(|v| v.as_str()).unwrap_or("5");
            let profile = args.get("profile").and_then(|v| v.as_str()).unwrap_or("zero-bloat");
            let mut argv_owned: Vec<String> = vec![sub.into()];
            match sub {
                "scaffold" => {
                    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("FacetProject");
                    let tmp_out = default_tmp_dir("facetpp_unreal").display().to_string();
                    let out_dir = args.get("out_dir").and_then(|v| v.as_str()).unwrap_or(&tmp_out);
                    argv_owned.extend([name.into(), "-o".into(), out_dir.into(), "--ue".into(), ue.into(), "--profile".into(), profile.into()]);
                    if let Some(ev) = args.get("engine_ver").and_then(|v| v.as_str()) {
                        if !ev.is_empty() {
                            argv_owned.extend(["--engine-ver".into(), ev.into()]);
                        }
                    }
                }
                "cvars" => {
                    argv_owned.extend(["--ue".into(), ue.into(), "--profile".into(), profile.into()]);
                }
                "audit" => {
                    let proj = args.get("project_dir").and_then(|v| v.as_str()).unwrap_or(".");
                    argv_owned.push(proj.into());
                }
                "shader" => {
                    let preset = args.get("preset").and_then(|v| v.as_str()).unwrap_or("outline_toon");
                    let tmp_out = default_tmp_dir("facetpp_ue_shaders").display().to_string();
                    let out_dir = args.get("out_dir").and_then(|v| v.as_str()).unwrap_or(&tmp_out);
                    argv_owned.extend([preset.into(), "-o".into(), out_dir.into()]);
                }
                _ => return (true, "{\"ok\":false,\"err\":\"cmd must be scaffold|cvars|audit|shader\"}".into()),
            }
            let argv: Vec<&str> = argv_owned.iter().map(|s| s.as_str()).collect();
            match run_py_tool("facet_unreal.py", &argv) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_sfx_gen" => {
            let pack = args.get("pack").and_then(|v| v.as_str()).unwrap_or("all");
            if pack.starts_with('-') {
                return (true, "{\"ok\":false,\"err\":\"invalid pack\"}".into());
            }
            let tmp_out = default_tmp_dir("facetpp_sfx").display().to_string();
            let out_dir = args.get("out_dir").and_then(|v| v.as_str()).unwrap_or(&tmp_out);
            match run_py_tool("facet_sfx_gen.py", &["--pack", pack, "-o", out_dir]) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_lift" => {
            let Some(path_s) = args.get("path").and_then(|v| v.as_str()) else {
                return (true, "{\"ok\":false,\"err\":\"missing 'path'\"}".into());
            };
            let out_default = default_tmp_dir("facetpp_lifted.fpp").display().to_string();
            let out_s = args.get("out_path").and_then(|v| v.as_str()).unwrap_or(&out_default);
            let bin = facetpp_home().join("bin").join(if cfg!(windows) { "facet-lift.exe" } else { "facet-lift" });
            let cmd = Command::new(&bin)
                .args([path_s, "-o", out_s])
                .output()
                .or_else(|_| Command::new("facet-lift").args([path_s, "-o", out_s]).output());
            match cmd {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        "facet_video_sheet" => {
            let Some(inp) = args.get("input").and_then(|v| v.as_str()) else {
                return (true, "{\"ok\":false,\"err\":\"missing 'input'\"}".into());
            };
            let tmp_out = default_tmp_dir("facetpp_video_sheets").display().to_string();
            let out_dir = args.get("out_dir").and_then(|v| v.as_str()).unwrap_or(&tmp_out);
            let fps = args.get("fps").and_then(|v| v.as_i64()).unwrap_or(4).clamp(3, 5).to_string();
            let cols = args.get("cols").and_then(|v| v.as_i64()).unwrap_or(4).clamp(1, 8).to_string();
            let rows = args.get("rows").and_then(|v| v.as_i64()).unwrap_or(4).clamp(1, 8).to_string();
            let tile_w = args.get("tile_w").and_then(|v| v.as_i64()).unwrap_or(320).clamp(64, 1024).to_string();
            let mut argv_owned: Vec<String> = vec![inp.into(), "-o".into(), out_dir.into(), "--fps".into(), fps, "--cols".into(), cols, "--rows".into(), rows, "--tile-w".into(), tile_w];
            if args.get("vision").and_then(|v| v.as_bool()).unwrap_or(false) {
                argv_owned.push("--vision".into());
            }
            let argv: Vec<&str> = argv_owned.iter().map(|s| s.as_str()).collect();
            match run_py_tool("facet_video_sheet.py", &argv) {
                Ok(o) => (!o.status.success(), cmd_output_text(&o)),
                Err(e) => (true, format!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()))),
            }
        }
        other => (true, format!("{{\"ok\":false,\"err\":\"unknown tool {}\"}}", json_escape(other))),
    }
}

fn tools_list_json() -> &'static str {
    concat!(
        "{\"tools\":[",
        "{\"name\":\"facet_capabilities\",\"description\":\"Check installed DCCs and game engines (Blender, Godot, Inkscape, ImageMagick, ffmpeg, GCC, G++, Unity).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{}}},",
        "{\"name\":\"facet_design_guide\",\"description\":\"Return Facet++ engineering discipline, model-tier guidance (local/fast/frontier), and collision-free swarm coordination rules.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"tier\":{\"type\":\"string\",\"enum\":[\"all\",\"local\",\"fast\",\"frontier\",\"swarm\"]}}}},",
        "{\"name\":\"facet_compile\",\"description\":\"Compile and validate Facet++ (.fpp/.gpp) source, returning compact JSON status or deterministic self-repair patches.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"source\":{\"type\":\"string\"},\"path\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_draw_2d\",\"description\":\"Compile Facet++ 2D vector drawing opcodes (cv, el, rc, ln, bz, pg, ar, tx, lg) into SVG + Inkscape PNG + facet-vision visual inspection report.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"source\":{\"type\":\"string\"},\"path\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"out_dir\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_export_3d\",\"description\":\"Export Facet++ procedural 3D meshes to OBJ + glTF 2.0 + Blender/Godot/Unity/Unreal bridge scripts with topology check.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"source\":{\"type\":\"string\"},\"path\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"engine\":{\"type\":\"string\"},\"out_dir\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_blender_run\",\"description\":\"Execute a Blender bpy script headlessly, auto-render 4-angle Workbench contact views (front/right/back/iso), inspect each PNG via facet-vision, and export .blend + .glb.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"bpy_code\":{\"type\":\"string\"},\"script_path\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"out_dir\":{\"type\":\"string\"},\"render_views\":{\"type\":\"boolean\"}}}},",
        "{\"name\":\"facet_vision_inspect\",\"description\":\"Inspect any image (PNG/PPM/JPG/JPEG/WebP/BMP/TGA, incl. 16-bit P6 PPM), 3D mesh (OBJ), or Facet++ scene (.fpp/.gpp) and return compact V metrics so the AI can see defects in milliseconds.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"},\"frames\":{\"type\":\"integer\"}},\"required\":[\"path\"]}},",
        "{\"name\":\"facet_doctor\",\"description\":\"Run cross-platform health check on Facet++ v0.1.0 toolchain, DCCs, Python libs, and installed AI skills.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{}}},",
        "{\"name\":\"facet_clock_tune\",\"description\":\"Cross-platform CPU & GPU AC-vs-Battery power status, audit, profiles, or dry-run apply (Linux sysfs/RAPL, macOS pmset, Windows powercfg, BSD sysctl).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"cmd\":{\"type\":\"string\"},\"profile\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_game_opt\",\"description\":\"Cross-platform game optimizer & bug triager (sysinfo, gamemode, find-configs, shader-cache, thermals, launch-opts, config, log, csv, mods).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"cmd\":{\"type\":\"string\"},\"target\":{\"type\":\"string\"},\"game\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_shader\",\"description\":\"List or generate zero-bloat Godot 4 (.gdshader), Unity (.shader), Unreal UE4/UE5 (.usf HLSL), and WebGPU (.wgsl) shaders.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"preset\":{\"type\":\"string\"},\"engine\":{\"type\":\"string\"},\"out_dir\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_tex_gen\",\"description\":\"List or generate 16 real tileable PBR texture sets (albedo/rough/normal/orm + 4-up sheet + seamless score).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"preset\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"color\":{\"type\":\"string\"},\"size\":{\"type\":\"integer\"},\"out_dir\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_perf_audit\",\"description\":\"Static bloat, shader, VRAM, Tick()/Update(), and physics audit for Godot 4, Unity, Unreal Engine 4, and Unreal Engine 5 projects.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"project_dir\":{\"type\":\"string\"}},\"required\":[\"project_dir\"]}},",
        "{\"name\":\"facet_unreal\",\"description\":\"Zero-download Unreal Engine 4 & 5 helper: scaffold (.uproject/INI/C++/USF), cvars, audit, or HLSL shader snippet (no UE install required).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"cmd\":{\"type\":\"string\",\"enum\":[\"scaffold\",\"cvars\",\"audit\",\"shader\"]},\"name\":{\"type\":\"string\"},\"ue\":{\"type\":\"string\",\"enum\":[\"4\",\"5\"]},\"engine_ver\":{\"type\":\"string\"},\"profile\":{\"type\":\"string\",\"enum\":[\"zero-bloat\",\"balanced\",\"high\"]},\"project_dir\":{\"type\":\"string\"},\"preset\":{\"type\":\"string\"},\"out_dir\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_sfx_gen\",\"description\":\"Generate 48 kHz 16-bit stereo WAV procedural SFX packs (zombies, ui, souls, charging, retro, all).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"pack\":{\"type\":\"string\"},\"out_dir\":{\"type\":\"string\"}}}},",
        "{\"name\":\"facet_lift\",\"description\":\"Transpile JS/Three.js, Python, GDScript, .tscn, C#, Unreal C++ (.cpp/.h), Rust Bevy/wgpu, WGSL/GLSL/HLSL/USF shaders, or Blender bpy snippets into canonical Facet++ (.fpp/.gpp).\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"},\"out_path\":{\"type\":\"string\"}},\"required\":[\"path\"]}},",
        "{\"name\":\"facet_video_sheet\",\"description\":\"Generate 3-5 FPS timestamped contact sheets (spreadsheets) from a video or frame directory for non-native-video AI inspection; set vision=true to attach facet-vision stats. Skip only when the AI can watch video directly.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"input\":{\"type\":\"string\"},\"out_dir\":{\"type\":\"string\"},\"fps\":{\"type\":\"integer\"},\"cols\":{\"type\":\"integer\"},\"rows\":{\"type\":\"integer\"},\"tile_w\":{\"type\":\"integer\"},\"vision\":{\"type\":\"boolean\"}},\"required\":[\"input\"]}}",
        "]}"
    )
}

fn id_json(v: Option<&JVal>) -> String {
    match v {
        Some(JVal::Num(n)) => format!("{}", *n as i64),
        Some(JVal::Str(s)) => format!("\"{}\"", json_escape(s)),
        _ => "null".into(),
    }
}

fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let t = line.trim();
        if t.is_empty() { continue; }
        let mut jp = JParser { b: t.as_bytes(), p: 0, depth: 0 };
        let Some(req) = jp.parse() else { continue };
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let id = req.get("id");
        if id.is_none() {
            // JSON-RPC notification (e.g., notifications/initialized) — no reply per spec
            continue;
        }
        let id_s = id_json(id);
        let reply = match method {
            "initialize" => format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"facetpp-mcp\",\"version\":\"0.1.0\"}}}}}}",
                id_s
            ),
            "ping" => format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{}}}}", id_s),
            "tools/list" => format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}", id_s, tools_list_json()),
            "tools/call" => {
                let params = req.get("params");
                let tname = params.and_then(|p| p.get("name")).and_then(|v| v.as_str()).unwrap_or("");
                let targs = params.and_then(|p| p.get("arguments")).cloned().unwrap_or(JVal::Obj(vec![]));
                let (is_err, text) = handle_tool_call(tname, &targs);
                format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\"isError\":{}}}}}",
                    id_s,
                    json_escape(&text),
                    is_err
                )
            }
            other => format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":\"method not found: {}\"}}}}",
                id_s,
                json_escape(other)
            ),
        };
        let _ = writeln!(stdout, "{}", reply);
        let _ = stdout.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_jparser_utf8_and_surrogate_pair() {
        let raw = r#"{"msg":"café — 90°C \uD83D\uDE80"}"#;
        let val = JParser { b: raw.as_bytes(), p: 0, depth: 0 }.parse().unwrap();
        assert_eq!(val.get("msg").and_then(|v| v.as_str()), Some("café — 90°C 🚀"));
    }

    #[test]
    fn test_safe_stem_py_quote_and_depth_limit() {
        assert_eq!(safe_stem("../../pwn", "scene"), "scene");
        assert_eq!(safe_stem("hero's v1", "scene"), "hero_s_v1");
        assert_eq!(py_quote("C:\\tmp\\a'\"\\"), "\"C:\\\\tmp\\\\a'\\\"\\\\\"");
        let deep = "[".repeat(80) + &"]".repeat(80);
        assert!(JParser { b: deep.as_bytes(), p: 0, depth: 0 }.parse().is_none());
    }
}
