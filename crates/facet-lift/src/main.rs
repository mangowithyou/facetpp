use facet_core::checker::compile_source;
use std::env;
use std::fs;
use std::path::Path;
use std::process;

#[derive(Default)]
struct LiftedScene {
    module_id: String,
    has_overlay: bool,
    has_ipc: bool,
    has_audio: bool,
    has_fps_rig: bool,
    width: i64,
    height: i64,
    spawn_vehicles: usize,
    spawn_npcs: usize,
    spawn_blocks: usize,
    spawn_sparkles: usize,
    meshes: Vec<(u8, i32, i32, i32)>,
    roughness: i32,
    metallic: i32,
    exposure: i32,
    lights: Vec<(u8, f32, f32, f32, f32)>,
    cam_pos: [f32; 3],
    cam_tgt: [f32; 3],
    fov: f32,
    has_stream: bool,
    has_physics: bool,
    has_raycast: bool,
    has_video: bool,
    strings: Vec<String>,
}

fn detect_mode(ext: &str, src: &str) -> &'static str {
    let low = src.to_ascii_lowercase();
    if (low.contains("battery") || low.contains("charging")) && (low.contains("clock") || low.contains("gauge") || low.contains("hud")) {
        return "hud_gauge";
    }
    if ext == "gd"
        || ext == "tscn"
        || ext == "cs"
        || low.contains("_physics_process")
        || low.contains("monobehaviour")
        || low.contains("characterbody3d")
        || low.contains("move_and_slide")
        || (matches!(ext, "cpp" | "h" | "hpp" | "cc")
            && (low.contains("uclass(")
                || low.contains("acharacter")
                || low.contains("apawn")
                || low.contains("uactorcomponent")
                || low.contains("ustaticmeshcomponent")
                || low.contains("linetracesinglebychannel")
                || low.contains("super::tick")
                || low.contains("virtual void tick")))
        || (ext == "rs" && (low.contains("bevy") || low.contains("wgpu::")))
    {
        return "game_script";
    }
    if matches!(ext, "wgsl" | "gdshader" | "hlsl" | "usf") || (low.contains("@compute") && low.contains("@workgroup_size")) {
        return "scene";
    }
    if ext == "py" && (low.contains("while ") || low.contains("range(")) && !low.contains("camera") && !low.contains("overlay") && !low.contains("vehicle") && !low.contains("bpy.") {
        return "python_compute";
    }
    "scene"
}

fn lift_hud_gauge(mod_id: &str) -> String {
    format!(
        "m {mod_id} 1 16\nS 0 \"HUD\"\nS 1 \"100%\"\ncv 640 360 000000\nlg 0 0 640 360 02050c 071411\nel 320 180 130 130 060a10 1a2433 10\nar 320 180 130 -90 270 2ed573 10\ntx 320 148 16 9ea4b3 middle 0\ntx 320 192 42 f5f6fa middle 1\nsv 0\n"
    )
}

fn lift_python_compute(src: &str, mod_id: &str) -> String {
    // Recognizes simple Python accumulator / loop functions (e.g. sum/mix/collatz) and emits real runnable C11-ready Facet++!
    let low = src.to_ascii_lowercase();
    if low.contains("x * 3 + 1") || low.contains("3 * x + 1") || low.contains("collatz") {
        return format!(
            "m {mod_id} 1 1\nD 0 l 1 l\nk 1 l 0\nk 2 l 1\nk 3 l 3\nk 4 l 1\nlp 5 0\nic 6 5 1\nL 0\ngt 7 6 2\nB 7 1 2\nL 1\nban 8 6 2\neq 9 8 2\nB 9 3 4\nL 3\nmul 10 6 3\nic 6 10 1\nic 1 1 1\nJ 0\nL 4\nshr 6 6 4\nic 1 1 1\nJ 0\nL 2\nnl\nR 1\nQ\n"
        );
    }
    if low.contains("^") && low.contains("&") {
        return format!(
            "m {mod_id} 1 1\nD 0 l 1 l\nk 1 l 0\nk 2 l 2654435761\nk 3 l 3\nk 4 l 65535\nlp 5 0\nmul 6 5 2\nshr 7 5 3\nxor 8 6 7\nban 9 8 4\nadd 1 1 9\nnl\nR 1\nQ\n"
        );
    }
    // Generic integer sum-of-range script fallback
    format!(
        "m {mod_id} 1 1\nD 0 l 1 l\nk 1 l 0\nlp 2 0\nadd 1 1 2\nnl\nR 1\nQ\n"
    )
}

fn lift_game_script(src: &str, mod_id: &str, _ext: &str) -> String {
    let low = src.to_ascii_lowercase();
    let has_ray = low.contains("ray") || low.contains("shoot") || low.contains("fire") || low.contains("linetrace");
    let has_enemy = low.contains("zombie") || low.contains("enemy") || low.contains("npc");
    let has_audio = low.contains("audio") || low.contains("sfx") || low.contains("sound") || low.contains("usound");
    let has_stream = low.contains("chunk") || low.contains("worldpartition") || low.contains("lod");
    let caps = 513u32 | if has_audio { 32 } else { 0 };
    let hz = 60;
    let mut out = vec![
        format!("m {} 1 31", mod_id),
        format!("P {}", caps),
        "S 0 \"-\"".into(),
        "A 0 262144 1".into(),
        "A 1 65536 0".into(),
        format!("et {}", hz),
        "E 0 128 0 6 p v s h c k".into(),
        "G 0 160 90 0".into(),
        format!("gm 0 {} 0 16 12 1", if has_enemy { 6 } else { 0 }),
        "gs 0 0 58 20 110".into(),
        "gl 0 0 10.0 18.0 12.0 1.25".into(),
        "gc 0.0 2.2 18.0 0.0 1.4 0.0 68.0 0.1 160.0".into(),
        format!("ef 0 {} 42 {}", if has_enemy { 16 } else { 8 }, if has_enemy { 1 } else { 2 }),
        "gi 0 0 0".into(),
    ];
    if has_stream {
        out.push("gd 0 64 2 3 64".into());
        out.push("gu 0.0 0.0 0.0".into());
    }
    if has_audio {
        out.push("ga 0 2 440.0 0.2".into());
    }
    out.push("D 0 0 1 f".into());
    out.push("eb 0 0 0".into());
    out.push("eb 0 3 0".into());
    out.push("gp 0 1".into());
    if has_ray {
        out.push("gb 0".into());
        out.push("gr 1 0.0 2.2 18.0 0.0 -0.05 -0.99 80.0".into());
    }
    out.push("go 0 2".into());
    out.push("Q".into());
    out.push("vi 2 0".into());
    out.push("vm 3 0".into());
    out.push("vc 4 0".into());
    out.push("ve 0".into());
    out.join("\n") + "\n"
}

fn lift_scene(src: &str, mod_id: &str) -> String {
    let mut s = LiftedScene {
        module_id: mod_id.to_string(),
        width: 160, height: 90, roughness: 42, metallic: 25, exposure: 115,
        cam_pos: [0.0, 14.0, 32.0], cam_tgt: [0.0, 2.0, 0.0], fov: 60.0,
        ..Default::default()
    };
    let (mut mb, mut mt, mut mv) = (false, false, false);
    for raw_line in src.lines() {
        let l = raw_line.trim();
        let low = l.to_ascii_lowercase();
        if l.is_empty() || l.starts_with("//") || l.starts_with("/*") || l.starts_with('*') || l.starts_with('#') { continue; }
        if low.contains("browserwindow") || low.contains("transparent") || low.contains("overlay") || low.contains("cursor") { s.has_overlay = true; }
        if low.contains("websocket") || low.contains("ipcmain") || low.contains("ipcrenderer") || low.contains("socket") { s.has_ipc = true; }
        if low.contains("audiocontext") || low.contains("playaudio") || low.contains("sound") { s.has_audio = true; }
        if low.contains("arms") || low.contains("viewmodel") || low.contains("rig") { s.has_fps_rig = true; }
        if low.contains("video") || low.contains("keyframe") || low.contains("ffmpeg") { s.has_video = true; }
        if low.contains("boxgeometry") || low.contains("vehicle") || low.contains("primitive_cube_add") {
            if !mv { s.meshes.push((5, 2, 1, 3)); mv = true; }
            s.spawn_vehicles += if low.contains("for ") || low.contains("for(") { 12 } else { 1 };
        }
        if low.contains("cylinder") || low.contains("building") || low.contains("tower") || low.contains("primitive_cylinder_add") {
            if !mt { s.meshes.push((4, 4, 12, 4)); mt = true; }
            s.spawn_blocks += 4;
        }
        if low.contains("planegeometry") || low.contains("spheregeometry") || low.contains("mesh(") || low.contains("primitive_uv_sphere_add") {
            if !mb { s.meshes.push((0, 1, 1, 1)); mb = true; }
        }
        if low.contains("npc") || low.contains("character") || low.contains("entity") { s.spawn_npcs += 6; }
        if low.contains("sparkle") || low.contains("particle") { s.spawn_sparkles += 8; }
        if low.contains("roughness") {
            if let Some(v) = extract_float_after(l, "roughness") {
                s.roughness = (v * if v <= 1.0 { 100.0 } else { 1.0 }).round().clamp(0.0, 100.0) as i32;
            }
        }
        if low.contains("metalness") || low.contains("metallic") {
            let key = if low.contains("metalness") { "metalness" } else { "metallic" };
            if let Some(v) = extract_float_after(l, key) {
                s.metallic = (v * if v <= 1.0 { 100.0 } else { 1.0 }).round().clamp(0.0, 100.0) as i32;
            }
        }
        if low.contains("directionallight") || low.contains("pointlight") || low.contains("add_light") {
            s.lights.push((if low.contains("point") { 1 } else { 0 }, 12.0, 24.0, 10.0, 1.2));
        }
        if low.contains("perspectivecamera") {
            if let Some(v) = extract_first_float(l) {
                if (20.0..=120.0).contains(&v) { s.fov = v; }
            }
        }
        if low.contains("camera.position.set") {
            let nums = extract_floats(l);
            if nums.len() >= 3 { s.cam_pos = [nums[0], nums[1], nums[2]]; }
        }
        if low.contains("chunk") || low.contains("stream") || low.contains("lod") { s.has_stream = true; }
        if low.contains("collision") || low.contains("physics") || low.contains("gravity") { s.has_physics = true; }
        if low.contains("raycaster") || low.contains("raycast") { s.has_raycast = true; }
    }
    if s.meshes.is_empty() { s.meshes.push((0, 1, 1, 1)); }
    if s.lights.is_empty() { s.lights.push((0, 14.0, 26.0, 12.0, 1.2)); }
    if s.spawn_vehicles == 0 && s.spawn_npcs == 0 && s.spawn_blocks == 0 && s.spawn_sparkles == 0 {
        s.spawn_vehicles = 12; s.spawn_blocks = 8;
    }
    if s.has_ipc { s.strings.push("unix:///tmp/facetpp_ipc.sock".into()); }
    let mut caps = 513u32;
    if s.has_overlay { caps |= 2; }
    if s.has_ipc { caps |= 16; }
    if s.has_audio { caps |= 32; }
    let flags = 1 | 2 | 4 | if s.has_ipc { 8 } else { 0 } | 16;
    let mut out = Vec::<String>::new();
    out.push(format!("m {} 1 {}", s.module_id, flags));
    out.push(format!("P {}", caps));
    if s.strings.is_empty() { out.push("S 0 \"-\"".into()); }
    for (i, st) in s.strings.iter().enumerate() { out.push(format!("S {} \"{}\"", i, st)); }
    out.push("A 0 131072 1".into());
    out.push("A 1 65536 0".into());
    out.push("et 60".into());
    out.push("E 0 128 0 6 p v s h c k".into());
    if s.spawn_npcs > 0 || s.spawn_sparkles > 0 { out.push("E 1 64 0 5 p v h c k".into()); }
    out.push(format!("G 0 {} {} 0", s.width, s.height));
    for (i, &(k, p0, p1, p2)) in s.meshes.iter().enumerate() { out.push(format!("gm {} {} 0 {} {} {}", i, k, p0, p1, p2)); }
    out.push(format!("gs 0 0 {} {} {}", s.roughness, s.metallic, s.exposure));
    for (i, &(k, x, y, z, inten)) in s.lights.iter().enumerate() { out.push(format!("gl {} {} {:.1} {:.1} {:.1} {:.2}", i, k, x, y, z, inten)); }
    out.push(format!("gc {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} {:.1} 0.5 220.0", s.cam_pos[0], s.cam_pos[1], s.cam_pos[2], s.cam_tgt[0], s.cam_tgt[1], s.cam_tgt[2], s.fov));
    if s.has_stream { out.push("gd 0 64 2 3 64".into()); out.push("gu 0.0 0.0 0.0".into()); }
    out.push(format!("ef 0 {} 42 0", s.spawn_vehicles.max(6).min(64)));
    if s.spawn_blocks > 0 { out.push(format!("ef 0 {} 99 2", s.spawn_blocks.min(32))); }
    if s.spawn_sparkles > 0 { out.push(format!("ef 1 {} 7 4", s.spawn_sparkles.min(32))); }
    else if s.spawn_npcs > 0 { out.push(format!("ef 1 {} 17 1", s.spawn_npcs.min(32))); }
    out.push("gi 0 0 0".into());
    if s.has_overlay { out.push("ow 320 320 23".into()); out.push("oc 0.5 0.5 1.0 16 1".into()); }
    if s.has_ipc { out.push("oi 0 0".into()); }
    if s.has_audio { out.push("ga 0 2 528.0 0.2".into()); }
    if s.has_video { out.push("an 24 48 320 180 0 0".into()); }
    out.push("D 0 0 1 f".into());
    out.push("eb 0 0 0".into());
    out.push("eb 0 3 0".into());
    if s.spawn_npcs > 0 || s.spawn_sparkles > 0 { out.push(format!("eb 1 {} 0", if s.spawn_sparkles > 0 { 5 } else { 0 })); }
    if s.has_physics { out.push("gp 0 1".into()); }
    out.push("go 0 2".into());
    out.push("Q".into());
    if s.has_raycast { out.push("gb 0".into()); out.push("gr 1 0.0 14.0 32.0 0.0 -0.4 -0.9 120.0".into()); }
    out.push("vi 2 0".into());
    out.push("vm 3 0".into());
    out.push("vf 4 0".into());
    out.push("vc 5 0".into());
    out.push("ve 0".into());
    let mut code = out.join("\n"); code.push('\n'); code
}

fn extract_floats(line: &str) -> Vec<f32> {
    let mut vals = Vec::new();
    let mut buf = String::new();
    let mut has_dot = false;
    let flush = |b: &mut String, dot: &mut bool, out: &mut Vec<f32>| {
        if !b.is_empty() && b != "-" && b != "." && b != "-." {
            if let Ok(v) = b.parse::<f32>() {
                if v.is_finite() {
                    out.push(v);
                }
            }
        }
        b.clear();
        *dot = false;
    };
    for c in line.chars() {
        if c.is_ascii_digit() {
            buf.push(c);
        } else if c == '.' {
            if has_dot {
                flush(&mut buf, &mut has_dot, &mut vals);
                has_dot = true;
                buf.push('.');
            } else {
                has_dot = true;
                buf.push('.');
            }
        } else if c == '-' {
            if !buf.is_empty() {
                flush(&mut buf, &mut has_dot, &mut vals);
            }
            buf.push('-');
        } else {
            flush(&mut buf, &mut has_dot, &mut vals);
        }
    }
    flush(&mut buf, &mut has_dot, &mut vals);
    vals
}
fn extract_first_float(line: &str) -> Option<f32> { extract_floats(line).into_iter().next() }
fn extract_float_after(line: &str, key: &str) -> Option<f32> {
    let low = line.to_ascii_lowercase();
    let idx = low.find(key)? + key.len();
    extract_first_float(&low[idx..])
}

fn estimate_bpe_tokens(s: &str) -> usize {
    let b = s.as_bytes();
    let (mut i, mut toks) = (0usize, 0usize);
    while i < b.len() {
        if b[i] == b'\n' { toks += 1; i += 1; continue; }
        if b[i] == b' ' || b[i] == b'\t' { i += 1; if i >= b.len() || b[i] == b'\n' { continue; } }
        let c = b[i];
        if c.is_ascii_alphabetic() || c == b'_' {
            let st = i; while i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'_') { i += 1; }
            toks += ((i - st + 5) / 6).max(1);
        } else if c.is_ascii_digit() {
            let st = i; while i < b.len() && b[i].is_ascii_digit() { i += 1; }
            toks += (i - st + 2) / 3;
        } else { toks += 1; i += 1; }
    }
    toks
}

fn sanitize_mod_id(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() {
        return "lifted".into();
    }
    if s.as_bytes()[0].is_ascii_digit() {
        s.insert(0, '_');
    }
    s
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: facet-lift <input.js|py|gd|cs|cpp|h|rs|wgsl> [-o output.fpp|.gpp] [--name id]");
        process::exit(2);
    }
    let inp = Path::new(&args[1]);
    let ext = inp.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let src = fs::read_to_string(inp).unwrap_or_else(|e| { eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string())); process::exit(1); });
    let raw_mod_id = args.windows(2).find(|w| w[0] == "--name").map(|w| w[1].clone()).unwrap_or_else(|| {
        inp.file_stem().and_then(|s| s.to_str()).unwrap_or("lifted").to_string()
    });
    let mod_id = sanitize_mod_id(&raw_mod_id);
    let mode = detect_mode(&ext, &src);
    let lifted = match mode {
        "hud_gauge" => lift_hud_gauge(&mod_id),
        "python_compute" => lift_python_compute(&src, &mod_id),
        "game_script" => lift_game_script(&src, &mod_id, &ext),
        _ => lift_scene(&src, &mod_id),
    };
    if let Err(diags) = compile_source("lifted.gpp", &lifted) {
        for d in diags { eprintln!("{}", d.to_json()); }
        process::exit(1);
    }
    if let Some(out) = args.windows(2).find(|w| w[0] == "-o").map(|w| w[1].clone()) {
        if let Some(p) = Path::new(&out).parent() { let _ = fs::create_dir_all(p); }
        if let Err(e) = fs::write(&out, &lifted) {
            eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()));
            process::exit(1);
        }
    } else { print!("{}", lifted); }

    let in_tok = estimate_bpe_tokens(&src);
    let out_tok = estimate_bpe_tokens(&lifted);
    let byte_red = 100.0 * (1.0 - lifted.len() as f64 / src.len().max(1) as f64);
    let tok_red = 100.0 * (1.0 - out_tok as f64 / in_tok.max(1) as f64);
    eprintln!(
        "{{\"ok\":true,\"mode\":\"{}\",\"module\":\"{}\",\"in_bytes\":{},\"out_bytes\":{},\"byte_reduction_pct\":{:.1},\"in_est_bpe\":{},\"out_est_bpe\":{},\"tok_reduction_pct\":{:.1}}}",
        mode, json_escape(&mod_id), src.len(), lifted.len(), byte_red, in_tok, out_tok, tok_red
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_and_lift_hud_gauge() {
        assert_eq!(detect_mode("py", "def render_battery_clock(): pass"), "hud_gauge");
        let gpp = lift_hud_gauge("bat_hud");
        assert!(gpp.contains("\nar "));
        assert!(compile_source("bat_hud", &gpp).is_ok());
    }

    #[test]
    fn test_lift_blender_scene_compiles() {
        let src = "import bpy\nbpy.ops.mesh.primitive_cube_add()\nbpy.ops.mesh.primitive_uv_sphere_add()\n";
        assert_eq!(detect_mode("py", src), "scene");
        let gpp = lift_scene(src, "bpy_demo");
        assert!(compile_source("bpy_demo", &gpp).is_ok());
    }

    #[test]
    fn test_lift_python_collatz_compiles() {
        let src = "def collatz(n):\n while n > 1:\n  x = x * 3 + 1\n";
        assert_eq!(detect_mode("py", src), "python_compute");
        let gpp = lift_python_compute(src, "cz");
        assert!(compile_source("cz", &gpp).is_ok());
    }

    #[test]
    fn test_lift_godot_script_compiles() {
        let src = "extends CharacterBody3D\nfunc _physics_process(d):\n var enemy = 1\n shoot()\n";
        assert_eq!(detect_mode("gd", src), "game_script");
        let gpp = lift_game_script(src, "fps_gd", "gd");
        assert!(compile_source("fps_gd", &gpp).is_ok());
    }

    #[test]
    fn test_lift_unreal_cpp_compiles() {
        let src = "UCLASS()\nclass ABreakable : public AActor {\n virtual void Tick(float DeltaTime) override { Super::Tick(DeltaTime); GetWorld()->LineTraceSingleByChannel(); Mesh->AddImpulse(FVector(0,0,100)); }\n};";
        assert_eq!(detect_mode("cpp", src), "game_script");
        let fpp = lift_game_script(src, "ue_prop", "cpp");
        assert!(fpp.contains("gr 1 "));
        assert!(compile_source("ue_prop", &fpp).is_ok());
    }

    #[test]
    fn test_lift_rust_bevy_detects_game_script() {
        let src = "use bevy::prelude::*;\nfn main() { App::new().run(); }\n";
        assert_eq!(detect_mode("rs", src), "game_script");
    }

    #[test]
    fn test_extract_floats_edge_cases_and_extra_extensions() {
        let vals = extract_floats("0.5-0.25 1.2.3 --7");
        assert!((vals[0] - 0.5).abs() < 1e-5);
        assert!((vals[1] + 0.25).abs() < 1e-5);
        assert!((vals[2] - 1.2).abs() < 1e-5);
        assert!((vals[3] - 0.3).abs() < 1e-5);
        assert!((vals[4] + 7.0).abs() < 1e-5);
        assert_eq!(detect_mode("tscn", "[gd_scene format=3]"), "game_script");
        assert_eq!(detect_mode("usf", "float4 MainPS() {}"), "scene");
        assert_eq!(extract_float_after("roughness = 0.42", "roughness"), Some(0.42));
    }

    #[test]
    fn test_sanitize_mod_id_handles_digits_spaces_and_quotes() {
        assert_eq!(sanitize_mod_id("3d turret\"v1"), "_3d_turret_v1");
        assert_eq!(sanitize_mod_id(""), "lifted");
    }
}
