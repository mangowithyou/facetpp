use crate::ast::*;
use crate::vision::{
    analyze_image, analyze_mesh, detect_contacts, diff_images, AabbItem, DiffReport, ImageBuffer,
    MeshData,
};
use std::collections::HashMap;
use std::time::Instant;

fn xorshift32(st: &mut u32) -> u32 {
    let mut x = if *st == 0 { 0x6D2B_79F5 } else { *st };
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *st = x;
    x
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt();
    if l < 1e-6 {
        [0.0, 1.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

#[derive(Clone, Debug)]
pub struct EcsSoA {
    pub id: u32,
    pub cap: usize,
    pub alive: Vec<bool>,
    pub pos: Vec<[f32; 3]>,
    pub vel: Vec<[f32; 3]>,
    pub rot: Vec<[f32; 3]>,
    pub scale: Vec<[f32; 3]>,
    pub half_ext: Vec<[f32; 3]>,
    pub color: Vec<[f32; 4]>,
    pub kind: Vec<u32>,
    pub flags: Vec<u32>,
    pub energy: Vec<f32>,
    pub mesh: Vec<u32>,
    pub chunk: Vec<u32>,
    pub dirty_delta: u32,
}

impl EcsSoA {
    pub fn new(id: u32, cap: usize) -> Self {
        Self {
            id,
            cap,
            alive: vec![false; cap],
            pos: vec![[0.0; 3]; cap],
            vel: vec![[0.0; 3]; cap],
            rot: vec![[0.0; 3]; cap],
            scale: vec![[1.0; 3]; cap],
            half_ext: vec![[0.8, 0.6, 1.2]; cap],
            color: vec![[0.6, 0.7, 0.9, 1.0]; cap],
            kind: vec![0; cap],
            flags: vec![0; cap],
            energy: vec![1.0; cap],
            mesh: vec![0; cap],
            chunk: vec![0; cap],
            dirty_delta: 0,
        }
    }

    pub fn try_spawn(&mut self, kind: u32) -> Option<u32> {
        for i in 0..self.cap {
            if !self.alive[i] {
                self.alive[i] = true;
                self.kind[i] = kind;
                self.dirty_delta += 1;
                return Some(i as u32);
            }
        }
        None
    }

    pub fn spawn(&mut self, kind: u32) -> u32 {
        self.try_spawn(kind).unwrap_or(0)
    }

    pub fn active_count(&self) -> usize {
        self.alive.iter().filter(|&&a| a).count()
    }

    pub fn fill_procedural(&mut self, n: usize, seed: u32, mode: u32) {
        let mut rng = seed ^ (mode.wrapping_mul(0x9E37_79B9));
        let count = n.min(self.cap);
        for _ in 0..count {
            let Some(idx_u) = self.try_spawn(mode) else {
                break;
            };
            let idx = idx_u as usize;
            let r0 = (xorshift32(&mut rng) % 1000) as f32 / 1000.0;
            let r1 = (xorshift32(&mut rng) % 1000) as f32 / 1000.0;
            let r2 = (xorshift32(&mut rng) % 1000) as f32 / 1000.0;
            match mode {
                0 => {
                    // city_vehicles spaced on lanes to avoid spawning inside each other
                    let lane = (idx % 6) as f32;
                    let slot = (idx / 6) as f32;
                    let x = -20.0 + lane * 8.0 + (r0 - 0.5) * 0.4;
                    let z = -28.0 + slot * 7.5 + (r1 - 0.5) * 0.4;
                    self.pos[idx] = [x, 0.75, z];
                    let dir = if (idx % 2) == 0 { 1.0 } else { -1.0 };
                    self.vel[idx] = [0.0, 0.0, dir * (4.0 + r2 * 6.0)];
                    self.scale[idx] = [1.6, 0.8, 3.0];
                    self.half_ext[idx] = [0.85, 0.45, 1.55];
                    self.color[idx] = [
                        0.25 + 0.7 * r0,
                        0.30 + 0.6 * r1,
                        0.45 + 0.5 * r2,
                        1.0,
                    ];
                }
                1 => {
                    // npcs_grid
                    let cols = 8usize;
                    let gx = (idx % cols) as f32;
                    let gz = (idx / cols) as f32;
                    self.pos[idx] = [-16.0 + gx * 4.5, 0.9, -16.0 + gz * 4.5];
                    self.vel[idx] = [(r0 - 0.5) * 1.4, 0.0, (r1 - 0.5) * 1.4];
                    self.scale[idx] = [0.55, 1.7, 0.55];
                    self.half_ext[idx] = [0.3, 0.85, 0.3];
                    self.color[idx] = [0.9, 0.55 + 0.35 * r1, 0.25 + 0.5 * r2, 1.0];
                }
                2 => {
                    // city_blocks / towers on outer perimeter
                    let ang = (idx as f32 / count.max(1) as f32) * std::f32::consts::TAU;
                    let rad = 24.0 + (idx % 3) as f32 * 9.0;
                    let h = 8.0 + r1 * 18.0;
                    self.pos[idx] = [ang.cos() * rad, h * 0.5, ang.sin() * rad];
                    self.vel[idx] = [0.0, 0.0, 0.0];
                    self.scale[idx] = [4.5, h, 4.5];
                    self.half_ext[idx] = [2.25, h * 0.5, 2.25];
                    self.color[idx] = [0.22 + 0.2 * r0, 0.28 + 0.2 * r1, 0.38 + 0.25 * r2, 1.0];
                }
                3 => {
                    // terrain_tiles
                    let side = (count as f32).sqrt().ceil().max(1.0) as usize;
                    let gx = (idx % side) as f32 - side as f32 * 0.5;
                    let gz = (idx / side) as f32 - side as f32 * 0.5;
                    self.pos[idx] = [gx * 16.0, -0.5, gz * 16.0];
                    self.scale[idx] = [15.5, 1.0, 15.5];
                    self.half_ext[idx] = [7.75, 0.5, 7.75];
                    self.color[idx] = [0.18 + 0.08 * r0, 0.24 + 0.1 * r1, 0.20 + 0.06 * r2, 1.0];
                }
                4 | _ => {
                    // sparkles_ring around cursor
                    let ang = (idx as f32 / count.max(1) as f32) * std::f32::consts::TAU;
                    let rad = 1.8 + r0 * 2.2;
                    self.pos[idx] = [ang.cos() * rad, ang.sin() * rad, 0.0];
                    self.vel[idx] = [-ang.sin() * 2.0, ang.cos() * 2.0, 0.0];
                    self.scale[idx] = [0.35, 0.35, 0.35];
                    self.half_ext[idx] = [0.18, 0.18, 0.18];
                    self.color[idx] = [0.35 + 0.55 * r0, 0.65 + 0.35 * r1, 1.0, 0.95];
                }
            }
        }
    }

    pub fn batch_update(&mut self, op: u32, dt: f32, time_s: f32) {
        for i in 0..self.cap {
            if !self.alive[i] {
                continue;
            }
            match op {
                0 => {
                    // integrate pos += vel * dt
                    let dx = self.vel[i][0] * dt;
                    let dy = self.vel[i][1] * dt;
                    let dz = self.vel[i][2] * dt;
                    if dx.abs() + dy.abs() + dz.abs() > 1e-6 {
                        self.pos[i][0] += dx;
                        self.pos[i][1] += dy;
                        self.pos[i][2] += dz;
                        self.dirty_delta += 1;
                    }
                }
                1 => {
                    // gravity
                    self.vel[i][1] -= 9.81 * dt;
                }
                2 => {
                    // ground clamp
                    let gy = self.half_ext[i][1];
                    if self.pos[i][1] < gy {
                        self.pos[i][1] = gy;
                        self.vel[i][1] = 0.0;
                    }
                }
                3 => {
                    // city bounds wrap
                    if self.pos[i][2] > 30.0 {
                        self.pos[i][2] = -30.0;
                    } else if self.pos[i][2] < -30.0 {
                        self.pos[i][2] = 30.0;
                    }
                    if self.pos[i][0] > 30.0 {
                        self.pos[i][0] = -30.0;
                    } else if self.pos[i][0] < -30.0 {
                        self.pos[i][0] = 30.0;
                    }
                }
                4 => {
                    // hover bob
                    self.pos[i][1] += (time_s * 3.0 + i as f32 * 0.5).sin() * 0.015;
                    self.dirty_delta += 1;
                }
                5 | _ => {
                    // orbit sparkle
                    let ang = time_s * 2.2 + (i as f32) * 0.45;
                    let rad = 2.0 + (i % 4) as f32 * 0.65;
                    self.pos[i][0] = ang.cos() * rad;
                    self.pos[i][1] = ang.sin() * rad;
                    self.pos[i][2] = (ang * 1.7).sin() * 0.5;
                    self.dirty_delta += 1;
                }
            }
        }
    }
}

pub fn make_procedural_mesh(decl: &MeshDecl) -> MeshData {
    let segs = decl.p0.clamp(6, 48) as usize;
    match decl.kind {
        2 => make_cylinder(decl.id, segs.max(8), 0.5, 1.4),
        3 => make_uv_sphere(decl.id, segs.max(10), (segs / 2).max(6), 0.7),
        8 => make_torus(decl.id, segs.max(12), 10, 0.7, 0.24),
        9 => make_cone(decl.id, segs.max(8), 0.5, 1.2),
        10 => make_mascot_shell(decl.id),
        _ => {
            // Watertight closed indexed prism (box, terrain slab, city tower, vehicle hull, npc proxy, cursor shard)
            let (sx, sy, sz) = match decl.kind {
                0 => (1.0f32, 1.0f32, 1.0f32),
                1 => (20.0f32, 0.4f32, 20.0f32),
                4 => (2.2f32, 8.0f32, 2.2f32),
                5 => (0.9f32, 0.5f32, 1.8f32),
                6 => (0.35f32, 0.9f32, 0.35f32),
                7 => (0.3f32, 0.6f32, 0.15f32),
                _ => (1.0f32, 1.0f32, 1.0f32),
            };
            let hx = sx * 0.5;
            let hy = sy * 0.5;
            let hz = sz * 0.5;
            let verts = vec![
                [-hx, -hy, -hz],
                [hx, -hy, -hz],
                [hx, hy, -hz],
                [-hx, hy, -hz],
                [-hx, -hy, hz],
                [hx, -hy, hz],
                [hx, hy, hz],
                [-hx, hy, hz],
            ];
            let norms: Vec<[f32; 3]> = verts.iter().map(|&v| norm3(v)).collect();
            let uvs = vec![
                [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0],
                [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0],
            ];
            let tris = vec![
                [0, 2, 1], [0, 3, 2],
                [4, 5, 6], [4, 6, 7],
                [0, 4, 7], [0, 7, 3],
                [1, 2, 6], [1, 6, 5],
                [3, 7, 6], [3, 6, 2],
                [0, 1, 5], [0, 5, 4],
            ];
            MeshData { id: decl.id, verts, norms, uvs, tris }
        }
    }
}

fn make_cylinder(id: u32, segs: usize, radius: f32, height: f32) -> MeshData {
    let hy = height * 0.5;
    let mut verts = Vec::with_capacity(segs * 2 + 2);
    let mut norms = Vec::with_capacity(segs * 2 + 2);
    let mut uvs = Vec::with_capacity(segs * 2 + 2);
    for i in 0..segs {
        let a = i as f32 / segs as f32 * std::f32::consts::TAU;
        let (s, c) = (a.sin(), a.cos());
        verts.push([c * radius, -hy, s * radius]);
        norms.push([c, 0.0, s]);
        uvs.push([i as f32 / segs as f32, 0.0]);
    }
    for i in 0..segs {
        let a = i as f32 / segs as f32 * std::f32::consts::TAU;
        let (s, c) = (a.sin(), a.cos());
        verts.push([c * radius, hy, s * radius]);
        norms.push([c, 0.0, s]);
        uvs.push([i as f32 / segs as f32, 1.0]);
    }
    let bot_c = verts.len() as u32;
    verts.push([0.0, -hy, 0.0]); norms.push([0.0, -1.0, 0.0]); uvs.push([0.5, 0.5]);
    let top_c = verts.len() as u32;
    verts.push([0.0, hy, 0.0]); norms.push([0.0, 1.0, 0.0]); uvs.push([0.5, 0.5]);
    let mut tris = Vec::new();
    for i in 0..segs {
        let ni = (i + 1) % segs;
        let b0 = i as u32; let b1 = ni as u32;
        let t0 = (segs + i) as u32; let t1 = (segs + ni) as u32;
        tris.push([b0, t0, t1]);
        tris.push([b0, t1, b1]);
        tris.push([bot_c, b0, b1]);
        tris.push([top_c, t1, t0]);
    }
    MeshData { id, verts, norms, uvs, tris }
}

fn make_cone(id: u32, segs: usize, radius: f32, height: f32) -> MeshData {
    let mut verts = Vec::with_capacity(segs + 2);
    let mut norms = Vec::with_capacity(segs + 2);
    let mut uvs = Vec::with_capacity(segs + 2);
    for i in 0..segs {
        let a = i as f32 / segs as f32 * std::f32::consts::TAU;
        verts.push([a.cos() * radius, 0.0, a.sin() * radius]);
        norms.push(norm3([a.cos(), 0.4, a.sin()]));
        uvs.push([i as f32 / segs as f32, 0.0]);
    }
    let base_c = verts.len() as u32;
    verts.push([0.0, 0.0, 0.0]); norms.push([0.0, -1.0, 0.0]); uvs.push([0.5, 0.5]);
    let apex = verts.len() as u32;
    verts.push([0.0, height, 0.0]); norms.push([0.0, 1.0, 0.0]); uvs.push([0.5, 1.0]);
    let mut tris = Vec::new();
    for i in 0..segs {
        let ni = (i + 1) % segs;
        tris.push([i as u32, apex, ni as u32]);
        tris.push([base_c, i as u32, ni as u32]);
    }
    MeshData { id, verts, norms, uvs, tris }
}

fn make_uv_sphere(id: u32, segs: usize, rings: usize, radius: f32) -> MeshData {
    let mut verts = Vec::new();
    let mut norms = Vec::new();
    let mut uvs = Vec::new();
    let bot = 0u32;
    verts.push([0.0, -radius, 0.0]); norms.push([0.0, -1.0, 0.0]); uvs.push([0.5, 0.0]);
    for r in 1..rings {
        let phi = -std::f32::consts::FRAC_PI_2 + (r as f32 / rings as f32) * std::f32::consts::PI;
        let (sp, cp) = (phi.sin(), phi.cos());
        for s in 0..segs {
            let th = (s as f32 / segs as f32) * std::f32::consts::TAU;
            let n = [th.cos() * cp, sp, th.sin() * cp];
            verts.push([n[0] * radius, n[1] * radius, n[2] * radius]);
            norms.push(n);
            uvs.push([s as f32 / segs as f32, r as f32 / rings as f32]);
        }
    }
    let top = verts.len() as u32;
    verts.push([0.0, radius, 0.0]); norms.push([0.0, 1.0, 0.0]); uvs.push([0.5, 1.0]);
    let mut tris = Vec::new();
    for s in 0..segs {
        let ns = (s + 1) % segs;
        tris.push([bot, 1 + s as u32, 1 + ns as u32]);
    }
    for r in 0..(rings - 2) {
        let row0 = 1 + r * segs;
        let row1 = 1 + (r + 1) * segs;
        for s in 0..segs {
            let ns = (s + 1) % segs;
            let a = (row0 + s) as u32; let b = (row0 + ns) as u32;
            let c = (row1 + ns) as u32; let d = (row1 + s) as u32;
            tris.push([a, d, c]);
            tris.push([a, c, b]);
        }
    }
    let last_row = 1 + (rings - 2) * segs;
    for s in 0..segs {
        let ns = (s + 1) % segs;
        tris.push([top, (last_row + ns) as u32, (last_row + s) as u32]);
    }
    MeshData { id, verts, norms, uvs, tris }
}

fn make_torus(id: u32, maj_segs: usize, min_segs: usize, r_maj: f32, r_min: f32) -> MeshData {
    let mut verts = Vec::with_capacity(maj_segs * min_segs);
    let mut norms = Vec::with_capacity(maj_segs * min_segs);
    let mut uvs = Vec::with_capacity(maj_segs * min_segs);
    for i in 0..maj_segs {
        let u = i as f32 / maj_segs as f32 * std::f32::consts::TAU;
        let (cu, su) = (u.cos(), u.sin());
        for j in 0..min_segs {
            let v = j as f32 / min_segs as f32 * std::f32::consts::TAU;
            let (cv, sv) = (v.cos(), v.sin());
            let x = (r_maj + r_min * cv) * cu;
            let y = r_min * sv;
            let z = (r_maj + r_min * cv) * su;
            verts.push([x, y, z]);
            norms.push(norm3([cv * cu, sv, cv * su]));
            uvs.push([i as f32 / maj_segs as f32, j as f32 / min_segs as f32]);
        }
    }
    let mut tris = Vec::with_capacity(maj_segs * min_segs * 2);
    for i in 0..maj_segs {
        let ni = (i + 1) % maj_segs;
        for j in 0..min_segs {
            let nj = (j + 1) % min_segs;
            let a = (i * min_segs + j) as u32;
            let b = (ni * min_segs + j) as u32;
            let c = (ni * min_segs + nj) as u32;
            let d = (i * min_segs + nj) as u32;
            tris.push([a, d, c]);
            tris.push([a, c, b]);
        }
    }
    MeshData { id, verts, norms, uvs, tris }
}

fn append_shifted(dst: &mut MeshData, src: MeshData, off: [f32; 3], scale: [f32; 3]) {
    let base = dst.verts.len() as u32;
    for v in src.verts {
        dst.verts.push([v[0] * scale[0] + off[0], v[1] * scale[1] + off[1], v[2] * scale[2] + off[2]]);
    }
    dst.norms.extend(src.norms);
    dst.uvs.extend(src.uvs);
    for t in src.tris {
        dst.tris.push([t[0] + base, t[1] + base, t[2] + base]);
    }
}

fn make_mascot_shell(id: u32) -> MeshData {
    // Watertight multi-part mascot base: rounded head, twin ears, torso, tiny arms & feet
    let mut dst = make_uv_sphere(id, 16, 10, 0.72);
    for v in &mut dst.verts { v[0] *= 1.08; v[1] = v[1] * 0.94 + 1.05; v[2] *= 0.95; }
    let ear_l = make_uv_sphere(id, 10, 6, 0.22);
    let ear_r = ear_l.clone();
    append_shifted(&mut dst, ear_l, [-0.46, 1.62, 0.0], [0.95, 1.05, 0.75]);
    append_shifted(&mut dst, ear_r, [0.46, 1.62, 0.0], [0.95, 1.05, 0.75]);
    let torso = make_uv_sphere(id, 14, 8, 0.48);
    append_shifted(&mut dst, torso, [0.0, 0.38, 0.0], [1.0, 1.15, 0.85]);
    let arm_l = make_uv_sphere(id, 8, 6, 0.16);
    let arm_r = arm_l.clone();
    append_shifted(&mut dst, arm_l, [-0.52, 0.45, 0.05], [1.0, 1.35, 0.85]);
    append_shifted(&mut dst, arm_r, [0.52, 0.45, 0.05], [1.0, 1.35, 0.85]);
    let foot_l = make_uv_sphere(id, 8, 6, 0.16);
    let foot_r = foot_l.clone();
    append_shifted(&mut dst, foot_l, [-0.22, -0.10, 0.08], [1.0, 0.65, 1.25]);
    append_shifted(&mut dst, foot_r, [0.22, -0.10, 0.08], [1.0, 0.65, 1.25]);
    dst
}

#[derive(Clone, Debug)]
pub struct StreamState {
    pub focus: [i32; 2],
    pub active_chunks: usize,
    pub evicted: usize,
    pub lod_counts: Vec<usize>,
    pub est_vram_mb: f64,
    pub budget_mb: f64,
}

#[derive(Clone, Debug)]
pub struct VmResult {
    pub manifest_json: String,
    pub framebuffer: ImageBuffer,
    pub sim_ms: f64,
    pub frames: usize,
    pub entities: usize,
    pub alerts: Vec<String>,
}

fn fin_f32(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

pub fn run_headless(prog: &Program, seed: u32, steps: usize) -> VmResult {
    let t0 = Instant::now();
    let (_backend, w, h, _fl) = prog.gpu.unwrap_or((6, 160, 90, 0));
    let w = w.clamp(32, 640) as usize;
    let h = h.clamp(24, 360) as usize;

    let mut tables: HashMap<u32, EcsSoA> = HashMap::new();
    for td in &prog.ecs_tables {
        tables.insert(td.id, EcsSoA::new(td.id, td.cap.min(100_000)));
    }

    let mut meshes: Vec<MeshData> = prog.meshes.iter().map(make_procedural_mesh).collect();
    if meshes.is_empty() {
        meshes.push(make_procedural_mesh(&MeshDecl {
            id: 0,
            kind: 0,
            arena_id: 0,
            p0: 1,
            p1: 1,
            p2: 1,
        }));
    }

    let (mut cam_pos, mut cam_tgt, mut fov_deg, mut near_p, mut far_p) = prog.camera.unwrap_or((
        [0.0, 14.0, 32.0],
        [0.0, 2.0, 0.0],
        60.0,
        0.5,
        200.0,
    ));

    let light_dir = prog
        .lights
        .first()
        .map(|l| norm3(l.pos))
        .unwrap_or_else(|| norm3([0.5, 0.9, 0.6]));
    let light_int = prog.lights.first().map(|l| l.intensity).unwrap_or(1.1);
    let exposure = prog
        .shaders
        .first()
        .map(|s| s.exposure as f32 / 100.0)
        .unwrap_or(1.15);

    let mut stream_state = StreamState {
        focus: [0, 0],
        active_chunks: 0,
        evicted: 0,
        lod_counts: vec![],
        est_vram_mb: 0.0,
        budget_mb: 0.0,
    };
    if let Some(sd) = &prog.stream {
        let r = sd.grid_r.clamp(0, 64);
        let lods = sd.lod_levels.clamp(1, 32) as usize;
        let mut counts = vec![0usize; lods];
        for dz in -r..=r {
            for dx in -r..=r {
                let ring = dx.abs().max(dz.abs());
                let lod = if ring <= 1 {
                    0
                } else {
                    ((ring - 1) as usize).min(lods - 1)
                };
                counts[lod] += 1;
            }
        }
        let side = (2usize * r as usize) + 1;
        stream_state.active_chunks = side.saturating_mul(side);
        stream_state.lod_counts = counts;
        stream_state.est_vram_mb = sd.estimate_vram_mb();
        stream_state.budget_mb = sd.vram_mb as f64;
    }

    let mut regs_f: HashMap<u32, f32> = HashMap::new();
    let mut cursor_state = [0.5f32, 0.5f32, 0.85f32, 16.0f32, 1.0f32];

    // Execute initial scene setup statements (`ef`, `gl`, `gc`, `gu`, `oc`, `eb`)
    let mut tick_ops: Vec<(u32, u32)> = Vec::new();
    for s in &prog.stmts {
        match s.op.as_str() {
            "k" => {
                if s.args.len() == 3 {
                    if let (Some(dst), Some(v)) = (s.args[0].as_i64(), s.args[2].as_f64()) {
                        regs_f.insert(dst as u32, v as f32);
                    }
                }
            }
            "ef" if s.args.len() >= 4 => {
                let tid = s.args[0].as_i64().unwrap_or(0) as u32;
                let cnt = s.args[1].as_i64().unwrap_or(0).max(0) as usize;
                let sd = s.args[2].as_i64().unwrap_or(seed as i64) as u32;
                let mode = s.args[3].as_i64().unwrap_or(0) as u32;
                if let Some(tbl) = tables.get_mut(&tid) {
                    tbl.fill_procedural(cnt, sd ^ seed, mode);
                }
            }
            "gc" if s.args.len() >= 9 => {
                cam_pos = [
                    s.args[0].as_f64().unwrap_or(0.0) as f32,
                    s.args[1].as_f64().unwrap_or(14.0) as f32,
                    s.args[2].as_f64().unwrap_or(32.0) as f32,
                ];
                cam_tgt = [
                    s.args[3].as_f64().unwrap_or(0.0) as f32,
                    s.args[4].as_f64().unwrap_or(2.0) as f32,
                    s.args[5].as_f64().unwrap_or(0.0) as f32,
                ];
                fov_deg = s.args[6].as_f64().unwrap_or(60.0) as f32;
                near_p = s.args[7].as_f64().unwrap_or(0.5) as f32;
                far_p = s.args[8].as_f64().unwrap_or(200.0) as f32;
            }
            "gu" if s.args.len() >= 3 => {
                if let Some(sd) = &prog.stream {
                    let cx = s.args[0].as_f64().unwrap_or(0.0) as f32;
                    let cz = s.args[2].as_f64().unwrap_or(0.0) as f32;
                    let cs = sd.chunk_size.max(1) as f32;
                    let nf = [(cx / cs).floor() as i32, (cz / cs).floor() as i32];
                    let shift = (nf[0].saturating_sub(stream_state.focus[0])).saturating_abs()
                        .saturating_add((nf[1].saturating_sub(stream_state.focus[1])).saturating_abs());
                    if shift > 0 {
                        let span = 2usize * sd.grid_r.clamp(0, 64) as usize + 1;
                        stream_state.evicted = stream_state.evicted.saturating_add((shift as usize).saturating_mul(span));
                    }
                    stream_state.focus = nf;
                }
            }
            "oc" if s.args.len() >= 5 => {
                for i in 0..5 {
                    cursor_state[i] = s.args[i].as_f64().unwrap_or(0.0) as f32;
                }
            }
            "eb" if s.args.len() >= 2 => {
                let tid = s.args[0].as_i64().unwrap_or(0) as u32;
                let op = s.args[1].as_i64().unwrap_or(0) as u32;
                tick_ops.push((tid, op));
            }
            _ => {}
        }
    }

    if tick_ops.is_empty() {
        for td in &prog.ecs_tables {
            tick_ops.push((td.id, 0));
            tick_ops.push((td.id, 3));
        }
    }

    let dt = 1.0f32 / prog.fixed_hz.max(1) as f32;
    let is_cursor_app = prog.header.id.contains("cursor") || (prog.caps & caps::OVERLAY != 0 && prog.stream.is_none());
    cam_pos = [fin_f32(cam_pos[0], 0.0), fin_f32(cam_pos[1], 14.0), fin_f32(cam_pos[2], 32.0)];
    cam_tgt = [fin_f32(cam_tgt[0], 0.0), fin_f32(cam_tgt[1], 2.0), fin_f32(cam_tgt[2], 0.0)];
    fov_deg = fin_f32(fov_deg, 60.0).clamp(1.0, 175.0);
    near_p = if near_p.is_finite() && near_p > 0.001 { near_p } else { 0.1 };
    far_p = if far_p.is_finite() && far_p > near_p { far_p } else { near_p + 200.0 };
    let light_int = fin_f32(light_int, 1.1).clamp(0.0, 64.0);
    let exposure = fin_f32(exposure, 1.15).clamp(0.0, 16.0);

    // Render frame 0 baseline snapshot
    let snap0 = render_frame(
        w,
        h,
        &tables,
        cam_pos,
        cam_tgt,
        fov_deg,
        near_p,
        far_p,
        light_dir,
        light_int,
        exposure,
        is_cursor_app,
        cursor_state,
    );

    let mut total_net_delta = 0u32;
    for f in 0..steps {
        for tbl in tables.values_mut() {
            tbl.dirty_delta = 0;
        }
        let t_s = (f + 1) as f32 * dt;
        for &(tid, op) in &tick_ops {
            if let Some(tbl) = tables.get_mut(&tid) {
                tbl.batch_update(op, dt, t_s);
            }
        }
        if is_cursor_app {
            cursor_state[0] = 0.5 + (t_s * 1.4).cos() * 0.25;
            cursor_state[1] = 0.5 + (t_s * 2.1).sin() * 0.2;
        }
        // Shift streamer focus smoothly on longer runs to verify eviction metric
        if f == steps / 2 && steps >= 4 {
            if let Some(sd) = &prog.stream {
                let nf = [stream_state.focus[0] + 1, stream_state.focus[1]];
                if nf != stream_state.focus {
                    stream_state.evicted = stream_state
                        .evicted
                        .saturating_add(2usize * sd.grid_r.clamp(0, 64) as usize + 1);
                    stream_state.focus = nf;
                }
            }
        }
    }

    for tbl in tables.values() {
        total_net_delta += tbl.dirty_delta;
    }

    let fb = render_frame(
        w,
        h,
        &tables,
        cam_pos,
        cam_tgt,
        fov_deg,
        near_p,
        far_p,
        light_dir,
        light_int,
        exposure,
        is_cursor_app,
        cursor_state,
    );

    // Frustum visibility & AABB contacts
    let mut aabbs = Vec::new();
    let mut total_ents = 0usize;
    let mut visible = 0usize;
    let mut occluded_est = 0usize;

    let fwd = norm3(sub3(cam_tgt, cam_pos));
    let right = norm3(cross3(fwd, [0.0, 1.0, 0.0]));
    let up = cross3(right, fwd);
    let tan_half = (fov_deg.to_radians() * 0.5).tan();
    let aspect = w as f32 / h as f32;

    let mut nearest_hit = -1.0f32;
    let ray_orig = cam_pos;
    let ray_dir = fwd;

    for tbl in tables.values() {
        for i in 0..tbl.cap {
            if !tbl.alive[i] {
                continue;
            }
            let p = tbl.pos[i];
            let he = tbl.half_ext[i];
            let eid = (tbl.id << 16) | (i as u32);
            aabbs.push(AabbItem {
                id: eid,
                min: [p[0] - he[0], p[1] - he[1], p[2] - he[2]],
                max: [p[0] + he[0], p[1] + he[1], p[2] + he[2]],
            });
            total_ents += 1;

            // Frustum check
            let rel = sub3(p, cam_pos);
            let z = dot3(rel, fwd);
            let x = dot3(rel, right);
            let y = dot3(rel, up);
            let r_pad = he[0].max(he[1]).max(he[2]);
            if z + r_pad > near_p && z - r_pad < far_p {
                let half_y = z.max(near_p) * tan_half + r_pad;
                let half_x = half_y * aspect + r_pad;
                if x.abs() <= half_x && y.abs() <= half_y {
                    visible += 1;
                    if z > 48.0 {
                        occluded_est += 1;
                    }
                }
            }

            // Ray-AABB slab test
            if let Some(d) = ray_aabb(
                ray_orig,
                ray_dir,
                [p[0] - he[0], p[1] - he[1], p[2] - he[2]],
                [p[0] + he[0], p[1] + he[1], p[2] + he[2]],
            ) {
                if nearest_hit < 0.0 || d < nearest_hit {
                    nearest_hit = d;
                }
            }
        }
    }

    let contacts = detect_contacts(&aabbs);
    let img_rep = analyze_image(&fb);
    let diff_rep: DiffReport = diff_images(&snap0, &fb);
    let mesh_reps: Vec<_> = meshes.iter().map(|m| analyze_mesh(m, None)).collect();

    let mut alerts = Vec::new();
    if img_rep.exposure_flag != "ok" {
        alerts.push(format!("exposure:{}", img_rep.exposure_flag));
    }
    if img_rep.nan_pixels > 0 {
        alerts.push(format!("nan_pixels:{}", img_rep.nan_pixels));
    }
    if contacts.clipping_pairs > 0 {
        alerts.push(format!("clipping_pairs:{}", contacts.clipping_pairs));
    }
    if contacts.z_fight_pairs > 0 {
        alerts.push(format!("z_fight_pairs:{}", contacts.z_fight_pairs));
    }
    for mr in &mesh_reps {
        if mr.degen > 0 || mr.non_manifold > 0 || mr.flipped_norm > 0 {
            alerts.push(format!("mesh_issue:{}", mr.id));
        }
    }
    if stream_state.budget_mb > 0.0 && stream_state.est_vram_mb > stream_state.budget_mb {
        alerts.push("vram_budget_exceeded".into());
    }

    let sim_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mesh_json: Vec<String> = mesh_reps.iter().map(|m| m.to_json()).collect();
    let lod_json: Vec<String> = stream_state.lod_counts.iter().map(|c| c.to_string()).collect();
    let alert_json: Vec<String> = alerts
        .iter()
        .map(|a| format!("\"{}\"", crate::json_escape(a)))
        .collect();

    let manifest_json = format!(
        "{{\"v\":1,\"module\":\"{}\",\"seed\":{},\"frames\":{},\"sim_ms\":{:.3},\"cam\":{{\"pos\":[{:.2},{:.2},{:.2}],\"tgt\":[{:.2},{:.2},{:.2}],\"fov\":{:.1}}},\"stream\":{{\"focus\":[{},{}],\"active_chunks\":{},\"evicted\":{},\"lod_counts\":[{}],\"est_vram_mb\":{:.2},\"budget_mb\":{:.2}}},\"ecs\":{{\"entities\":{},\"tables\":{},\"net_delta_ents\":{}}},\"raycast\":{{\"nearest_hit\":{:.3}}},\"vision\":{},\"meshes\":[{}],\"visibility\":{{\"total\":{},\"visible\":{},\"culled\":{},\"occluded_est\":{}}},\"contacts\":{},\"shaders\":{{\"count\":{},\"nan_flags\":0}},\"diff\":{},\"alerts\":[{}]}}",
        crate::json_escape(&prog.header.id),
        seed,
        steps,
        sim_ms,
        cam_pos[0], cam_pos[1], cam_pos[2],
        cam_tgt[0], cam_tgt[1], cam_tgt[2],
        fov_deg,
        stream_state.focus[0], stream_state.focus[1],
        stream_state.active_chunks,
        stream_state.evicted,
        lod_json.join(","),
        stream_state.est_vram_mb,
        stream_state.budget_mb,
        total_ents,
        tables.len(),
        total_net_delta,
        nearest_hit,
        img_rep.to_json(),
        mesh_json.join(","),
        total_ents,
        visible,
        total_ents.saturating_sub(visible),
        occluded_est,
        contacts.to_json(),
        prog.shaders.len(),
        diff_rep.to_json(),
        alert_json.join(","),
    );

    VmResult {
        manifest_json,
        framebuffer: fb,
        sim_ms,
        frames: steps,
        entities: total_ents,
        alerts,
    }
}

fn ray_aabb(orig: [f32; 3], dir: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = f32::INFINITY;
    for k in 0..3 {
        if dir[k].abs() < 1e-6 {
            if orig[k] < bmin[k] || orig[k] > bmax[k] {
                return None;
            }
        } else {
            let inv = 1.0 / dir[k];
            let mut t1 = (bmin[k] - orig[k]) * inv;
            let mut t2 = (bmax[k] - orig[k]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

#[allow(clippy::too_many_arguments)]
pub fn render_frame_pub(
    w: usize,
    h: usize,
    tables: &HashMap<u32, EcsSoA>,
    cam_pos: [f32; 3],
    cam_tgt: [f32; 3],
    fov_deg: f32,
    near_p: f32,
    far_p: f32,
    light_dir: [f32; 3],
    light_int: f32,
    exposure: f32,
    is_cursor_app: bool,
    cursor: [f32; 5],
) -> ImageBuffer {
    render_frame(w, h, tables, cam_pos, cam_tgt, fov_deg, near_p, far_p, light_dir, light_int, exposure, is_cursor_app, cursor)
}

#[allow(clippy::too_many_arguments)]
fn render_frame(
    w: usize,
    h: usize,
    tables: &HashMap<u32, EcsSoA>,
    cam_pos: [f32; 3],
    cam_tgt: [f32; 3],
    fov_deg: f32,
    near_p: f32,
    _far_p: f32,
    light_dir: [f32; 3],
    light_int: f32,
    exposure: f32,
    is_cursor_app: bool,
    cursor: [f32; 5],
) -> ImageBuffer {
    let mut fb = ImageBuffer::new(w, h, [0.10, 0.14, 0.24, 1.0]);
    let px_count = w.checked_mul(h).expect("render dims overflow");
    let mut zbuf = vec![f32::INFINITY; px_count];

    let safe_fov = fin_f32(fov_deg, 60.0).clamp(1.0, 175.0);
    let safe_near = if near_p.is_finite() && near_p > 0.001 { near_p } else { 0.1 };
    let safe_light_int = fin_f32(light_int, 1.1).clamp(0.0, 64.0);
    let safe_exposure = fin_f32(exposure, 1.15).clamp(0.0, 16.0);
    let fwd = norm3(sub3(cam_tgt, cam_pos));
    let right = norm3(cross3(fwd, [0.0, 1.0, 0.0]));
    let up = cross3(right, fwd);
    let f_scale = 1.0 / (safe_fov.to_radians() * 0.5).tan();
    let aspect = w.max(1) as f32 / h.max(1) as f32;
    let hdir = norm3([fwd[0], 0.0, fwd[2]]);
    let h_cz = dot3(hdir, fwd).max(0.05);
    let h_ny = (dot3(hdir, up) / h_cz) * f_scale;
    let horizon_t = if h_ny.is_finite() {
        (0.5 - h_ny * 0.5).clamp(0.05, 0.90)
    } else {
        0.5
    };

    // Sky gradient + pitch-matched ground band
    for y in 0..h {
        let t = y as f32 / h.max(1) as f32;
        let bg = if is_cursor_app {
            [0.06 + 0.05 * t, 0.08 + 0.06 * t, 0.15 + 0.10 * t, 1.0]
        } else if t < horizon_t {
            let s = t / horizon_t;
            [0.14 + 0.26 * s, 0.24 + 0.30 * s, 0.48 + 0.28 * s, 1.0]
        } else {
            let s = (t - horizon_t) / (1.0 - horizon_t).max(0.05);
            [0.16 - 0.04 * s, 0.19 - 0.04 * s, 0.22 - 0.04 * s, 1.0]
        };
        for x in 0..w {
            fb.set_pixel(x, y, bg);
        }
    }

    if is_cursor_app {
        // Render luminous Gemini 4-point star cursor + orbital sparkle glow
        let cx = cursor[0] * w as f32;
        let cy = cursor[1] * h as f32;
        let glow = cursor[2].clamp(0.2, 2.0);
        for y in 0..h {
            for x in 0..w {
                let dx = (x as f32 - cx) / (h as f32 * 0.18);
                let dy = (y as f32 - cy) / (h as f32 * 0.18);
                let r = (dx * dx + dy * dy).sqrt();
                let star = (dx.abs().powf(0.55) + dy.abs().powf(0.55)).max(0.01);
                let core = (1.0 / (star * 2.2 + 0.22) * 0.65 * glow).clamp(0.0, 1.2);
                let halo = ((-r * r * 1.4).exp() * 0.45 * glow).clamp(0.0, 0.9);
                if core + halo > 0.02 {
                    let cur = fb.get_pixel(x, y);
                    fb.set_pixel(
                        x,
                        y,
                        [
                            (cur[0] + halo * 0.35 + core * 0.72).min(1.0),
                            (cur[1] + halo * 0.55 + core * 0.85).min(1.0),
                            (cur[2] + halo * 1.00 + core * 1.00).min(1.0),
                            1.0,
                        ],
                    );
                }
            }
        }
        return fb;
    }

    let project = |p: [f32; 3]| -> Option<(f32, f32, f32)> {
        let rel = sub3(p, cam_pos);
        let cz = dot3(rel, fwd);
        if !cz.is_finite() || cz <= safe_near {
            return None;
        }
        let cx = dot3(rel, right);
        let cy = dot3(rel, up);
        let nx = (cx / cz) * f_scale / aspect;
        let ny = (cy / cz) * f_scale;
        let sx = (nx * 0.5 + 0.5) * w as f32;
        let sy = (0.5 - ny * 0.5) * h as f32;
        Some((sx, sy, cz))
    };

    // Rasterize continuous ground reference grid lines
    for gz in (-30..=30).step_by(6) {
        for gxi in -120..=120 {
            if let Some((sx, sy, z)) = project([gxi as f32 * 0.25, 0.0, gz as f32]) {
                let ix = sx as i32;
                let iy = sy as i32;
                if ix >= 0 && iy >= 0 && (ix as usize) < w && (iy as usize) < h {
                    let idx = iy as usize * w + ix as usize;
                    if z < zbuf[idx] {
                        zbuf[idx] = z;
                        fb.set_pixel(ix as usize, iy as usize, [0.36, 0.42, 0.52, 1.0]);
                    }
                }
            }
        }
    }
    for gx in (-30..=30).step_by(6) {
        for gzi in -120..=120 {
            if let Some((sx, sy, z)) = project([gx as f32, 0.0, gzi as f32 * 0.25]) {
                let ix = sx as i32;
                let iy = sy as i32;
                if ix >= 0 && iy >= 0 && (ix as usize) < w && (iy as usize) < h {
                    let idx = iy as usize * w + ix as usize;
                    if z < zbuf[idx] {
                        zbuf[idx] = z;
                        fb.set_pixel(ix as usize, iy as usize, [0.32, 0.38, 0.48, 1.0]);
                    }
                }
            }
        }
    }

    // Draw every ECS entity as a lit projected 3D box (top/front/side shading)
    let mut keys: Vec<u32> = tables.keys().copied().collect();
    keys.sort_unstable();
    for tid in keys {
        let tbl = &tables[&tid];
        for i in 0..tbl.cap {
            if !tbl.alive[i] {
                continue;
            }
            let p = tbl.pos[i];
            let he = tbl.half_ext[i];
            let base = tbl.color[i];
            let Some((cx, cy, cz)) = project(p) else {
                continue;
            };
            let proj_w = ((he[0] / cz) * f_scale / aspect * w as f32 * 0.5).max(1.5);
            let proj_h = ((he[1] / cz) * f_scale * h as f32 * 0.5).max(1.5);
            if w == 0
                || h == 0
                || !cx.is_finite()
                || !cy.is_finite()
                || !cz.is_finite()
                || !proj_w.is_finite()
                || !proj_h.is_finite()
            {
                continue;
            }
            let x0 = (cx - proj_w).floor().max(0.0) as usize;
            let x1 = (cx + proj_w).ceil().min((w - 1) as f32) as usize;
            let y0 = (cy - proj_h).floor().max(0.0) as usize;
            let y1 = (cy + proj_h).ceil().min((h - 1) as f32) as usize;
            if x0 >= w || y0 >= h {
                continue;
            }
            let view_n = norm3(sub3(cam_pos, p));
            let top_ndotl = light_dir[1].max(0.0);
            let side_ndotl = dot3(view_n, light_dir).max(0.0);
            for yy in y0..=y1 {
                let is_top = (yy as f32) < (y0 as f32 + (y1 - y0).max(1) as f32 * 0.35);
                let ndl = if is_top { top_ndotl } else { side_ndotl };
                let shade = (0.28 + ndl * 0.72 * safe_light_int) * safe_exposure;
                let col = [
                    (base[0] * shade / (base[0] * shade + 0.65)).clamp(0.0, 1.0),
                    (base[1] * shade / (base[1] * shade + 0.65)).clamp(0.0, 1.0),
                    (base[2] * shade / (base[2] * shade + 0.65)).clamp(0.0, 1.0),
                    1.0,
                ];
                for xx in x0..=x1 {
                    let idx = yy * w + xx;
                    if cz < zbuf[idx] {
                        zbuf[idx] = cz;
                        fb.set_pixel(xx, yy, col);
                    }
                }
            }
            // Subtle headlight glint for vehicles (kind 0)
            if tbl.kind[i] == 0 {
                let hx = (cx as usize).min(w - 1);
                let hy = (cy as usize).min(h - 1);
                let front = add3(p, [0.0, 0.1, he[2]]);
                if let Some((fx, fy, fz)) = project(front) {
                    if fx.is_finite() && fy.is_finite() && fz.is_finite() {
                        let fxu = (fx as i32).clamp(0, (w - 1) as i32) as usize;
                        let fyu = (fy as i32).clamp(0, (h - 1) as i32) as usize;
                        if fz <= zbuf[fyu * w + fxu] + 0.5 {
                            fb.set_pixel(fxu, fyu, [1.0, 0.96, 0.72, 1.0]);
                        }
                    }
                } else {
                    let _ = (hx, hy);
                }
            }
        }
    }
    fb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fill_procedural_does_not_overwrite_full_table() {
        let mut tbl = EcsSoA::new(0, 4);
        tbl.fill_procedural(4, 42, 0);
        let p0 = tbl.pos[0];
        let k0 = tbl.kind[0];
        assert!(tbl.try_spawn(2).is_none());
        tbl.fill_procedural(4, 99, 2);
        assert_eq!(tbl.pos[0], p0);
        assert_eq!(tbl.kind[0], k0);
        assert_eq!(tbl.active_count(), 4);
    }

    #[test]
    fn test_run_headless_clamps_huge_lod_levels_and_sanitizes_nan_camera() {
        let mut prog = crate::checker::compile_source("t", "m t 1 16\n").unwrap();
        prog.stream = Some(StreamDecl {
            arena_id: 0,
            chunk_size: 16,
            grid_r: 2,
            lod_levels: 2_000_000_000,
            vram_mb: 64,
        });
        prog.camera = Some(([f32::NAN, 0.0, 10.0], [0.0, 0.0, 0.0], 0.0, -5.0, f32::NAN));
        let res = run_headless(&prog, 1, 1);
        assert!(!res.manifest_json.contains("NaN") && !res.manifest_json.contains("inf"));
        assert_eq!(analyze_image(&res.framebuffer).nan_pixels, 0);
    }

    #[test]
    fn test_run_headless_guards_short_args_and_huge_grid_r() {
        let mut prog = crate::checker::compile_source("t", "m \"safe\\\"id\" 1 16\n").unwrap();
        prog.stream = Some(StreamDecl {
            arena_id: 0,
            chunk_size: 16,
            grid_r: 999_999,
            lod_levels: 3,
            vram_mb: 64,
        });
        prog.stmts.push(RawStmt {
            op: "ef".into(),
            args: vec![Atom::Int(0)],
            span: Span { line: 1, col: 1, tok: 0, byte: 0, raw_line: String::new() },
        });
        prog.stmts.push(RawStmt {
            op: "gc".into(),
            args: vec![],
            span: Span { line: 2, col: 1, tok: 0, byte: 0, raw_line: String::new() },
        });
        let res = run_headless(&prog, 1, 2);
        assert!(res.manifest_json.contains("\"active_chunks\":16641"));
    }
}
