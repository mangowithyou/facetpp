use facet_core::checker::compile_source;
use facet_core::codec::{decode_gemb, extract_gemb_from_gwasm};
use facet_core::json_escape;
use facet_core::vision::{
    analyze_image, analyze_mesh, detect_contacts, diff_images, AabbItem, ImageBuffer, MeshData,
};
use facet_core::vm::run_headless;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process;
use std::process::Command;

fn load_any_image(path: &Path) -> Result<ImageBuffer, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "ppm" {
        return ImageBuffer::read_ppm(path);
    }
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tga") {
        return ImageBuffer::read_ppm(path);
    }
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("facet_vision_{}_{}.ppm", process::id(), n));
    let ok = if Command::new("magick").arg("-version").output().map(|o| o.status.success()).unwrap_or(false) {
        Command::new("magick").args([path.as_os_str(), tmp.as_os_str()]).status().map(|s| s.success()).unwrap_or(false)
    } else if Command::new("convert").arg("-version").output().map(|o| o.status.success()).unwrap_or(false) {
        Command::new("convert").args([path.as_os_str(), tmp.as_os_str()]).status().map(|s| s.success()).unwrap_or(false)
    } else {
        Command::new("ffmpeg")
            .args([OsStr::new("-hide_banner"), OsStr::new("-loglevel"), OsStr::new("error"), OsStr::new("-y"), OsStr::new("-i"), path.as_os_str(), OsStr::new("-f"), OsStr::new("image2"), tmp.as_os_str()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    if !ok {
        let _ = fs::remove_file(&tmp);
        return Err(format!("failed to decode '{}' (install ImageMagick or ffmpeg for PNG/JPG/WebP)", path.display()));
    }
    let res = ImageBuffer::read_ppm(&tmp);
    let _ = fs::remove_file(&tmp);
    res
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "usage: facet-vision <image <ppm|png|jpg|webp> | mesh <obj> | diff <a> <b> | scene <fpp|gpp|gemb|gwasm> [--frames N] | selftest>"
        );
        process::exit(2);
    }
    match args[1].as_str() {
        "image" => {
            let Some(arg2) = args.get(2) else {
                eprintln!("{{\"ok\":false,\"err\":\"usage: facet-vision image <ppm|png|jpg|webp>\"}}");
                process::exit(2);
            };
            let p = Path::new(arg2);
            let img = load_any_image(p).unwrap_or_else(|e| {
                eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e));
                process::exit(1);
            });
            let rep = analyze_image(&img);
            println!("{}", rep.to_json());
        }
        "mesh" => {
            let Some(arg2) = args.get(2) else {
                eprintln!("{{\"ok\":false,\"err\":\"usage: facet-vision mesh <obj> [--lod-ref N]\"}}");
                process::exit(2);
            };
            let p = Path::new(arg2);
            let mesh = MeshData::load_obj(0, p).unwrap_or_else(|e| {
                eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e));
                process::exit(1);
            });
            let lod_ref = args
                .windows(2)
                .find(|w| w[0] == "--lod-ref")
                .and_then(|w| w[1].parse().ok());
            let rep = analyze_mesh(&mesh, lod_ref);
            println!("{}", rep.to_json());
        }
        "diff" => {
            let (Some(arg2), Some(arg3)) = (args.get(2), args.get(3)) else {
                eprintln!("{{\"ok\":false,\"err\":\"usage: facet-vision diff <a.ppm|png|jpg> <b.ppm|png|jpg>\"}}");
                process::exit(2);
            };
            let a = load_any_image(Path::new(arg2))
                .unwrap_or_else(|e| {
                    eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e));
                    process::exit(1);
                });
            let b = load_any_image(Path::new(arg3))
                .unwrap_or_else(|e| {
                    eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e));
                    process::exit(1);
                });
            let rep = diff_images(&a, &b);
            println!("{}", rep.to_json());
        }
        "scene" => {
            let Some(arg2) = args.get(2) else {
                eprintln!("{{\"ok\":false,\"err\":\"usage: facet-vision scene <gpp|gemb|gwasm> [--frames N]\"}}");
                process::exit(2);
            };
            let p = Path::new(arg2);
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let prog = match ext.as_str() {
                "gemb" => {
                    let bytes = fs::read(p).unwrap_or_else(|e| {
                        eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()));
                        process::exit(1);
                    });
                    decode_gemb(&bytes).unwrap_or_else(|e| {
                        eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e));
                        process::exit(1);
                    })
                }
                "gwasm" => {
                    let bytes = fs::read(p).unwrap_or_else(|e| {
                        eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()));
                        process::exit(1);
                    });
                    let gemb = extract_gemb_from_gwasm(&bytes).unwrap_or_else(|e| {
                        eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e));
                        process::exit(1);
                    });
                    decode_gemb(&gemb).unwrap_or_else(|e| {
                        eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e));
                        process::exit(1);
                    })
                }
                _ => {
                    let src = fs::read_to_string(p).unwrap_or_else(|e| {
                        eprintln!("{{\"ok\":false,\"err\":\"{}\"}}", json_escape(&e.to_string()));
                        process::exit(1);
                    });
                    compile_source(&p.display().to_string(), &src).unwrap_or_else(|diags| {
                        eprintln!("{{\"ok\":false,\"err\":\"compile_failed\",\"diags\":{}}}", diags.len());
                        process::exit(1);
                    })
                }
            };
            let frames: usize = args
                .windows(2)
                .find(|w| w[0] == "--frames")
                .and_then(|w| w[1].parse::<usize>().ok())
                .unwrap_or(12)
                .clamp(1, 10_000);
            let res = run_headless(&prog, 42, frames);
            println!("{}", res.manifest_json);
        }
        "selftest" => {
            // 1. Dark + NaN shader image detection
            let mut dark = ImageBuffer::new(16, 16, [0.02, 0.02, 0.02, 1.0]);
            dark.set_pixel(4, 4, [f32::NAN, 0.0, 0.0, 1.0]);
            let dr = analyze_image(&dark);
            assert_eq!(dr.exposure_flag, "dark");
            assert_eq!(dr.nan_pixels, 1);

            // 2. Frame diff localization
            let mut f0 = ImageBuffer::new(32, 32, [0.2, 0.3, 0.4, 1.0]);
            let mut f1 = f0.clone();
            for y in 10..18 {
                for x in 12..20 {
                    f1.set_pixel(x, y, [0.9, 0.9, 0.2, 1.0]);
                }
            }
            let diff = diff_images(&f0, &f1);
            assert!(diff.mse > 0.01);
            assert_eq!(diff.changed_aabb, [12, 10, 19, 17]);
            let _ = &mut f0;

            // 3. Broken mesh detection (degenerate + non-manifold + flipped normal)
            let broken = MeshData {
                id: 1,
                verts: vec![
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [0.0, 0.0, 0.0],
                ],
                norms: vec![
                    [0.0, 0.0, -1.0],
                    [0.0, 0.0, -1.0],
                    [0.0, 0.0, -1.0],
                    [0.0, 0.0, -1.0],
                ],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.0, 0.0]],
                tris: vec![[0, 1, 2], [0, 3, 1]],
            };
            let mr = analyze_mesh(&broken, Some(4));
            assert!(!mr.watertight);
            assert!(mr.degen >= 1);
            assert!(mr.non_manifold >= 1);
            assert!(mr.flipped_norm >= 1);

            // 4. Pairwise AABB clipping + z-fighting
            let items = vec![
                AabbItem { id: 0, min: [0.0, 0.0, 0.0], max: [2.0, 2.0, 2.0] },
                AabbItem { id: 1, min: [1.5, 0.0, 0.0], max: [3.5, 2.0, 2.0] }, // clip d=0.5
                AabbItem { id: 2, min: [3.48, 0.0, 0.0], max: [5.0, 2.0, 2.0] }, // z_fight d=0.02
                AabbItem { id: 3, min: [10.0, 0.0, 0.0], max: [12.0, 2.0, 2.0] }, // clean
            ];
            let cr = detect_contacts(&items);
            assert_eq!(cr.clipping_pairs, 1);
            assert_eq!(cr.z_fight_pairs, 1);

            println!(
                "{{\"ok\":true,\"tests\":4,\"dark_flag\":\"{}\",\"nan_pixels\":{},\"diff_aabb\":[12,10,19,17],\"broken_mesh\":{},\"contacts\":{}}}",
                dr.exposure_flag,
                dr.nan_pixels,
                mr.to_json(),
                cr.to_json()
            );
        }
        other => {
            eprintln!("unknown subcommand {}", other);
            process::exit(2);
        }
    }
}
