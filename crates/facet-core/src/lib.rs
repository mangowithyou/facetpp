pub mod ast;
pub mod checker;
pub mod codec;
pub mod diag;
pub mod emit;
pub mod export2d3d;
pub mod lexer_parser;
pub mod video;
pub mod vision;
pub mod vm;

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn base64_encode(input: &[u8]) -> String {
    const LUT: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for ch in input.chunks(3) {
        let b0 = ch[0] as u32;
        let b1 = if ch.len() > 1 { ch[1] as u32 } else { 0 };
        let b2 = if ch.len() > 2 { ch[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(LUT[((triple >> 18) & 0x3F) as usize] as char);
        out.push(LUT[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if ch.len() > 1 {
            LUT[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if ch.len() > 2 {
            LUT[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::compile_source;
    use crate::codec::{decode_gemb, encode_gemb, encode_gwasm, extract_gemb_from_gwasm};
    use crate::emit::emit_c11;
    use crate::export2d3d::emit_svg_from_program;
    use crate::vm::run_headless;

    #[test]
    fn test_crc32_known_vector() {
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn test_base64_known_vector() {
        assert_eq!(base64_encode(b"Facet++"), "RmFjZXQrKw==");
    }

    #[test]
    fn test_compile_and_gemb_roundtrip() {
        let src = "m rt_demo 1 16\nS 0 \"HI\"\nA 0 1024 0\na 0 0 i 4\nk 1 i 42\nwr 0 0 1\nrw 2 0 0\n";
        let prog = compile_source("test", src).expect("should compile");
        let bytes = encode_gemb(&prog);
        let decoded = decode_gemb(&bytes).expect("gemb decode");
        assert_eq!(decoded.header.id, "rt_demo");
        assert_eq!(decoded.arenas.len(), 1);
        assert_eq!(decoded.get_string(0), Some("HI"));
    }

    #[test]
    fn test_gemb_tamper_rejected() {
        let src = "m crc_demo 1 1\nA 0 256 0\n";
        let prog = compile_source("crc", src).unwrap();
        let mut bytes = encode_gemb(&prog);
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0xFF;
        assert!(decode_gemb(&bytes).is_err());
    }

    #[test]
    fn test_gwasm_roundtrip() {
        let src = "m wasm_demo 1 6\nA 0 512 0\n";
        let prog = compile_source("w", src).unwrap();
        let gemb = encode_gemb(&prog);
        let gwasm = encode_gwasm(&prog, &gemb);
        assert_eq!(&gwasm[0..4], b"\x00asm");
        let back = extract_gemb_from_gwasm(&gwasm).expect("extract gemb");
        assert_eq!(back, gemb);
    }

    #[test]
    fn test_arena_oob_detected() {
        let src = "m oob 1 1\nA 0 16 0\na 0 0 i 64\n";
        let errs = compile_source("oob", src).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ARENA_OOB"));
    }

    #[test]
    fn test_use_after_move_detected() {
        let src = "m uam 1 1\nA 0 256 0\na 0 0 i 4\nmv 1 0\nk 2 i 7\nwr 0 0 2\n";
        let errs = compile_source("uam", src).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_USE_AFTER_MOVE"));
    }

    #[test]
    fn test_borrow_alias_mut_detected() {
        let src = "m alias 1 1\nA 0 256 0\na 0 0 i 4\nbr 1 0\nk 2 i 9\nwr 0 0 2\n";
        let errs = compile_source("alias", src).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ALIAS_MUT"));
    }

    #[test]
    fn test_use_after_reset_detected() {
        let src = "m uar 1 1\nA 0 256 0\na 0 0 i 4\nrs 0\nrw 1 0 0\n";
        let errs = compile_source("uar", src).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_USE_AFTER_RESET"));
    }

    #[test]
    fn test_svg_v05_primitives_and_escaping() {
        let src = "m hud 1 16\nS 0 \"A < B & C\"\ncv 200 100 000000\nlg 0 0 200 100 000000 112233\nar 100 50 40 -90 180 2ed573 4\ntx 100 50 14 f5f6fa middle 0\n";
        let prog = compile_source("hud", src).unwrap();
        let svg = emit_svg_from_program(&prog).expect("svg emitted");
        assert!(svg.contains("<linearGradient"));
        assert!(svg.contains("A &lt; B &amp; C"));
        assert!(svg.contains(" A 40.00 40.00 "));
        assert_eq!(svg.matches("<rect width=\"100%\" height=\"100%\"").count(), 1);
    }

    #[test]
    fn test_vm_determinism_and_c11_emit() {
        let src = "m det 1 17\nA 0 65536 1\nE 0 32 0 5 p v h c k\net 60\nG 6 64 48 0\nef 0 8 7 0\nD 0 0 1 f\neb 0 0 0\ngo 0 0\nQ\n";
        let prog = compile_source("det", src).unwrap();
        let r1 = run_headless(&prog, 42, 4);
        let r2 = run_headless(&prog, 42, 4);
        let strip_ms = |s: &str| {
            if let Some(i) = s.find("\"sim_ms\":") {
                if let Some(c) = s[i..].find(',') {
                    return format!("{}{}", &s[..i], &s[i + c + 1..]);
                }
            }
            s.to_string()
        };
        assert_eq!(strip_ms(&r1.manifest_json), strip_ms(&r2.manifest_json));
        assert_eq!(r1.framebuffer.rgba, r2.framebuffer.rgba);
        let c = emit_c11(&prog);
        assert!(c.contains("int main("));
    }

    #[test]
    fn test_apply_patches_dedupes_duplicate_deletes() {
        use crate::diag::{apply_patches, Diagnostic, Patch};
        let mk = |line: usize| Diagnostic {
            err: "E_FORMAT".into(), sev: "error".into(), file: "t".into(),
            line, col: 1, tok: 0, byte: 0, op: "x".into(), id_kv: vec![],
            got: "".into(), want: "".into(),
            patch: Some(Patch { kind: "delete_line".into(), line, old: "".into(), new: "".into(), why: "".into() }),
        };
        let (out, n) = apply_patches("a\nb\nc\n", &[mk(2), mk(2)]);
        assert_eq!(n, 1);
        assert_eq!(out, "a\nc\n");
    }

    #[test]
    fn test_checker_rejects_negative_and_overflow_counts() {
        let neg_ecs = "m t 1 1\nA 0 4096 1\nE 0 16 0 -1 p\n";
        let errs = compile_source("neg_ecs", neg_ecs).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ARITY"));

        let huge_ffi = "m t 1 1\nF 0 0 i 9999999999\n";
        let errs = compile_source("huge_ffi", huge_ffi).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ARITY"));

        let huge_fn = "m t 1 1\nD 0 0 9999999999\nQ\n";
        let errs = compile_source("huge_fn", huge_fn).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ARITY"));

        let ovf_alloc = "m t 1 1\nA 0 4096 1\nD 0 0 0\na 0 0 l 9223372036854775807\nQ\n";
        let errs = compile_source("ovf_alloc", ovf_alloc).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ARENA_OOB" && d.got.contains("overflow")));

        let ovf_ecs = "m t 1 1\nA 0 4096 1\nE 0 9223372036854775807 0 1 p\n";
        let errs = compile_source("ovf_ecs", ovf_ecs).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ARENA_OOB" && d.got.contains("overflow")));
    }

    #[test]
    fn test_emit_c11_compute_masks_shifts_and_sizes_arenas() {
        let src = "m sh 1 1\nA 18 4096 1\nS 0 \"ok\"\nD 0 l 1 l\nk 1 l 1\nk 2 l 70\nshl 3 1 2\nshr 4 3 2\nps 9\nR 4\nQ\n";
        let prog = compile_source("sh", src).unwrap();
        let c = emit_c11(&prog);
        assert!(c.contains("g_arenas[19]"), "expected dynamic arena slot sizing");
        assert!(c.contains("& 63u"), "expected masked shift count");
        assert!(!c.contains("g_strs[9]"), "expected out-of-range string index omitted");
    }

    #[test]
    fn test_checker_rejects_ver_wrap_neg_cap_and_fixes_uam_patch() {
        let ver_wrap = "m t 65537 1\n";
        let errs = compile_source("vw", ver_wrap).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_SYNTAX" && d.got.contains("65537")));

        let neg_cap = "m t 1 1\nA 0 4096 1\nE 0 -5 0 1 p\n";
        let errs = compile_source("nc", neg_cap).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_SYNTAX" && d.got.contains("-5")));

        let oob_ecs = "m t 1 1\nA 0 16 1\nE 0 4 0 1 p\n";
        let errs = compile_source("oe", oob_ecs).unwrap_err();
        assert!(errs.iter().any(|d| d.err == "E_ARENA_OOB" && d.want == "bytes>=64"));

        let uam_wr = "m t 1 1\nA 0 256 0\na 0 0 i 4\nmv 1 0\nk 2 i 7\nwr 0 0 2\n";
        let errs = compile_source("uw", uam_wr).unwrap_err();
        let d = errs.iter().find(|d| d.err == "E_USE_AFTER_MOVE").unwrap();
        let p = d.patch.as_ref().unwrap();
        assert_eq!(p.old, "mv 1 0");
        assert_eq!(p.new, "cp 1 0");
    }

    #[test]
    fn test_shader_emit_clamps_params_and_sanitizes_comment() {
        use crate::ast::ShaderDecl;
        use crate::emit::{emit_glsl_frag, emit_glsl_vert, emit_wgsl};
        let src = "m sh_ok 1 1\n";
        let mut prog = compile_source("sh", src).unwrap();
        prog.header.id = "bad\nfloat inject = 1.0;".into();
        prog.shaders.push(ShaderDecl {
            id: 0,
            kind: 0,
            roughness: 500,
            metallic: -40,
            exposure: 99999,
            line: 1,
        });
        let wgsl = emit_wgsl(&prog);
        let vert = emit_glsl_vert(&prog);
        let frag = emit_glsl_frag(&prog);
        for txt in [&wgsl, &vert, &frag] {
            assert!(!txt.contains("\nfloat inject"), "newline escaped in shader comment");
        }
        assert!(wgsl.contains("mix(128.0, 4.0, 1.000)) * 0.080"));
        assert!(wgsl.contains("* 16.000;"));
        assert!(frag.contains("mix(128.0, 4.0, 1.000)) * 0.080"));
        assert!(frag.contains("* 16.000;"));
    }

    #[test]
    fn test_checker_r44_guards_lk_ep_ecs_gl_gc_gd() {
        let src = concat!(
            "m r44 1 1\n",
            "A 0 65536 1\n",
            "lk 0 -10\n",
            "E 0 4 0 1 p\n",
            "k 0 u 0\n",
            "k 1 f 1.0\n",
            "ep 0 0 z 1\n",
            "eg 2 99 0 p\n",
            "ek 99 0\n",
            "ec 3 99\n",
            "gl 0 0 nan 1.0 2.0 1.0\n",
            "gc 0.0 0.0 10.0 0.0 0.0 0.0 inf 0.1 100.0\n",
            "gd 0 0 -1 0 0\n",
        );
        let diags = compile_source("r44.fpp", src).expect_err("expected checker errors");
        assert!(diags.iter().any(|d| d.op == "lk" && d.err == "E_ARENA_OOB"));
        let ep_d = diags.iter().find(|d| d.op == "ep").expect("ep diag");
        assert_eq!(ep_d.err, "E_ECS_COL");
        assert!(ep_d.patch.is_none(), "invalid col must not emit broken E auto-patch");
        assert!(diags.iter().any(|d| d.op == "eg" && d.err == "E_ECS_UNKNOWN"));
        assert!(diags.iter().any(|d| d.op == "ek" && d.err == "E_ECS_UNKNOWN"));
        assert!(diags.iter().any(|d| d.op == "ec" && d.err == "E_ECS_UNKNOWN"));
        assert!(diags.iter().any(|d| d.op == "gl" && d.err == "E_SHADER_PARAM"));
        assert!(diags.iter().any(|d| d.op == "gc" && d.err == "E_SHADER_PARAM"));
        assert!(diags.iter().any(|d| d.op == "gd" && d.err == "E_VRAM_BUDGET"));
    }
}
