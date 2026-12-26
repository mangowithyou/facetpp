use crate::ast::Program;
use crate::vm::{render_frame_pub, EcsSoA};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone, Debug)]
pub struct CamKeyframe {
    pub frame: i32,
    pub pos: [f32; 3],
    pub tgt: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct VideoSpec {
    pub fps: u32,
    pub frames: u32,
    pub w: u32,
    pub h: u32,
    pub codec: u8, // 0=h264 mp4, 1=vp9 webm, 2=gif
    pub out_name: String,
    pub keyframes: Vec<CamKeyframe>,
    pub audio_path: Option<String>,
    pub rt_samples: i32,
    pub rt_bounces: i32,
    pub rt_denoise: bool,
}

pub fn extract_video_spec(prog: &Program) -> VideoSpec {
    let mut spec = VideoSpec {
        fps: 24,
        frames: 48,
        w: 320,
        h: 180,
        codec: 0,
        out_name: format!("{}.mp4", prog.header.id),
        keyframes: Vec::new(),
        audio_path: None,
        rt_samples: 32,
        rt_bounces: 4,
        rt_denoise: true,
    };
    for st in &prog.stmts {
        match st.op.as_str() {
            "an" if st.args.len() == 6 => {
                spec.fps = st.args[0].as_i64().unwrap_or(24).clamp(1, 120) as u32;
                spec.frames = st.args[1].as_i64().unwrap_or(48).clamp(1, 3600) as u32;
                spec.w = (st.args[2].as_i64().unwrap_or(320).clamp(64, 1920) & !1) as u32;
                spec.h = (st.args[3].as_i64().unwrap_or(180).clamp(64, 1080) & !1) as u32;
                spec.codec = st.args[4].as_i64().unwrap_or(0).clamp(0, 2) as u8;
                let sid_opt = st.args[5].as_i64().and_then(|v| u32::try_from(v).ok());
                if let Some(s) = sid_opt.and_then(|sid| prog.get_string(sid)) {
                    if !s.is_empty() && s != "-" {
                        spec.out_name = s.to_string();
                    }
                }
            }
            "kf" if st.args.len() == 8 => {
                spec.keyframes.push(CamKeyframe {
                    frame: st.args[1].as_i64().unwrap_or(0) as i32,
                    pos: [
                        st.args[2].as_f64().unwrap_or(0.0) as f32,
                        st.args[3].as_f64().unwrap_or(12.0) as f32,
                        st.args[4].as_f64().unwrap_or(30.0) as f32,
                    ],
                    tgt: [
                        st.args[5].as_f64().unwrap_or(0.0) as f32,
                        st.args[6].as_f64().unwrap_or(2.0) as f32,
                        st.args[7].as_f64().unwrap_or(0.0) as f32,
                    ],
                });
            }
            "rt" if st.args.len() == 3 => {
                spec.rt_samples = st.args[0].as_i64().unwrap_or(32).max(1) as i32;
                spec.rt_bounces = st.args[1].as_i64().unwrap_or(4).max(1) as i32;
                spec.rt_denoise = st.args[2].as_i64().unwrap_or(1) != 0;
            }
            "au" if st.args.len() == 3 => {
                let sid_opt = st.args[2].as_i64().and_then(|v| u32::try_from(v).ok());
                if let Some(s) = sid_opt.and_then(|sid| prog.get_string(sid)) {
                    spec.audio_path = Some(s.to_string());
                }
            }
            _ => {}
        }
    }
    spec.keyframes.sort_by_key(|k| k.frame);
    spec
}

fn interp_cam(kfs: &[CamKeyframe], default_pos: [f32; 3], default_tgt: [f32; 3], frame: i32, total: i32) -> ([f32; 3], [f32; 3]) {
    if kfs.is_empty() {
        // Gentle orbital flythrough fallback
        let ang = (frame as f32 / total.max(1) as f32) * std::f32::consts::TAU * 0.5;
        let r = (default_pos[0] * default_pos[0] + default_pos[2] * default_pos[2]).sqrt().max(18.0);
        return ([ang.sin() * r, default_pos[1], ang.cos() * r], default_tgt);
    }
    if frame <= kfs[0].frame || kfs.len() == 1 {
        return (kfs[0].pos, kfs[0].tgt);
    }
    if frame >= kfs[kfs.len() - 1].frame {
        let last = &kfs[kfs.len() - 1];
        return (last.pos, last.tgt);
    }
    for w in kfs.windows(2) {
        if frame >= w[0].frame && frame <= w[1].frame {
            let span = (w[1].frame - w[0].frame).max(1) as f32;
            let raw = ((frame - w[0].frame) as f32 / span).clamp(0.0, 1.0);
            let t = raw * raw * (3.0 - 2.0 * raw); // smoothstep easing
            let lerp3 = |a: [f32; 3], b: [f32; 3]| [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ];
            return (lerp3(w[0].pos, w[1].pos), lerp3(w[0].tgt, w[1].tgt));
        }
    }
    (default_pos, default_tgt)
}

fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l < 1e-6 { [0.0, 1.0, 0.0] } else { [a[0] / l, a[1] / l, a[2] / l] }
}

pub fn render_video_ffmpeg(
    prog: &Program,
    out_path: &Path,
    override_fps: Option<u32>,
    override_frames: Option<u32>,
    override_w: Option<u32>,
    override_h: Option<u32>,
    audio_override: Option<&str>,
) -> Result<String, String> {
    let mut spec = extract_video_spec(prog);
    if let Some(v) = override_fps { spec.fps = v.clamp(1, 120); }
    if let Some(v) = override_frames { spec.frames = v.clamp(1, 3600); }
    if let Some(v) = override_w { spec.w = (v & !1).clamp(64, 3840); }
    if let Some(v) = override_h { spec.h = (v & !1).clamp(64, 2160); }
    if let Some(a) = audio_override { spec.audio_path = Some(a.to_string()); }
    if out_path.is_dir() {
        return Err(format!("output path is a directory: {}", out_path.display()));
    }

    let ext = out_path.extension().and_then(|e| e.to_str()).unwrap_or("mp4").to_ascii_lowercase();
    let mut args = vec![
        "-y".to_string(),
        "-loglevel".into(), "error".into(),
        "-f".into(), "rawvideo".into(),
        "-pix_fmt".into(), "rgb24".into(),
        "-s".into(), format!("{}x{}", spec.w, spec.h),
        "-r".into(), spec.fps.to_string(),
        "-i".into(), "-".into(),
    ];
    let audio_ok = spec.audio_path.as_deref().filter(|p| Path::new(p).exists());
    let has_audio = audio_ok.is_some();
    if let Some(ap) = audio_ok {
        args.push("-i".into());
        args.push(ap.to_string());
    }
    if ext == "webm" || (ext != "mp4" && ext != "gif" && ext != "mov" && ext != "mkv" && spec.codec == 1) {
        args.extend(["-c:v".into(), "libvpx-vp9".into(), "-pix_fmt".into(), "yuv420p".into(), "-crf".into(), "30".into()]);
    } else if ext == "gif" || (ext != "mp4" && ext != "webm" && ext != "mov" && ext != "mkv" && spec.codec == 2) {
        args.extend(["-vf".into(), "split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse".into()]);
    } else {
        args.extend(["-c:v".into(), "libx264".into(), "-preset".into(), "veryfast".into(), "-pix_fmt".into(), "yuv420p".into(), "-crf".into(), "22".into(), "-movflags".into(), "+faststart".into()]);
    }
    if has_audio && ext != "gif" {
        args.extend(["-c:a".into(), "aac".into(), "-shortest".into()]);
    }
    args.push(out_path.to_str().unwrap_or("out.mp4").into());

    let mut child = Command::new("ffmpeg")
        .args(&args)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to launch ffmpeg: {}", e))?;

    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.wait();
        return Err("no ffmpeg stdin".into());
    };

    // Set up deterministic ECS world matching vm.rs
    let mut tables: HashMap<u32, EcsSoA> = HashMap::new();
    for td in &prog.ecs_tables {
        tables.insert(td.id, EcsSoA::new(td.id, td.cap.min(100_000)));
    }
    let mut tick_ops: Vec<(u32, u32)> = Vec::new();
    for s in &prog.stmts {
        match s.op.as_str() {
            "ef" if s.args.len() >= 4 => {
                let tid = s.args[0].as_i64().unwrap_or(0) as u32;
                let cnt = s.args[1].as_i64().unwrap_or(0).max(0) as usize;
                let sd = s.args[2].as_i64().unwrap_or(42) as u32;
                let mode = s.args[3].as_i64().unwrap_or(0) as u32;
                if let Some(tbl) = tables.get_mut(&tid) {
                    tbl.fill_procedural(cnt, sd ^ 42, mode);
                }
            }
            "eb" if s.args.len() >= 2 => {
                tick_ops.push((s.args[0].as_i64().unwrap_or(0) as u32, s.args[1].as_i64().unwrap_or(0) as u32));
            }
            _ => {}
        }
    }
    let (def_pos, def_tgt, fov_raw, near_p, far_p) = prog.camera.unwrap_or(([0.0, 14.0, 32.0], [0.0, 2.0, 0.0], 60.0, 0.5, 220.0));
    let fov_deg = if fov_raw.is_finite() { fov_raw.clamp(15.0, 130.0) } else { 60.0 };
    let light_dir = prog.lights.first().map(|l| norm3(l.pos)).unwrap_or_else(|| norm3([0.5, 0.9, 0.6]));
    let light_int = prog.lights.first().map(|l| if l.intensity.is_finite() { l.intensity.max(0.0) } else { 1.25 }).unwrap_or(1.25);
    let exposure = prog.shaders.first().map(|s| (s.exposure as f32 / 100.0).clamp(0.0, 16.0)).unwrap_or(1.15);
    let dt = 1.0f32 / spec.fps.max(1) as f32;

    let rgb_len = (spec.w as usize)
        .checked_mul(spec.h as usize)
        .and_then(|p| p.checked_mul(3))
        .ok_or("video frame buffer overflow")?;
    let mut rgb_buf = vec![0u8; rgb_len];
    for f in 0..spec.frames {
        let t_s = f as f32 * dt;
        for &(tid, op) in &tick_ops {
            if let Some(tbl) = tables.get_mut(&tid) {
                tbl.batch_update(op, dt, t_s);
            }
        }
        let (cpos, ctgt) = interp_cam(&spec.keyframes, def_pos, def_tgt, f as i32, spec.frames as i32);
        let fb = render_frame_pub(
            spec.w as usize, spec.h as usize, &tables, cpos, ctgt, fov_deg, near_p, far_p,
            light_dir, light_int, exposure, false, [0.5, 0.5, 1.0, 16.0, 1.0],
        );
        for (i, px) in fb.rgba.chunks_exact(4).enumerate() {
            rgb_buf[i * 3] = (px[0].clamp(0.0, 1.0) * 255.0) as u8;
            rgb_buf[i * 3 + 1] = (px[1].clamp(0.0, 1.0) * 255.0) as u8;
            rgb_buf[i * 3 + 2] = (px[2].clamp(0.0, 1.0) * 255.0) as u8;
        }
        if let Err(e) = stdin.write_all(&rgb_buf) {
            drop(stdin);
            let _ = child.wait();
            return Err(format!("ffmpeg write failed: {}", e));
        }
    }
    drop(stdin);
    let st = child.wait().map_err(|e| e.to_string())?;
    if !st.success() {
        return Err(format!("ffmpeg exited with status {}", st));
    }
    let bytes = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    Ok(format!(
        "{{\"ok\":true,\"module\":\"{}\",\"video\":\"{}\",\"bytes\":{},\"fps\":{},\"frames\":{},\"w\":{},\"h\":{},\"audio_muxed\":{},\"keyframes\":{}}}",
        crate::json_escape(&prog.header.id),
        crate::json_escape(&out_path.display().to_string()),
        bytes, spec.fps, spec.frames, spec.w, spec.h, has_audio, spec.keyframes.len()
    ))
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

/// Emit a Blender Cycles/EEVEE animated camera timeline script honoring `kf` & `rt` opcodes.
pub fn emit_blender_video_script(prog: &Program, out_mp4: &str) -> String {
    let spec = extract_video_spec(prog);
    let mut s = String::with_capacity(2048);
    let _ = writeln!(s, "# Generated by Facet++ — Blender Cycles Animated Video Script");
    let _ = writeln!(s, "import bpy, math");
    let _ = writeln!(s, "from mathutils import Vector");
    let _ = writeln!(s, "sc = bpy.context.scene");
    let _ = writeln!(s, "sc.render.engine = 'CYCLES'");
    let _ = writeln!(s, "sc.cycles.samples = {}", spec.rt_samples);
    let _ = writeln!(s, "sc.cycles.max_bounces = {}", spec.rt_bounces);
    let _ = writeln!(s, "sc.cycles.use_denoising = {}", if spec.rt_denoise { "True" } else { "False" });
    let _ = writeln!(s, "sc.render.resolution_x = {}", spec.w);
    let _ = writeln!(s, "sc.render.resolution_y = {}", spec.h);
    let _ = writeln!(s, "sc.render.fps = {}", spec.fps);
    let _ = writeln!(s, "sc.frame_start = 1");
    let _ = writeln!(s, "sc.frame_end = {}", spec.frames);
    let _ = writeln!(s, "sc.render.image_settings.file_format = 'FFMPEG'");
    let _ = writeln!(s, "sc.render.ffmpeg.format = 'MPEG4'");
    let _ = writeln!(s, "sc.render.ffmpeg.codec = 'H264'");
    let _ = writeln!(s, "sc.render.filepath = {}", py_quote(out_mp4));
    let _ = writeln!(s, "cam_d = bpy.data.cameras.new('FacetVideoCam')");
    let _ = writeln!(s, "cam = bpy.data.objects.new('FacetVideoCam', cam_d)");
    let _ = writeln!(s, "sc.collection.objects.link(cam)");
    let _ = writeln!(s, "sc.camera = cam");
    let ok_f = |v: f32, d: f32| if v.is_finite() { v } else { d };
    for kf in &spec.keyframes {
        let _ = writeln!(s, "cam.location = Vector(({:.3}, {:.3}, {:.3}))", ok_f(kf.pos[0], 0.0), -ok_f(kf.pos[2], 30.0), ok_f(kf.pos[1], 12.0));
        let _ = writeln!(s, "tgt = Vector(({:.3}, {:.3}, {:.3}))", ok_f(kf.tgt[0], 0.0), -ok_f(kf.tgt[2], 0.0), ok_f(kf.tgt[1], 2.0));
        let _ = writeln!(s, "cam.rotation_euler = (tgt - cam.location).to_track_quat('-Z', 'Y').to_euler()");
        let _ = writeln!(s, "cam.keyframe_insert('location', frame={})", kf.frame.max(1));
        let _ = writeln!(s, "cam.keyframe_insert('rotation_euler', frame={})", kf.frame.max(1));
    }
    let _ = writeln!(s, "bpy.ops.render.render(animation=True)");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::compile_source;

    #[test]
    fn test_emit_blender_video_script_escapes_path() {
        let prog = compile_source("vid", "m vid 1 16\nS 0 \"-\"\nan 24 48 320 180 0 0\n").unwrap();
        let py = emit_blender_video_script(&prog, "C:\\out's\\clip \"1\".mp4");
        assert!(py.contains("sc.render.filepath = \"C:\\\\out's\\\\clip \\\"1\\\".mp4\""));
        assert!(py.contains("FacetVideoCam"));
    }
}
