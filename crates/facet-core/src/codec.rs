use crate::ast::*;
use crate::crc32_ieee;

const MAGIC: &[u8; 4] = b"GEMB";
const VERSION: u16 = 1;

fn put_u8(b: &mut Vec<u8>, v: u8) {
    b.push(v);
}
fn put_u16(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_i32(b: &mut Vec<u8>, v: i32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_i64(b: &mut Vec<u8>, v: i64) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_f32(b: &mut Vec<u8>, v: f32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_f64(b: &mut Vec<u8>, v: f64) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn put_str(b: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    put_u16(b, bytes.len() as u16);
    b.extend_from_slice(bytes);
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn u8(&mut self) -> Result<u8, String> {
        if self.pos >= self.data.len() {
            return Err("EOF reading u8".into());
        }
        let v = self.data[self.pos];
        self.pos += 1;
        Ok(v)
    }
    fn u16(&mut self) -> Result<u16, String> {
        if self.pos + 2 > self.data.len() {
            return Err("EOF reading u16".into());
        }
        let v = u16::from_le_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        Ok(v)
    }
    fn u32(&mut self) -> Result<u32, String> {
        if self.pos + 4 > self.data.len() {
            return Err("EOF reading u32".into());
        }
        let d = self.data;
        let p = self.pos;
        let v = u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]);
        self.pos += 4;
        Ok(v)
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }
    fn i64(&mut self) -> Result<i64, String> {
        if self.pos + 8 > self.data.len() {
            return Err("EOF reading i64".into());
        }
        let d = self.data;
        let p = self.pos;
        let v = i64::from_le_bytes([
            d[p], d[p + 1], d[p + 2], d[p + 3], d[p + 4], d[p + 5], d[p + 6], d[p + 7],
        ]);
        self.pos += 8;
        Ok(v)
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn f64(&mut self) -> Result<f64, String> {
        if self.pos + 8 > self.data.len() {
            return Err("EOF reading f64".into());
        }
        let d = self.data;
        let p = self.pos;
        let v = f64::from_le_bytes([
            d[p], d[p + 1], d[p + 2], d[p + 3], d[p + 4], d[p + 5], d[p + 6], d[p + 7],
        ]);
        self.pos += 8;
        Ok(v)
    }
    fn str(&mut self) -> Result<String, String> {
        let len = self.u16()? as usize;
        if self.pos + len > self.data.len() {
            return Err("EOF reading str".into());
        }
        let s = std::str::from_utf8(&self.data[self.pos..self.pos + len])
            .map_err(|e| e.to_string())?
            .to_string();
        self.pos += len;
        Ok(s)
    }
}

pub fn encode_gemb(prog: &Program) -> Vec<u8> {
    let mut body = Vec::with_capacity(512);
    put_str(&mut body, &prog.header.id);
    put_u32(&mut body, prog.fixed_hz);

    // GPU
    match prog.gpu {
        Some((b, w, h, fl)) => {
            put_u8(&mut body, 1);
            put_u8(&mut body, b);
            put_u32(&mut body, w);
            put_u32(&mut body, h);
            put_u32(&mut body, fl);
        }
        None => put_u8(&mut body, 0),
    }

    // Strings
    for (id, s) in &prog.strings {
        put_u32(&mut body, *id);
        put_str(&mut body, s);
    }

    // Arenas
    for a in &prog.arenas {
        put_u32(&mut body, a.id);
        put_u32(&mut body, a.bytes as u32);
        put_u8(&mut body, a.kind);
        put_u32(&mut body, a.budget_bytes.unwrap_or(0) as u32);
    }

    // ECS tables
    for t in &prog.ecs_tables {
        put_u32(&mut body, t.id);
        put_u32(&mut body, t.cap as u32);
        put_u32(&mut body, t.arena_id);
        put_u8(&mut body, t.cols.len() as u8);
        for &c in &t.cols {
            put_u8(&mut body, c as u8);
        }
    }

    // Meshes
    put_u16(&mut body, prog.meshes.len() as u16);
    for m in &prog.meshes {
        put_u32(&mut body, m.id);
        put_u8(&mut body, m.kind);
        put_u32(&mut body, m.arena_id);
        put_i32(&mut body, m.p0);
        put_i32(&mut body, m.p1);
        put_i32(&mut body, m.p2);
    }

    // Shaders
    put_u16(&mut body, prog.shaders.len() as u16);
    for s in &prog.shaders {
        put_u32(&mut body, s.id);
        put_u8(&mut body, s.kind);
        put_i32(&mut body, s.roughness);
        put_i32(&mut body, s.metallic);
        put_i32(&mut body, s.exposure);
    }

    // Lights
    put_u16(&mut body, prog.lights.len() as u16);
    for l in &prog.lights {
        put_u32(&mut body, l.id);
        put_u8(&mut body, l.kind);
        put_f32(&mut body, l.pos[0]);
        put_f32(&mut body, l.pos[1]);
        put_f32(&mut body, l.pos[2]);
        put_f32(&mut body, l.intensity);
    }

    // Camera
    match prog.camera {
        Some((pos, tgt, fov, near, far)) => {
            put_u8(&mut body, 1);
            for v in pos {
                put_f32(&mut body, v);
            }
            for v in tgt {
                put_f32(&mut body, v);
            }
            put_f32(&mut body, fov);
            put_f32(&mut body, near);
            put_f32(&mut body, far);
        }
        None => put_u8(&mut body, 0),
    }

    // Stream
    match &prog.stream {
        Some(sd) => {
            put_u8(&mut body, 1);
            put_u32(&mut body, sd.arena_id);
            put_i32(&mut body, sd.chunk_size);
            put_i32(&mut body, sd.grid_r);
            put_i32(&mut body, sd.lod_levels);
            put_i32(&mut body, sd.vram_mb);
        }
        None => put_u8(&mut body, 0),
    }

    // Batches
    put_u16(&mut body, prog.batches.len() as u16);
    for &(t, m, s) in &prog.batches {
        put_u32(&mut body, t);
        put_u32(&mut body, m);
        put_u32(&mut body, s);
    }

    // Instruction stream (exact replayable bytecode)
    put_u32(&mut body, prog.stmts.len() as u32);
    for st in &prog.stmts {
        put_str(&mut body, &st.op);
        put_u8(&mut body, st.args.len() as u8);
        for a in &st.args {
            match a {
                Atom::Int(v) => {
                    put_u8(&mut body, 0);
                    put_i64(&mut body, *v);
                }
                Atom::Float(v) => {
                    put_u8(&mut body, 1);
                    put_f64(&mut body, *v);
                }
                Atom::Ident(s) => {
                    put_u8(&mut body, 2);
                    put_str(&mut body, s);
                }
                Atom::Str(s) => {
                    put_u8(&mut body, 3);
                    put_str(&mut body, s);
                }
            }
        }
    }

    let mut out = Vec::with_capacity(24 + body.len() + 4);
    out.extend_from_slice(MAGIC);
    put_u16(&mut out, VERSION);
    put_u16(&mut out, prog.header.flags);
    put_u32(&mut out, prog.caps);
    put_u16(&mut out, prog.strings.len() as u16);
    put_u16(&mut out, prog.arenas.len() as u16);
    put_u16(&mut out, prog.ecs_tables.len() as u16);
    put_u16(&mut out, prog.fns.len() as u16);
    put_u32(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    let crc = crc32_ieee(&out);
    put_u32(&mut out, crc);
    out
}

pub fn decode_gemb(data: &[u8]) -> Result<Program, String> {
    if data.len() < 28 {
        return Err("GEMB bundle too short".into());
    }
    if &data[0..4] != MAGIC {
        return Err("Invalid GEMB magic".into());
    }
    let n = data.len();
    let stored_crc = u32::from_le_bytes([data[n - 4], data[n - 3], data[n - 2], data[n - 1]]);
    let calc_crc = crc32_ieee(&data[..data.len() - 4]);
    if stored_crc != calc_crc {
        return Err(format!("CRC32 mismatch: got {:08x} want {:08x}", calc_crc, stored_crc));
    }

    let mut r = Reader {
        data: &data[..data.len() - 4],
        pos: 4,
    };
    let ver = r.u16()?;
    if ver != VERSION {
        return Err(format!("Unsupported GEMB version {}", ver));
    }
    let flags = r.u16()?;
    let caps = r.u32()?;
    let n_str = r.u16()? as usize;
    let n_arena = r.u16()? as usize;
    let n_tbl = r.u16()? as usize;
    let _n_fn = r.u16()?;
    let _body_len = r.u32()?;

    let mod_id = r.str()?;
    let fixed_hz = r.u32()?;
    let gpu = if r.u8()? != 0 {
        Some((r.u8()?, r.u32()?, r.u32()?, r.u32()?))
    } else {
        None
    };

    let mut strings = Vec::with_capacity(n_str);
    for _ in 0..n_str {
        strings.push((r.u32()?, r.str()?));
    }
    let mut arenas = Vec::with_capacity(n_arena);
    for _ in 0..n_arena {
        let id = r.u32()?;
        let bytes = r.u32()? as usize;
        let kind = r.u8()?;
        let b = r.u32()? as usize;
        arenas.push(ArenaDecl {
            id,
            bytes,
            kind,
            budget_bytes: if b > 0 { Some(b) } else { None },
            line: 0,
        });
    }
    let mut ecs_tables = Vec::with_capacity(n_tbl);
    for _ in 0..n_tbl {
        let id = r.u32()?;
        let cap = r.u32()? as usize;
        let arena_id = r.u32()?;
        let nc = r.u8()? as usize;
        let mut cols = Vec::with_capacity(nc);
        for _ in 0..nc {
            cols.push(r.u8()? as char);
        }
        ecs_tables.push(EcsTableDecl {
            id,
            cap,
            arena_id,
            cols,
            line: 0,
        });
    }
    let n_mesh = r.u16()? as usize;
    let mut meshes = Vec::with_capacity(n_mesh);
    for _ in 0..n_mesh {
        meshes.push(MeshDecl {
            id: r.u32()?,
            kind: r.u8()?,
            arena_id: r.u32()?,
            p0: r.i32()?,
            p1: r.i32()?,
            p2: r.i32()?,
        });
    }
    let n_shd = r.u16()? as usize;
    let mut shaders = Vec::with_capacity(n_shd);
    for _ in 0..n_shd {
        shaders.push(ShaderDecl {
            id: r.u32()?,
            kind: r.u8()?,
            roughness: r.i32()?,
            metallic: r.i32()?,
            exposure: r.i32()?,
            line: 0,
        });
    }
    let n_light = r.u16()? as usize;
    let mut lights = Vec::with_capacity(n_light);
    for _ in 0..n_light {
        lights.push(LightDecl {
            id: r.u32()?,
            kind: r.u8()?,
            pos: [r.f32()?, r.f32()?, r.f32()?],
            intensity: r.f32()?,
        });
    }
    let camera = if r.u8()? != 0 {
        Some((
            [r.f32()?, r.f32()?, r.f32()?],
            [r.f32()?, r.f32()?, r.f32()?],
            r.f32()?,
            r.f32()?,
            r.f32()?,
        ))
    } else {
        None
    };
    let stream = if r.u8()? != 0 {
        Some(StreamDecl {
            arena_id: r.u32()?,
            chunk_size: r.i32()?,
            grid_r: r.i32()?,
            lod_levels: r.i32()?,
            vram_mb: r.i32()?,
        })
    } else {
        None
    };
    let n_batch = r.u16()? as usize;
    let mut batches = Vec::with_capacity(n_batch);
    for _ in 0..n_batch {
        batches.push((r.u32()?, r.u32()?, r.u32()?));
    }
    let n_stmt = r.u32()? as usize;
    let mut stmts = Vec::with_capacity(n_stmt);
    for idx in 0..n_stmt {
        let op = r.str()?;
        let na = r.u8()? as usize;
        let mut args = Vec::with_capacity(na);
        for _ in 0..na {
            let tag = r.u8()?;
            args.push(match tag {
                0 => Atom::Int(r.i64()?),
                1 => Atom::Float(r.f64()?),
                2 => Atom::Ident(r.str()?),
                3 => Atom::Str(r.str()?),
                _ => return Err(format!("Bad atom tag {}", tag)),
            });
        }
        stmts.push(RawStmt {
            op,
            args,
            span: Span {
                line: idx + 1,
                col: 1,
                tok: 0,
                byte: 0,
                raw_line: String::new(),
            },
        });
    }

    Ok(Program {
        header: ModuleHeader {
            id: mod_id,
            version: ver,
            flags,
        },
        caps,
        cap_line: None,
        strings,
        arenas,
        ecs_tables,
        fixed_hz,
        gpu,
        meshes,
        shaders,
        lights,
        camera,
        stream,
        batches,
        ffi_imports: vec![],
        ffi_exports: vec![],
        fns: vec![],
        stmts,
    })
}

fn leb_u32(out: &mut Vec<u8>, mut val: u32) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn leb_i32(out: &mut Vec<u8>, mut val: i32) {
    loop {
        let byte = (val & 0x7f) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if done {
            out.push(byte);
            break;
        } else {
            out.push(byte | 0x80);
        }
    }
}

fn wasm_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    leb_u32(out, payload.len() as u32);
    out.extend_from_slice(payload);
}

/// Emit a 100% valid WebAssembly v1 module (`.gwasm`) exporting:
/// - `memory` (1 page = 64 KiB)
/// - `gem_version() -> i32`
/// - `gem_caps() -> i32`
/// - `gem_tick_hash(seed: i32, steps: i32) -> i32` (deterministic xorshift32 loop in native WASM ops)
/// And embedding the full `.gemb` payload inside custom section `"gempp.gemb"`.
pub fn encode_gwasm(prog: &Program, gemb: &[u8]) -> Vec<u8> {
    let mut wasm = Vec::with_capacity(128 + gemb.len());
    wasm.extend_from_slice(b"\0asm\x01\x00\x00\x00");

    // Section 1: Type section (2 types: ()->i32, (i32,i32)->i32)
    let mut s_type = Vec::new();
    leb_u32(&mut s_type, 2);
    s_type.extend_from_slice(&[0x60, 0x00, 0x01, 0x7F]); // () -> i32
    s_type.extend_from_slice(&[0x60, 0x02, 0x7F, 0x7F, 0x01, 0x7F]); // (i32,i32) -> i32
    wasm_section(&mut wasm, 1, &s_type);

    // Section 3: Function section (3 funcs: type 0, type 0, type 1)
    let mut s_fn = Vec::new();
    leb_u32(&mut s_fn, 3);
    s_fn.extend_from_slice(&[0, 0, 1]);
    wasm_section(&mut wasm, 3, &s_fn);

    // Section 5: Memory section (1 mem, min=1 page)
    let mut s_mem = Vec::new();
    leb_u32(&mut s_mem, 1);
    s_mem.extend_from_slice(&[0x00, 0x01]);
    wasm_section(&mut wasm, 5, &s_mem);

    // Section 7: Export section
    let mut s_exp = Vec::new();
    leb_u32(&mut s_exp, 4);
    let write_exp = |buf: &mut Vec<u8>, name: &str, kind: u8, idx: u32| {
        leb_u32(buf, name.len() as u32);
        buf.extend_from_slice(name.as_bytes());
        buf.push(kind);
        leb_u32(buf, idx);
    };
    write_exp(&mut s_exp, "memory", 0x02, 0);
    write_exp(&mut s_exp, "gem_version", 0x00, 0);
    write_exp(&mut s_exp, "gem_caps", 0x00, 1);
    write_exp(&mut s_exp, "gem_tick_hash", 0x00, 2);
    wasm_section(&mut wasm, 7, &s_exp);

    // Section 10: Code section
    let mut s_code = Vec::new();
    leb_u32(&mut s_code, 3);

    // fn 0: gem_version() -> 1
    let mut f0 = vec![0x00, 0x41]; // 0 locals, i32.const
    leb_i32(&mut f0, prog.header.version as i32);
    f0.push(0x0B);
    leb_u32(&mut s_code, f0.len() as u32);
    s_code.extend_from_slice(&f0);

    // fn 1: gem_caps() -> prog.caps as i32
    let mut f1 = vec![0x00, 0x41];
    leb_i32(&mut f1, prog.caps as i32);
    f1.push(0x0B);
    leb_u32(&mut s_code, f1.len() as u32);
    s_code.extend_from_slice(&f1);

    // fn 2: gem_tick_hash(seed: local 0, steps: local 1) -> i32
    // local 2: i32 counter; xorshift32: x ^= x<<13; x ^= x>>17 (u); x ^= x<<5;
    let mut f2 = Vec::new();
    f2.extend_from_slice(&[0x01, 0x01, 0x7F]); // 1 local group: 1x i32 (local 2)
    // ensure seed != 0: if seed == 0 { seed = 2463534242 }
    f2.extend_from_slice(&[0x20, 0x00, 0x45, 0x04, 0x40]); // local.get 0, i32.eqz, if void
    f2.push(0x41);
    leb_i32(&mut f2, 0x6D2B_79F5u32 as i32);
    f2.extend_from_slice(&[0x21, 0x00, 0x0B]); // local.set 0, end
    // counter = 0
    f2.extend_from_slice(&[0x41, 0x00, 0x21, 0x02]);
    // block { loop { br_if(counter >= steps) -> break; xorshift; counter++; br loop; } }
    f2.extend_from_slice(&[0x02, 0x40, 0x03, 0x40]);
    f2.extend_from_slice(&[0x20, 0x02, 0x20, 0x01, 0x4E, 0x0D, 0x01]); // ge_s, br_if 1
    // x ^= x << 13
    f2.extend_from_slice(&[0x20, 0x00, 0x20, 0x00, 0x41, 13, 0x74, 0x73, 0x21, 0x00]);
    // x ^= x >>u 17
    f2.extend_from_slice(&[0x20, 0x00, 0x20, 0x00, 0x41, 17, 0x76, 0x73, 0x21, 0x00]);
    // x ^= x << 5
    f2.extend_from_slice(&[0x20, 0x00, 0x20, 0x00, 0x41, 5, 0x74, 0x73, 0x21, 0x00]);
    // counter += 1
    f2.extend_from_slice(&[0x20, 0x02, 0x41, 0x01, 0x6A, 0x21, 0x02]);
    f2.extend_from_slice(&[0x0C, 0x00, 0x0B, 0x0B]); // br 0, end loop, end block
    f2.extend_from_slice(&[0x20, 0x00, 0x0B]); // return seed, end fn
    leb_u32(&mut s_code, f2.len() as u32);
    s_code.extend_from_slice(&f2);

    wasm_section(&mut wasm, 10, &s_code);

    // Section 0: Custom section "gempp.gemb"
    let mut s_cust = Vec::new();
    let cname = "gempp.gemb";
    leb_u32(&mut s_cust, cname.len() as u32);
    s_cust.extend_from_slice(cname.as_bytes());
    s_cust.extend_from_slice(gemb);
    wasm_section(&mut wasm, 0, &s_cust);

    wasm
}

/// Extract embedded `.gemb` payload from a `.gwasm` binary if present.
pub fn extract_gemb_from_gwasm(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 8 || &data[0..4] != b"\0asm" {
        return Err("Not a valid WASM binary".into());
    }
    let mut pos = 8usize;
    let read_leb = |d: &[u8], p: &mut usize| -> Result<u32, String> {
        let mut res = 0u32;
        let mut shift = 0u32;
        loop {
            if *p >= d.len() {
                return Err("EOF in LEB128".into());
            }
            let b = d[*p];
            *p += 1;
            res |= ((b & 0x7f) as u32) << shift;
            if (b & 0x80) == 0 {
                return Ok(res);
            }
            shift += 7;
        }
    };
    while pos < data.len() {
        let sec_id = data[pos];
        pos += 1;
        let sec_len = read_leb(data, &mut pos)? as usize;
        if pos + sec_len > data.len() {
            return Err("Truncated WASM section".into());
        }
        if sec_id == 0 {
            let mut np = pos;
            let name_len = read_leb(data, &mut np)? as usize;
            if np + name_len <= pos + sec_len {
                let name = std::str::from_utf8(&data[np..np + name_len]).unwrap_or("");
                if name == "gempp.gemb" {
                    return Ok(data[np + name_len..pos + sec_len].to_vec());
                }
            }
        }
        pos += sec_len;
    }
    Err("Custom section gempp.gemb not found".into())
}
