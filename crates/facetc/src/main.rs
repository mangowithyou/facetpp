use facet_core::checker::compile_source;
use facet_core::codec::{decode_gemb, encode_gemb, encode_gwasm, extract_gemb_from_gwasm};
use facet_core::diag::apply_patches;
use facet_core::emit::{emit_c11, emit_glsl_frag, emit_glsl_vert, emit_wgsl};
use facet_core::export2d3d::{
    emit_blender_script, emit_godot_files, emit_svg_from_program, emit_unity_script,
    emit_unreal_script, mesh_to_gltf, mesh_to_obj,
};
use facet_core::video::{emit_blender_video_script, render_video_ffmpeg};
use facet_core::vision::analyze_mesh;
use facet_core::vm::{make_procedural_mesh, run_headless};
use facet_core::json_escape;
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

fn write_or_exit(path: &Path, data: &[u8]) {
    if let Err(e) = fs::write(path, data) {
        eprintln!(
            "{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"path\":\"{}\",\"got\":\"{}\"}}",
            json_escape(&path.display().to_string()),
            json_escape(&e.to_string())
        );
        process::exit(1);
    }
}

fn canonical_fmt(src: &str) -> (String, usize, usize) {
    let mut out = Vec::new();
    let mut stripped_comments = 0usize;
    let mut fixed_ws = 0usize;
    for raw in src.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            fixed_ws += 1;
            continue;
        }
        if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with(';') {
            stripped_comments += 1;
            continue;
        }
        let mut line = String::new();
        let mut in_str = false;
        let mut prev_sp = false;
        let mut esc = false;
        for ch in trimmed.chars() {
            if in_str {
                line.push(ch);
                if esc {
                    esc = false;
                } else if ch == '\\' {
                    esc = true;
                } else if ch == '"' {
                    in_str = false;
                }
            } else if ch == '"' {
                in_str = true;
                prev_sp = false;
                line.push(ch);
            } else if ch.is_whitespace() {
                if !prev_sp && !line.is_empty() {
                    line.push(' ');
                    prev_sp = true;
                }
            } else {
                prev_sp = false;
                line.push(ch);
            }
        }
        if line.ends_with(' ') {
            line.pop();
        }
        if line != raw {
            fixed_ws += 1;
        }
        out.push(line);
    }
    let joined = if out.is_empty() {
        String::new()
    } else {
        let mut s = out.join("\n");
        s.push('\n');
        s
    };
    (joined, stripped_comments, fixed_ws)
}

fn estimate_tokens(s: &str) -> usize {
    let mut n = 0usize;
    let mut in_word = false;
    for ch in s.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            if !in_word {
                n += 1;
                in_word = true;
            }
        } else {
            in_word = false;
            if !ch.is_whitespace() {
                n += 1;
            }
        }
    }
    n
}

fn doc_json() -> &'static str {
    concat!(
        "{\"v\":1,\"version\":\"0.5\",\"types\":",
        "{\"i\":\"i32\",\"l\":\"i64\",\"u\":\"u32\",\"f\":\"f32\",\"d\":\"f64\",\"h\":\"f16\",\"b\":\"bool\",\"z\":\"vec2\",\"v\":\"vec3\",\"w\":\"vec4\",\"x\":\"mat4\",\"t\":\"tensor\",\"p\":\"ptr\",\"s\":\"str\"},",
        "\"caps\":",
        "{\"1\":\"WINDOW\",\"2\":\"OVERLAY\",\"4\":\"INPUT_READ\",\"8\":\"INPUT_INJECT\",\"16\":\"IPC\",\"32\":\"AUDIO\",\"64\":\"NET\",\"128\":\"FS_RO\",\"256\":\"FS_RW\",\"512\":\"GPU\"},",
        "\"domains\":{",
        "\"header\":[\"m\",\"P\",\"S\"],",
        "\"arena\":[\"A\",\"lk\",\"a\",\"mv\",\"cp\",\"br\",\"rw\",\"wr\",\"dr\",\"rs\"],",
        "\"math\":[\"k\",\"add\",\"sub\",\"mul\",\"div\",\"mod\",\"fma\",\"min\",\"max\",\"cl\",\"sin\",\"cos\",\"sq\",\"ab\",\"fl\",\"dot\",\"crs\",\"nrm\",\"lrp\",\"eq\",\"ne\",\"lt\",\"le\",\"gt\",\"ge\",\"and\",\"or\",\"not\",\"pk\",\"pk4\",\"up\",\"tm\",\"tr\"],",
        "\"compute\":[\"shl\",\"shr\",\"xor\",\"ban\",\"bor\",\"ic\",\"dc\",\"lr\",\"lw\",\"sw\",\"wl\",\"nw\",\"if\",\"en\",\"pr\"],",
        "\"flow\":[\"D\",\"L\",\"J\",\"B\",\"lp\",\"nl\",\"C\",\"R\",\"rv\",\"Q\"],",
        "\"ecs\":[\"E\",\"et\",\"es\",\"ef\",\"ep\",\"eg\",\"eb\",\"ek\",\"ec\"],",
        "\"gpu3d\":[\"G\",\"gm\",\"gs\",\"gl\",\"gc\",\"gi\",\"gd\",\"gu\",\"gb\",\"gr\",\"gp\",\"gn\",\"ga\",\"go\",\"gx\",\"gw\"],",
        "\"vision\":[\"vs\",\"vi\",\"vm\",\"vd\",\"vf\",\"vc\",\"ve\"],",
        "\"vec2d\":[\"cv\",\"el\",\"rc\",\"ln\",\"bz\",\"pg\",\"ar\",\"tx\",\"lg\",\"sv\"],",
        "\"export\":[\"ex\",\"xb\",\"xg\",\"xu\",\"xe\"],",
        "\"video_io\":[\"kf\",\"an\",\"rt\",\"au\",\"ps\",\"pi\",\"pf\",\"io\",\"iw\"],",
        "\"os_ipc\":[\"ow\",\"oc\",\"oi\",\"op\",\"ox\",\"om\"],",
        "\"ffi\":[\"F\",\"fc\",\"fw\"]",
        "}}"
    )
}

fn load_program(path: &Path) -> Result<facet_core::ast::Program, i32> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "gemb" => {
            let bytes = fs::read(path).map_err(|e| {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                1
            })?;
            decode_gemb(&bytes).map_err(|e| {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_GEMB\",\"got\":\"{}\"}}", json_escape(&e));
                1
            })
        }
        "gwasm" => {
            let bytes = fs::read(path).map_err(|e| {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                1
            })?;
            let gemb = extract_gemb_from_gwasm(&bytes).map_err(|e| {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_GWASM\",\"got\":\"{}\"}}", json_escape(&e));
                1
            })?;
            decode_gemb(&gemb).map_err(|e| {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_GEMB\",\"got\":\"{}\"}}", json_escape(&e));
                1
            })
        }
        _ => {
            let src = fs::read_to_string(path).map_err(|e| {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                1
            })?;
            compile_source(&path.display().to_string(), &src).map_err(|diags| {
                for d in diags {
                    eprintln!("{}", d.to_json());
                }
                1
            })
        }
    }
}

fn opt_val(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() >= 2 && args[1] == "doc" {
        if args.iter().any(|a| a == "--json") || args.len() == 2 {
            println!("{}", doc_json());
        } else {
            println!("Facet++ v0.5 — Run `facetc doc --json` for canonical opcode schema.");
        }
        return;
    }
    if args.len() < 3 {
        eprintln!(
            "usage: facetc <check|build|run|inspect|outline|patch|fmt|stats|test|export|render|disasm|doc> <file|dir> [-o dir|file] [--write] [--check] [--seed N] [--frames N] [--ppm file]"
        );
        process::exit(2);
    }
    let cmd = &args[1];
    let file = Path::new(&args[2]);
    let rest = &args[3..];

    match cmd.as_str() {
        "check" => match load_program(file) {
            Ok(prog) => {
                println!(
                    "{{\"v\":1,\"ok\":true,\"module\":\"{}\",\"arenas\":{},\"ecs_tables\":{},\"meshes\":{},\"shaders\":{},\"caps\":{},\"stmts\":{}}}",
                    json_escape(&prog.header.id),
                    prog.arenas.len(),
                    prog.ecs_tables.len(),
                    prog.meshes.len(),
                    prog.shaders.len(),
                    prog.caps,
                    prog.stmts.len()
                );
            }
            Err(code) => process::exit(code),
        },
        "patch" => {
            let src = match fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                    process::exit(1);
                }
            };
            match compile_source(&file.display().to_string(), &src) {
                Ok(_) => {
                    if let Some(out) = opt_val(rest, "-o") {
                        let op = Path::new(&out);
                        if let Some(p) = op.parent() {
                            let _ = fs::create_dir_all(p);
                        }
                        write_or_exit(op, src.as_bytes());
                    }
                    println!("{{\"v\":1,\"ok\":true,\"patches_applied\":0,\"status\":\"already_clean\"}}");
                }
                Err(diags) => {
                    let (patched, applied) = apply_patches(&src, &diags);
                    let to_file = opt_val(rest, "-o");
                    if let Some(out) = &to_file {
                        let op = Path::new(out);
                        if let Some(p) = op.parent() {
                            let _ = fs::create_dir_all(p);
                        }
                        write_or_exit(op, patched.as_bytes());
                    } else {
                        print!("{}", patched);
                    }
                    let recheck_ok = compile_source("patched", &patched).is_ok();
                    let summary = format!(
                        "{{\"v\":1,\"ok\":{},\"diags\":{},\"patches_applied\":{},\"recheck_clean\":{}}}",
                        recheck_ok,
                        diags.len(),
                        applied,
                        recheck_ok
                    );
                    if to_file.is_some() {
                        println!("{}", summary);
                    } else {
                        eprintln!("{}", summary);
                    }
                    if !recheck_ok {
                        process::exit(1);
                    }
                }
            }
        }
        "build" => {
            let prog = match load_program(file) {
                Ok(p) => p,
                Err(c) => process::exit(c),
            };
            let out_dir = PathBuf::from(opt_val(rest, "-o").unwrap_or_else(|| "build".into()));
            if let Err(e) = fs::create_dir_all(&out_dir) {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                process::exit(1);
            }
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
            let gemb = encode_gemb(&prog);
            let gwasm = encode_gwasm(&prog, &gemb);
            let c_src = emit_c11(&prog);
            let wgsl = emit_wgsl(&prog);
            let vert = emit_glsl_vert(&prog);
            let frag = emit_glsl_frag(&prog);

            let p_gemb = out_dir.join(format!("{}.gemb", stem));
            let p_gwasm = out_dir.join(format!("{}.gwasm", stem));
            let p_c = out_dir.join(format!("{}.c", stem));
            let p_wgsl = out_dir.join(format!("{}.wgsl", stem));
            let p_vert = out_dir.join(format!("{}.vert", stem));
            let p_frag = out_dir.join(format!("{}.frag", stem));

            write_or_exit(&p_gemb, &gemb);
            write_or_exit(&p_gwasm, &gwasm);
            write_or_exit(&p_c, c_src.as_bytes());
            write_or_exit(&p_wgsl, wgsl.as_bytes());
            write_or_exit(&p_vert, vert.as_bytes());
            write_or_exit(&p_frag, frag.as_bytes());

            // Also attempt native C11 compile when runtime/facet_rt.h or runtime/gem_rt.h exists
            let mut native_bin = String::new();
            let mut rt_cands: Vec<PathBuf> = vec![PathBuf::from("runtime"), PathBuf::from("../runtime")];
            for env_k in ["FACETPP_HOME", "GEMPP_HOME"] {
                if let Ok(h) = env::var(env_k) {
                    if !h.is_empty() {
                        rt_cands.push(PathBuf::from(h).join("runtime"));
                    }
                }
            }
            if let Ok(exe) = env::current_exe() {
                if let Some(dir) = exe.parent() {
                    rt_cands.push(dir.join("../runtime"));
                    rt_cands.push(dir.join("../../runtime"));
                }
            }
            let rt_dir = rt_cands
                .into_iter()
                .find(|d| d.join("facet_rt.h").exists() || d.join("gem_rt.h").exists());
            if let Some(rtd) = rt_dir {
                let p_bin = out_dir.join(if cfg!(windows) { format!("{}.exe", stem) } else { stem.to_string() });
                let cc_bin = env::var("CC").unwrap_or_else(|_| "cc".to_string());
                let inc_flag = format!("-I{}", rtd.display());
                let mut cmd = process::Command::new(&cc_bin);
                cmd.args([
                    OsStr::new("-O3"),
                    OsStr::new("-std=c11"),
                    OsStr::new("-Wall"),
                    OsStr::new("-Wextra"),
                    OsStr::new(&inc_flag),
                    p_c.as_os_str(),
                    OsStr::new("-o"),
                    p_bin.as_os_str(),
                ]);
                if !cfg!(windows) {
                    cmd.arg("-lm");
                }
                if let Ok(st) = cmd.status() {
                    if st.success() {
                        native_bin = p_bin.display().to_string();
                    }
                }
            }

            println!(
                "{{\"v\":1,\"ok\":true,\"module\":\"{}\",\"gemb\":\"{}\",\"gemb_bytes\":{},\"gwasm\":\"{}\",\"gwasm_bytes\":{},\"c\":\"{}\",\"wgsl\":\"{}\",\"glsl_vert\":\"{}\",\"glsl_frag\":\"{}\",\"native_bin\":\"{}\"}}",
                json_escape(&prog.header.id),
                json_escape(&p_gemb.display().to_string()),
                gemb.len(),
                json_escape(&p_gwasm.display().to_string()),
                gwasm.len(),
                json_escape(&p_c.display().to_string()),
                json_escape(&p_wgsl.display().to_string()),
                json_escape(&p_vert.display().to_string()),
                json_escape(&p_frag.display().to_string()),
                json_escape(&native_bin)
            );
        }
        "run" | "inspect" => {
            let prog = match load_program(file) {
                Ok(p) => p,
                Err(c) => process::exit(c),
            };
            let seed: u32 = opt_val(rest, "--seed")
                .and_then(|s| s.parse().ok())
                .unwrap_or(42);
            let frames: usize = opt_val(rest, "--frames")
                .and_then(|s| s.parse().ok())
                .unwrap_or(12);
            let res = run_headless(&prog, seed, frames);
            if let Some(ppm) = opt_val(rest, "--ppm") {
                if let Some(p) = Path::new(&ppm).parent() {
                    let _ = fs::create_dir_all(p);
                }
                if let Err(e) = res.framebuffer.write_ppm_p6(Path::new(&ppm)) {
                    eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e));
                    process::exit(1);
                }
            }
            if let Some(out) = opt_val(rest, "-o") {
                if let Some(p) = Path::new(&out).parent() {
                    let _ = fs::create_dir_all(p);
                }
                let _ = fs::write(&out, &res.manifest_json);
            }
            println!("{}", res.manifest_json);
        }
        "export" => {
            let prog = match load_program(file) {
                Ok(p) => p,
                Err(c) => process::exit(c),
            };
            let fmt = opt_val(rest, "--format").unwrap_or_else(|| "gltf".into());
            let out_dir = PathBuf::from(opt_val(rest, "-o").unwrap_or_else(|| "build".into()));
            let _ = fs::create_dir_all(&out_dir);
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("asset");
            match fmt.as_str() {
                "svg" => {
                    let Some(svg) = emit_svg_from_program(&prog) else {
                        eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_NO_CANVAS\"}}");
                        process::exit(1);
                    };
                    let p_svg = out_dir.join(format!("{}.svg", stem));
                    write_or_exit(&p_svg, svg.as_bytes());
                    let p_png = out_dir.join(format!("{}.png", stem));
                    let out_arg = format!("--export-filename={}", p_png.display());
                    let mut png_ok = false;
                    if let Ok(st) = process::Command::new("inkscape")
                        .args([p_svg.as_os_str(), OsStr::new("--export-type=png"), OsStr::new(&out_arg)])
                        .status()
                    {
                        png_ok = st.success();
                    }
                    println!(
                        "{{\"v\":1,\"ok\":true,\"format\":\"svg\",\"svg\":\"{}\",\"png\":\"{}\",\"png_rendered\":{}}}",
                        json_escape(&p_svg.display().to_string()),
                        if png_ok { json_escape(&p_png.display().to_string()) } else { "".into() },
                        png_ok
                    );
                }
                "obj" | "gltf" | "blender" | "godot" | "unity" | "unreal" => {
                    let decl = prog.meshes.first().cloned().unwrap_or(facet_core::ast::MeshDecl {
                        id: 0, kind: 0, arena_id: 0, p0: 16, p1: 12, p2: 1,
                    });
                    let mesh = make_procedural_mesh(&decl);
                    let rep = analyze_mesh(&mesh, None);
                    let p_obj = out_dir.join(format!("{}.obj", stem));
                    let p_gltf = out_dir.join(format!("{}.gltf", stem));
                    write_or_exit(&p_obj, mesh_to_obj(&mesh).as_bytes());
                    write_or_exit(&p_gltf, mesh_to_gltf(&mesh, stem).as_bytes());
                    let mut extra = String::new();
                    match fmt.as_str() {
                        "blender" => {
                            let bp = out_dir.join(format!("{}_blender.py", stem));
                            let abs_gltf = fs::canonicalize(&p_gltf).unwrap_or_else(|_| p_gltf.clone());
                            let abs_out = fs::canonicalize(&out_dir).unwrap_or_else(|_| out_dir.clone());
                            write_or_exit(&bp, emit_blender_script(&abs_gltf.display().to_string(), &abs_out.display().to_string(), stem).as_bytes());
                            extra = bp.display().to_string();
                        }
                        "godot" => {
                            let gd = out_dir.join(format!("{}_godot", stem));
                            let _ = fs::create_dir_all(&gd);
                            let (proj, tscn, script) = emit_godot_files(stem);
                            write_or_exit(&gd.join("project.godot"), proj.as_bytes());
                            write_or_exit(&gd.join("main.tscn"), tscn.as_bytes());
                            write_or_exit(&gd.join("main.gd"), script.as_bytes());
                            let _ = fs::copy(&p_gltf, gd.join(format!("{}.gltf", stem)));
                            extra = gd.display().to_string();
                        }
                        "unity" => {
                            let up = out_dir.join(format!("{}Controller.cs", stem));
                            write_or_exit(&up, emit_unity_script(stem, &format!("{}.gltf", stem)).as_bytes());
                            extra = up.display().to_string();
                        }
                        "unreal" => {
                            let ue = out_dir.join(format!("{}_unreal.py", stem));
                            write_or_exit(&ue, emit_unreal_script(stem, &p_gltf.display().to_string()).as_bytes());
                            extra = ue.display().to_string();
                        }
                        _ => {}
                    }
                    println!(
                        "{{\"v\":1,\"ok\":true,\"format\":\"{}\",\"obj\":\"{}\",\"gltf\":\"{}\",\"extra\":\"{}\",\"mesh\":{}}}",
                        json_escape(&fmt),
                        json_escape(&p_obj.display().to_string()),
                        json_escape(&p_gltf.display().to_string()),
                        json_escape(&extra),
                        rep.to_json()
                    );
                }
                other => {
                    eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_FORMAT\",\"got\":\"{}\"}}", json_escape(other));
                    process::exit(2);
                }
            }
        }
        "render" => {
            let prog = match load_program(file) {
                Ok(p) => p,
                Err(c) => process::exit(c),
            };
            let out = PathBuf::from(opt_val(rest, "-o").unwrap_or_else(|| format!("build/{}.mp4", file.file_stem().and_then(|s| s.to_str()).unwrap_or("video"))));
            if out.is_dir() {
                eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_RENDER\",\"got\":\"{}\"}}", json_escape("output path is a directory; pass a file like out.mp4"));
                process::exit(1);
            }
            if let Some(p) = out.parent() { let _ = fs::create_dir_all(p); }
            let fps = opt_val(rest, "--fps").and_then(|s| s.parse().ok());
            let frames = opt_val(rest, "--frames").and_then(|s| s.parse().ok());
            let w = opt_val(rest, "--w").and_then(|s| s.parse().ok());
            let h = opt_val(rest, "--h").and_then(|s| s.parse().ok());
            let audio = opt_val(rest, "--audio");
            if let Some(bp) = opt_val(rest, "--blender-py") {
                let _ = fs::write(&bp, emit_blender_video_script(&prog, &out.display().to_string()));
            }
            match render_video_ffmpeg(&prog, &out, fps, frames, w, h, audio.as_deref()) {
                Ok(j) => println!("{}", j),
                Err(e) => {
                    eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_RENDER\",\"got\":\"{}\"}}", json_escape(&e));
                    process::exit(1);
                }
            }
        }
        "fmt" => {
            let src = match fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                    process::exit(1);
                }
            };
            let (formatted, stripped, ws_fixed) = canonical_fmt(&src);
            let valid = compile_source(&file.display().to_string(), &formatted).is_ok();
            let check_only = rest.iter().any(|a| a == "--check");
            let write_in_place = rest.iter().any(|a| a == "--write");
            let out_opt = opt_val(rest, "-o");
            if check_only {
                let is_canonical = formatted == src.replace("\r\n", "\n");
                println!(
                    "{{\"v\":1,\"ok\":{},\"valid\":{},\"formatted\":{},\"stripped_comments\":{},\"ws_fixed\":{},\"bytes\":{}}}",
                    valid && is_canonical,
                    valid,
                    is_canonical,
                    stripped,
                    ws_fixed,
                    formatted.len()
                );
                if !valid || !is_canonical {
                    process::exit(1);
                }
            } else {
                if write_in_place {
                    write_or_exit(file, formatted.as_bytes());
                } else if let Some(out) = &out_opt {
                    let op = Path::new(out);
                    if let Some(p) = op.parent() { let _ = fs::create_dir_all(p); }
                    write_or_exit(op, formatted.as_bytes());
                } else {
                    print!("{}", formatted);
                }
                if write_in_place || out_opt.is_some() {
                    println!(
                        "{{\"v\":1,\"ok\":{},\"valid\":{},\"stripped_comments\":{},\"ws_fixed\":{},\"bytes\":{}}}",
                        valid, valid, stripped, ws_fixed, formatted.len()
                    );
                }
                if !valid {
                    process::exit(1);
                }
            }
        }
        "outline" => {
            let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let (prog, est_toks) = if ext == "gemb" || ext == "gwasm" {
                let p = match load_program(file) {
                    Ok(p) => p,
                    Err(c) => process::exit(c),
                };
                (p, 0usize)
            } else {
                let src = match fs::read_to_string(file) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                        process::exit(1);
                    }
                };
                let toks = estimate_tokens(&src);
                let p = match compile_source(&file.display().to_string(), &src) {
                    Ok(p) => p,
                    Err(diags) => {
                        for d in diags {
                            eprintln!("{}", d.to_json());
                        }
                        process::exit(1);
                    }
                };
                (p, toks)
            };
            let mut used_arenas: std::collections::HashSet<u32> = prog.meshes.iter().map(|m| m.arena_id).collect();
            for t in &prog.ecs_tables {
                used_arenas.insert(t.arena_id);
            }
            if let Some(st) = &prog.stream {
                used_arenas.insert(st.arena_id);
            }
            let mut used_shaders: std::collections::HashSet<u32> = prog.batches.iter().map(|b| b.2).collect();
            for st in &prog.stmts {
                if st.op == "gw" {
                    if let Some(sid) = st.args.first().and_then(|a| a.as_i64()).and_then(|v| u32::try_from(v).ok()) {
                        used_shaders.insert(sid);
                    }
                }
            }
            let arena_rows: Vec<String> = prog
                .arenas
                .iter()
                .map(|a| format!("{{\"id\":{},\"bytes\":{}}}", a.id, a.bytes))
                .collect();
            let mesh_rows: Vec<String> = prog
                .meshes
                .iter()
                .map(|m| format!("{{\"id\":{},\"kind\":{},\"arena\":{}}}", m.id, m.kind, m.arena_id))
                .collect();
            let shader_rows: Vec<String> = prog
                .shaders
                .iter()
                .map(|sh| format!("{{\"id\":{},\"rough\":{},\"metal\":{},\"exp\":{}}}", sh.id, sh.roughness, sh.metallic, sh.exposure))
                .collect();
            let unused_arenas: Vec<String> = prog
                .arenas
                .iter()
                .filter(|a| !used_arenas.contains(&a.id))
                .map(|a| a.id.to_string())
                .collect();
            let has_2d = prog.stmts.iter().any(|st| st.op == "cv");
            let has_video = prog.stmts.iter().any(|st| st.op == "an" || st.op == "kf");
            let unused_shaders: Vec<String> = prog
                .shaders
                .iter()
                .filter(|sh| !used_shaders.contains(&sh.id))
                .map(|sh| sh.id.to_string())
                .collect();
            println!(
                "{{\"v\":1,\"ok\":true,\"module\":\"{}\",\"caps\":{},\"est_tokens\":{},\"stmts\":{},\"has_2d_canvas\":{},\"has_video_anim\":{},\"arenas\":[{}],\"meshes\":[{}],\"shaders\":[{}],\"unused_arenas\":[{}],\"unused_shaders\":[{}]}}",
                json_escape(&prog.header.id),
                prog.caps,
                est_toks,
                prog.stmts.len(),
                has_2d,
                has_video,
                arena_rows.join(","),
                mesh_rows.join(","),
                shader_rows.join(","),
                unused_arenas.join(","),
                unused_shaders.join(",")
            );
        }
        "stats" => {
            let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let (raw_bytes, raw_lines, est_toks) = if ext == "gemb" || ext == "gwasm" {
                match fs::metadata(file) {
                    Ok(m) => (m.len() as usize, 0usize, 0usize),
                    Err(e) => {
                        eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                        process::exit(1);
                    }
                }
            } else {
                let src = match fs::read_to_string(file) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("{{\"v\":1,\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}", json_escape(&e.to_string()));
                        process::exit(1);
                    }
                };
                (src.len(), src.lines().count(), estimate_tokens(&src))
            };
            let prog = match load_program(file) {
                Ok(p) => p,
                Err(c) => process::exit(c),
            };
            let mut ops: BTreeMap<String, usize> = BTreeMap::new();
            for st in &prog.stmts {
                *ops.entry(st.op.clone()).or_insert(0) += 1;
            }
            let arena_bytes: u64 = prog.arenas.iter().map(|a| a.bytes as u64).sum();
            let est_vram_mb = prog.stream.as_ref().map(|sd| sd.estimate_vram_mb()).unwrap_or(0.0);
            let op_parts: Vec<String> = ops.iter().map(|(k, v)| format!("\"{}\":{}", json_escape(k), v)).collect();
            let cap_bits = [(1,"WINDOW"),(2,"OVERLAY"),(4,"INPUT_READ"),(8,"INPUT_INJECT"),(16,"IPC"),(32,"AUDIO"),(64,"NET"),(128,"FS_RO"),(256,"FS_RW"),(512,"GPU")];
            let active_caps: Vec<String> = cap_bits.iter().filter(|(b, _)| (prog.caps & b) != 0).map(|(_, n)| format!("\"{}\"", n)).collect();
            println!(
                "{{\"v\":1,\"ok\":true,\"module\":\"{}\",\"bytes\":{},\"lines\":{},\"est_tokens\":{},\"stmts\":{},\"fns\":{},\"ffi_imports\":{},\"strings\":{},\"arenas\":{},\"arena_bytes\":{},\"ecs_tables\":{},\"meshes\":{},\"shaders\":{},\"has_stream\":{},\"est_vram_mb\":{:.2},\"caps_mask\":{},\"caps\":[{}],\"op_freq\":{{{}}}}}",
                json_escape(&prog.header.id), raw_bytes, raw_lines, est_toks,
                prog.stmts.len(), prog.fns.len(), prog.ffi_imports.len(), prog.strings.len(),
                prog.arenas.len(), arena_bytes, prog.ecs_tables.len(),
                prog.meshes.len(), prog.shaders.len(), prog.stream.is_some(), est_vram_mb,
                prog.caps, active_caps.join(","), op_parts.join(",")
            );
        }
        "test" => {
            let mut files: Vec<PathBuf> = Vec::new();
            if file.is_dir() {
                if let Ok(rd) = fs::read_dir(file) {
                    for ent in rd.flatten() {
                        let p = ent.path();
                        if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("fpp") || e.eq_ignore_ascii_case("gpp")) == Some(true) {
                            let nm = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            if !nm.contains("broken_") {
                                files.push(p);
                            }
                        }
                    }
                }
                files.sort();
            } else {
                files.push(file.to_path_buf());
            }
            let mut passed = 0usize;
            let mut failed = 0usize;
            let mut rows = Vec::new();
            for fp in &files {
                let s = match fs::read_to_string(fp) {
                    Ok(txt) => txt,
                    Err(e) => {
                        failed += 1;
                        rows.push(format!(
                            "{{\"file\":\"{}\",\"ok\":false,\"err\":\"E_IO\",\"got\":\"{}\"}}",
                            json_escape(&fp.file_name().and_then(|n| n.to_str()).unwrap_or("")),
                            json_escape(&e.to_string())
                        ));
                        continue;
                    }
                };
                let res = compile_source(&fp.display().to_string(), &s);
                match res {
                    Ok(prog) => {
                        passed += 1;
                        rows.push(format!(
                            "{{\"file\":\"{}\",\"ok\":true,\"stmts\":{}}}",
                            json_escape(&fp.file_name().and_then(|n| n.to_str()).unwrap_or("")),
                            prog.stmts.len()
                        ));
                    }
                    Err(diags) => {
                        failed += 1;
                        rows.push(format!(
                            "{{\"file\":\"{}\",\"ok\":false,\"diags\":{}}}",
                            json_escape(&fp.file_name().and_then(|n| n.to_str()).unwrap_or("")),
                            diags.len()
                        ));
                    }
                }
            }
            println!(
                "{{\"v\":1,\"ok\":{},\"passed\":{},\"failed\":{},\"results\":[{}]}}",
                failed == 0, passed, failed, rows.join(",")
            );
            if failed > 0 {
                process::exit(1);
            }
        }
        "disasm" => {
            let prog = match load_program(file) {
                Ok(p) => p,
                Err(c) => process::exit(c),
            };
            println!(
                "; GEMB v1 module={} flags={} caps={} stmts={}",
                prog.header.id,
                prog.header.flags,
                prog.caps,
                prog.stmts.len()
            );
            for (i, st) in prog.stmts.iter().enumerate() {
                println!("{:04} {} {:?}", i, st.op, st.args);
            }
        }
        _ => {
            eprintln!("unknown subcommand {}", cmd);
            process::exit(2);
        }
    }
}
