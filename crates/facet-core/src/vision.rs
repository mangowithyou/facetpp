use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct ImageBuffer {
    pub w: usize,
    pub h: usize,
    /// Interleaved RGBA f32 in [0.0, 1.0] (may hold NaN to verify NaN shader checks).
    pub rgba: Vec<f32>,
}

impl ImageBuffer {
    pub fn new(w: usize, h: usize, clear: [f32; 4]) -> Self {
        let px_count = w.checked_mul(h).expect("ImageBuffer dimensions overflow");
        let rgba_len = px_count.checked_mul(4).expect("ImageBuffer RGBA overflow");
        let mut rgba = Vec::with_capacity(rgba_len);
        for _ in 0..px_count {
            rgba.extend_from_slice(&clear);
        }
        Self { w, h, rgba }
    }

    #[inline]
    pub fn set_pixel(&mut self, x: usize, y: usize, c: [f32; 4]) {
        if x < self.w && y < self.h {
            let i = (y * self.w + x) * 4;
            self.rgba[i] = c[0];
            self.rgba[i + 1] = c[1];
            self.rgba[i + 2] = c[2];
            self.rgba[i + 3] = c[3];
        }
    }

    #[inline]
    pub fn get_pixel(&self, x: usize, y: usize) -> [f32; 4] {
        let i = (y * self.w + x) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    pub fn write_ppm_p6(&self, path: &Path) -> Result<(), String> {
        let cap = self
            .w
            .checked_mul(self.h)
            .and_then(|p| p.checked_mul(3))
            .ok_or("PPM output dimensions overflow")?
            .saturating_add(32);
        let mut bytes = Vec::with_capacity(cap);
        bytes.extend_from_slice(format!("P6\n{} {}\n255\n", self.w, self.h).as_bytes());
        for px in self.rgba.chunks_exact(4) {
            let r = (px[0].clamp(0.0, 1.0) * 255.0) as u8;
            let g = (px[1].clamp(0.0, 1.0) * 255.0) as u8;
            let b = (px[2].clamp(0.0, 1.0) * 255.0) as u8;
            bytes.push(r);
            bytes.push(g);
            bytes.push(b);
        }
        fs::write(path, bytes).map_err(|e| e.to_string())
    }

    pub fn read_ppm(path: &Path) -> Result<Self, String> {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        let mut pos = 0usize;
        let next_tok = |d: &[u8], p: &mut usize| -> Result<String, String> {
            while *p < d.len() {
                if d[*p].is_ascii_whitespace() {
                    *p += 1;
                } else if d[*p] == b'#' {
                    while *p < d.len() && d[*p] != b'\n' {
                        *p += 1;
                    }
                } else {
                    break;
                }
            }
            let start = *p;
            while *p < d.len() && !d[*p].is_ascii_whitespace() {
                *p += 1;
            }
            if start == *p {
                return Err("Unexpected EOF in PPM header".into());
            }
            String::from_utf8(d[start..*p].to_vec()).map_err(|e| e.to_string())
        };
        let magic = next_tok(&data, &mut pos)?;
        let w: usize = next_tok(&data, &mut pos)?.parse().map_err(|_| "bad width")?;
        let h: usize = next_tok(&data, &mut pos)?.parse().map_err(|_| "bad height")?;
        let maxv: f32 = next_tok(&data, &mut pos)?.parse().map_err(|_| "bad maxval")?;
        if !maxv.is_finite() || maxv <= 0.0 || maxv > 65535.0 {
            return Err("Invalid PPM maxval (must be finite and in 1..=65535)".into());
        }
        let px_count = w.checked_mul(h).ok_or("PPM dimensions overflow")?;
        if px_count == 0 || px_count > 16_777_216 {
            return Err(format!("Unsupported PPM dimensions {}x{} (max 16M pixels)", w, h));
        }
        let rgba_len = px_count.checked_mul(4).ok_or("PPM RGBA buffer overflow")?;
        let mut rgba = Vec::with_capacity(rgba_len);
        if magic == "P6" {
            if pos < data.len() && data[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if maxv > 255.0 {
                // Netpbm 16-bit binary P6: 2-byte big-endian samples per channel (6 bytes/px).
                let need = px_count.checked_mul(6).ok_or("PPM payload overflow")?;
                let end = pos.checked_add(need).ok_or("PPM payload offset overflow")?;
                if end > data.len() {
                    return Err("Truncated 16-bit PPM P6 pixel payload".into());
                }
                for chunk in data[pos..end].chunks_exact(6) {
                    let r = u16::from_be_bytes([chunk[0], chunk[1]]) as f32 / maxv;
                    let g = u16::from_be_bytes([chunk[2], chunk[3]]) as f32 / maxv;
                    let b = u16::from_be_bytes([chunk[4], chunk[5]]) as f32 / maxv;
                    rgba.push(r);
                    rgba.push(g);
                    rgba.push(b);
                    rgba.push(1.0);
                }
            } else {
                let need = px_count.checked_mul(3).ok_or("PPM payload overflow")?;
                let end = pos.checked_add(need).ok_or("PPM payload offset overflow")?;
                if end > data.len() {
                    return Err("Truncated PPM P6 pixel payload".into());
                }
                for chunk in data[pos..end].chunks_exact(3) {
                    rgba.push(chunk[0] as f32 / maxv);
                    rgba.push(chunk[1] as f32 / maxv);
                    rgba.push(chunk[2] as f32 / maxv);
                    rgba.push(1.0);
                }
            }
        } else if magic == "P3" {
            for _ in 0..px_count {
                let r: f32 = next_tok(&data, &mut pos)?.parse().map_err(|_| "bad r")?;
                let g: f32 = next_tok(&data, &mut pos)?.parse().map_err(|_| "bad g")?;
                let b: f32 = next_tok(&data, &mut pos)?.parse().map_err(|_| "bad b")?;
                rgba.push(r / maxv);
                rgba.push(g / maxv);
                rgba.push(b / maxv);
                rgba.push(1.0);
            }
        } else {
            return Err(format!("Unsupported PPM magic {}", magic));
        }
        Ok(Self { w, h, rgba })
    }
}

#[derive(Clone, Debug)]
pub struct ImageReport {
    pub w: usize,
    pub h: usize,
    pub luma_mean: f32,
    pub luma_min: f32,
    pub luma_max: f32,
    pub luma_hist16: [u32; 16],
    pub rgb_mean: [f32; 3],
    pub alpha_mean: f32,
    pub edge_density: f32,
    pub nan_pixels: u32,
    pub exposure_flag: &'static str,
}

impl ImageReport {
    pub fn to_json(&self) -> String {
        let hist: Vec<String> = self.luma_hist16.iter().map(|v| v.to_string()).collect();
        format!(
            "{{\"w\":{},\"h\":{},\"luma_mean\":{:.4},\"luma_min\":{:.4},\"luma_max\":{:.4},\"luma_hist16\":[{}],\"rgb_mean\":[{:.4},{:.4},{:.4}],\"alpha_mean\":{:.4},\"edge_density\":{:.4},\"nan_pixels\":{},\"exposure_flag\":\"{}\"}}",
            self.w,
            self.h,
            self.luma_mean,
            self.luma_min,
            self.luma_max,
            hist.join(","),
            self.rgb_mean[0],
            self.rgb_mean[1],
            self.rgb_mean[2],
            self.alpha_mean,
            self.edge_density,
            self.nan_pixels,
            self.exposure_flag
        )
    }
}

pub fn analyze_image(img: &ImageBuffer) -> ImageReport {
    let px_count = img.w.checked_mul(img.h).expect("image dimensions overflow");
    let n = px_count.max(1);
    let mut sum_r = 0.0f64;
    let mut sum_g = 0.0f64;
    let mut sum_b = 0.0f64;
    let mut sum_a = 0.0f64;
    let mut sum_l = 0.0f64;
    let mut l_min = f32::INFINITY;
    let mut l_max = f32::NEG_INFINITY;
    let mut hist = [0u32; 16];
    let mut nan_pixels = 0u32;
    let mut luma_map = vec![0.0f32; px_count];

    for (i, px) in img.rgba.chunks_exact(4).take(px_count).enumerate() {
        if !px[0].is_finite() || !px[1].is_finite() || !px[2].is_finite() || !px[3].is_finite() {
            nan_pixels += 1;
            continue;
        }
        let l = (0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]).clamp(0.0, 1.0);
        luma_map[i] = l;
        sum_r += px[0] as f64;
        sum_g += px[1] as f64;
        sum_b += px[2] as f64;
        sum_a += px[3] as f64;
        sum_l += l as f64;
        if l < l_min {
            l_min = l;
        }
        if l > l_max {
            l_max = l;
        }
        let bin = ((l * 15.999) as usize).min(15);
        hist[bin] += 1;
    }

    let valid = (n as u32).saturating_sub(nan_pixels).max(1) as f64;
    let luma_mean = (sum_l / valid) as f32;
    if !l_min.is_finite() {
        l_min = 0.0;
    }
    if !l_max.is_finite() {
        l_max = 0.0;
    }

    // Sobel edge density
    let mut edges = 0u32;
    let mut samples = 0u32;
    if img.w >= 3 && img.h >= 3 {
        for y in 1..(img.h - 1) {
            for x in 1..(img.w - 1) {
                let p = |xx: usize, yy: usize| luma_map[yy * img.w + xx];
                let gx = -p(x - 1, y - 1) - 2.0 * p(x - 1, y) - p(x - 1, y + 1)
                    + p(x + 1, y - 1)
                    + 2.0 * p(x + 1, y)
                    + p(x + 1, y + 1);
                let gy = -p(x - 1, y - 1) - 2.0 * p(x, y - 1) - p(x + 1, y - 1)
                    + p(x - 1, y + 1)
                    + 2.0 * p(x, y + 1)
                    + p(x + 1, y + 1);
                let mag = (gx * gx + gy * gy).sqrt();
                if mag > 0.18 {
                    edges += 1;
                }
                samples += 1;
            }
        }
    }
    let edge_density = if samples > 0 {
        edges as f32 / samples as f32
    } else {
        0.0
    };

    let exposure_flag = if luma_mean < 0.08 {
        "dark"
    } else if luma_mean > 0.90 {
        "overexposed"
    } else {
        "ok"
    };

    ImageReport {
        w: img.w,
        h: img.h,
        luma_mean,
        luma_min: l_min,
        luma_max: l_max,
        luma_hist16: hist,
        rgb_mean: [
            (sum_r / valid) as f32,
            (sum_g / valid) as f32,
            (sum_b / valid) as f32,
        ],
        alpha_mean: (sum_a / valid) as f32,
        edge_density,
        nan_pixels,
        exposure_flag,
    }
}

#[derive(Clone, Debug)]
pub struct DiffReport {
    pub mse: f32,
    pub psnr: f32,
    pub ssim_lite: f32,
    pub changed_pct: f32,
    pub changed_aabb: [usize; 4], // x0, y0, x1, y1
}

impl DiffReport {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"mse\":{:.6},\"psnr\":{:.2},\"ssim_lite\":{:.4},\"changed_pct\":{:.2},\"changed_aabb\":[{},{},{},{}]}}",
            self.mse,
            self.psnr,
            self.ssim_lite,
            self.changed_pct,
            self.changed_aabb[0],
            self.changed_aabb[1],
            self.changed_aabb[2],
            self.changed_aabb[3]
        )
    }
}

pub fn diff_images(a: &ImageBuffer, b: &ImageBuffer) -> DiffReport {
    let w = a.w.min(b.w);
    let h = a.h.min(b.h);
    let total = (w * h).max(1) as f64;
    let mut sum_sq = 0.0f64;
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut sum_x2 = 0.0f64;
    let mut sum_y2 = 0.0f64;
    let mut sum_xy = 0.0f64;
    let mut valid_luma = 0u64;
    let mut changed = 0u64;
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;

    for y in 0..h {
        for x in 0..w {
            let pa = a.get_pixel(x, y);
            let pb = b.get_pixel(x, y);
            let finite = pa[0].is_finite()
                && pa[1].is_finite()
                && pa[2].is_finite()
                && pb[0].is_finite()
                && pb[1].is_finite()
                && pb[2].is_finite();
            let d2 = if finite {
                let dr = (pa[0] - pb[0]) as f64;
                let dg = (pa[1] - pb[1]) as f64;
                let db = (pa[2] - pb[2]) as f64;
                let v = (dr * dr + dg * dg + db * db) / 3.0;
                let la = (0.2126 * pa[0] + 0.7152 * pa[1] + 0.0722 * pa[2]) as f64;
                let lb = (0.2126 * pb[0] + 0.7152 * pb[1] + 0.0722 * pb[2]) as f64;
                sum_x += la;
                sum_y += lb;
                sum_x2 += la * la;
                sum_y2 += lb * lb;
                sum_xy += la * lb;
                valid_luma += 1;
                v
            } else {
                1.0
            };
            sum_sq += d2;
            if !finite || d2.sqrt() > 0.025 {
                changed += 1;
                if x < min_x {
                    min_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if x > max_x {
                    max_x = x;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }

    let mse = (sum_sq / total) as f32;
    let psnr = if mse <= 1e-10 {
        99.99
    } else {
        (-10.0 * (mse as f64).log10()) as f32
    };
    let ssim = if valid_luma == 0 {
        0.0
    } else {
        let lt = valid_luma as f64;
        let mux = sum_x / lt;
        let muy = sum_y / lt;
        let varx = (sum_x2 / lt - mux * mux).max(0.0);
        let vary = (sum_y2 / lt - muy * muy).max(0.0);
        let cov = sum_xy / lt - mux * muy;
        let c1 = 0.0001f64;
        let c2 = 0.0009f64;
        let val = ((2.0 * mux * muy + c1) * (2.0 * cov + c2))
            / ((mux * mux + muy * muy + c1) * (varx + vary + c2));
        if val.is_finite() {
            val.clamp(-1.0, 1.0)
        } else {
            0.0
        }
    };

    let aabb = if changed > 0 {
        [min_x, min_y, max_x, max_y]
    } else {
        [0, 0, 0, 0]
    };

    DiffReport {
        mse,
        psnr,
        ssim_lite: ssim.clamp(-1.0, 1.0) as f32,
        changed_pct: (changed as f64 / total * 100.0) as f32,
        changed_aabb: aabb,
    }
}

#[derive(Clone, Debug)]
pub struct MeshData {
    pub id: u32,
    pub verts: Vec<[f32; 3]>,
    pub norms: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub tris: Vec<[u32; 3]>,
}

impl MeshData {
    pub fn load_obj(id: u32, path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut verts = Vec::new();
        let mut norms = Vec::new();
        let mut uvs = Vec::new();
        let mut tris = Vec::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.is_empty() {
                continue;
            }
            match parts[0] {
                "v" if parts.len() >= 4 => {
                    verts.push([
                        parts[1].parse().unwrap_or(0.0),
                        parts[2].parse().unwrap_or(0.0),
                        parts[3].parse().unwrap_or(0.0),
                    ]);
                }
                "vn" if parts.len() >= 4 => {
                    norms.push([
                        parts[1].parse().unwrap_or(0.0),
                        parts[2].parse().unwrap_or(1.0),
                        parts[3].parse().unwrap_or(0.0),
                    ]);
                }
                "vt" if parts.len() >= 3 => {
                    uvs.push([
                        parts[1].parse().unwrap_or(0.0),
                        parts[2].parse().unwrap_or(0.0),
                    ]);
                }
                "f" if parts.len() >= 4 => {
                    let parse_idx = |tok: &str| -> u32 {
                        let first = tok.split('/').next().unwrap_or("1");
                        let idx: i64 = first.parse().unwrap_or(0);
                        if idx > 0 {
                            (idx - 1).min(u32::MAX as i64) as u32
                        } else if idx < 0 {
                            let resolved = (verts.len() as i64).saturating_add(idx);
                            if resolved >= 0 {
                                resolved.min(u32::MAX as i64) as u32
                            } else {
                                u32::MAX
                            }
                        } else {
                            u32::MAX
                        }
                    };
                    let i0 = parse_idx(parts[1]);
                    for w in 2..(parts.len() - 1) {
                        tris.push([i0, parse_idx(parts[w]), parse_idx(parts[w + 1])]);
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            id,
            verts,
            norms,
            uvs,
            tris,
        })
    }
}

#[derive(Clone, Debug)]
pub struct MeshReport {
    pub id: u32,
    pub tris: usize,
    pub verts: usize,
    pub degen: usize,
    pub non_manifold: usize,
    pub flipped_norm: usize,
    pub watertight: bool,
    pub uv_cov: f32,
    pub lod_ratio: f32,
}

impl MeshReport {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"id\":{},\"tris\":{},\"verts\":{},\"degen\":{},\"non_manifold\":{},\"flipped_norm\":{},\"watertight\":{},\"uv_cov\":{:.3},\"lod_ratio\":{:.3}}}",
            self.id,
            self.tris,
            self.verts,
            self.degen,
            self.non_manifold,
            self.flipped_norm,
            self.watertight,
            self.uv_cov,
            self.lod_ratio
        )
    }
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len3(a: [f32; 3]) -> f32 {
    dot3(a, a).sqrt()
}

pub fn analyze_mesh(m: &MeshData, lod_ref_tris: Option<usize>) -> MeshReport {
    let mut edge_counts: HashMap<(u32, u32), u32> = HashMap::new();
    let mut dir_edges: HashMap<(u32, u32), u32> = HashMap::new();
    let mut degen = 0usize;
    let mut flipped = 0usize;
    let mut signed_vol6 = 0.0f64;
    let mut uv_min = [f32::INFINITY; 2];
    let mut uv_max = [f32::NEG_INFINITY; 2];

    for t in &m.tris {
        let (a_i, b_i, c_i) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a_i >= m.verts.len() || b_i >= m.verts.len() || c_i >= m.verts.len() {
            degen += 1;
            continue;
        }
        let va = m.verts[a_i];
        let vb = m.verts[b_i];
        let vc = m.verts[c_i];
        let fn_raw = cross3(sub3(vb, va), sub3(vc, va));
        let area2 = len3(fn_raw);
        if !area2.is_finite() || area2 < 1e-6 || t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            degen += 1;
        } else {
            let fn_u = [fn_raw[0] / area2, fn_raw[1] / area2, fn_raw[2] / area2];
            if m.norms.len() == m.verts.len() {
                let avg = [
                    m.norms[a_i][0] + m.norms[b_i][0] + m.norms[c_i][0],
                    m.norms[a_i][1] + m.norms[b_i][1] + m.norms[c_i][1],
                    m.norms[a_i][2] + m.norms[b_i][2] + m.norms[c_i][2],
                ];
                if dot3(fn_u, avg) < -0.15 {
                    flipped += 1;
                }
            }
            signed_vol6 += dot3(va, cross3(vb, vc)) as f64;
        }

        let pairs = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
        for (u, v) in pairs {
            let key = if u < v { (u, v) } else { (v, u) };
            *edge_counts.entry(key).or_insert(0) += 1;
            *dir_edges.entry((u, v)).or_insert(0) += 1;
        }
    }

    let mut non_manifold = 0usize;
    let mut all_two = !edge_counts.is_empty();
    for (&(u, v), &cnt) in &edge_counts {
        if cnt != 2 {
            non_manifold += 1;
            all_two = false;
        } else {
            // Winding consistency: in a manifold orientable closed mesh, (u,v) and (v,u) must each appear once
            let uv = dir_edges.get(&(u, v)).copied().unwrap_or(0);
            let vu = dir_edges.get(&(v, u)).copied().unwrap_or(0);
            if uv != 1 || vu != 1 {
                flipped += 1;
            }
        }
    }

    let watertight = all_two && degen == 0 && non_manifold == 0;
    if watertight && signed_vol6 < -1e-4 {
        // Entire closed shell is inside-out
        flipped = flipped.max(m.tris.len());
    }

    let uv_cov = if !m.uvs.is_empty() {
        let mut any_uv = false;
        for uv in &m.uvs {
            if !uv[0].is_finite() || !uv[1].is_finite() {
                continue;
            }
            any_uv = true;
            uv_min[0] = uv_min[0].min(uv[0]);
            uv_min[1] = uv_min[1].min(uv[1]);
            uv_max[0] = uv_max[0].max(uv[0]);
            uv_max[1] = uv_max[1].max(uv[1]);
        }
        if any_uv {
            (uv_max[0] - uv_min[0]).clamp(0.0, 1.0) * (uv_max[1] - uv_min[1]).clamp(0.0, 1.0)
        } else {
            0.0
        }
    } else {
        0.0
    };

    let lod_ratio = match lod_ref_tris {
        Some(base) if base > 0 => m.tris.len() as f32 / base as f32,
        _ => 1.0,
    };

    MeshReport {
        id: m.id,
        tris: m.tris.len(),
        verts: m.verts.len(),
        degen,
        non_manifold,
        flipped_norm: flipped,
        watertight,
        uv_cov,
        lod_ratio,
    }
}

#[derive(Clone, Debug)]
pub struct AabbItem {
    pub id: u32,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct ContactPair {
    pub a: u32,
    pub b: u32,
    pub depth: f32,
    pub kind: &'static str, // "clip" | "z_fight"
}

#[derive(Clone, Debug)]
pub struct ContactReport {
    pub clipping_pairs: usize,
    pub z_fight_pairs: usize,
    pub samples: Vec<ContactPair>,
}

impl ContactReport {
    pub fn to_json(&self) -> String {
        let samp: Vec<String> = self
            .samples
            .iter()
            .take(8)
            .map(|c| {
                format!(
                    "{{\"a\":{},\"b\":{},\"d\":{:.3},\"k\":\"{}\"}}",
                    c.a, c.b, c.depth, c.kind
                )
            })
            .collect();
        format!(
            "{{\"clipping_pairs\":{},\"z_fight_pairs\":{},\"samples\":[{}]}}",
            self.clipping_pairs,
            self.z_fight_pairs,
            samp.join(",")
        )
    }
}

pub fn detect_contacts(items: &[AabbItem]) -> ContactReport {
    let mut clipping_pairs = 0usize;
    let mut z_fight_pairs = 0usize;
    let mut samples = Vec::new();
    for i in 0..items.len() {
        for j in (i + 1)..items.len() {
            let a = &items[i];
            let b = &items[j];
            let ox = a.max[0].min(b.max[0]) - a.min[0].max(b.min[0]);
            let oy = a.max[1].min(b.max[1]) - a.min[1].max(b.min[1]);
            let oz = a.max[2].min(b.max[2]) - a.min[2].max(b.min[2]);
            if ox > 0.0 && oy > 0.0 && oz > 0.0 {
                let d = ox.min(oy).min(oz);
                if d > 0.05 {
                    clipping_pairs += 1;
                    if samples.len() < 16 {
                        samples.push(ContactPair {
                            a: a.id,
                            b: b.id,
                            depth: d,
                            kind: "clip",
                        });
                    }
                } else {
                    z_fight_pairs += 1;
                    if samples.len() < 16 {
                        samples.push(ContactPair {
                            a: a.id,
                            b: b.id,
                            depth: d,
                            kind: "z_fight",
                        });
                    }
                }
            }
        }
    }
    ContactReport {
        clipping_pairs,
        z_fight_pairs,
        samples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_ppm_16bit_p6_and_reject_oversized_maxval() {
        let dir = std::env::temp_dir();
        let p_16 = dir.join("facet_16bit_test.ppm");
        // 1x1 16-bit big-endian P6: R=65535, G=32768, B=0
        let mut bytes = b"P6\n1 1\n65535\n".to_vec();
        bytes.extend_from_slice(&[0xff, 0xff, 0x80, 0x00, 0x00, 0x00]);
        fs::write(&p_16, &bytes).unwrap();
        let img = ImageBuffer::read_ppm(&p_16).expect("16-bit P6 should decode cleanly");
        let _ = fs::remove_file(&p_16);
        let px = img.get_pixel(0, 0);
        assert!((px[0] - 1.0).abs() < 1e-4 && (px[1] - 0.5).abs() < 1e-3 && px[2].abs() < 1e-4);

        let p_huge_mv = dir.join("facet_huge_maxv.ppm");
        let _ = fs::write(&p_huge_mv, b"P6\n1 1\n70000\n\x00\x00\x00");
        assert!(ImageBuffer::read_ppm(&p_huge_mv).is_err());
        let _ = fs::remove_file(&p_huge_mv);
    }

    #[test]
    fn test_read_ppm_rejects_bad_maxval_and_huge_dims() {
        let dir = std::env::temp_dir();
        let p_zero = dir.join("facet_bad_maxv.ppm");
        let _ = fs::write(&p_zero, b"P6\n2 2\n0\n000000000000");
        assert!(ImageBuffer::read_ppm(&p_zero).is_err());
        let _ = fs::remove_file(&p_zero);

        let p_big = dir.join("facet_huge_dims.ppm");
        let _ = fs::write(&p_big, b"P6\n50000 50000\n255\n");
        assert!(ImageBuffer::read_ppm(&p_big).is_err());
        let _ = fs::remove_file(&p_big);
    }

    #[test]
    fn test_diff_images_handles_nan_and_obj_bad_indices() {
        let mut a = ImageBuffer::new(2, 2, [0.5, 0.5, 0.5, 1.0]);
        let b = ImageBuffer::new(2, 2, [0.5, 0.5, 0.5, 1.0]);
        a.set_pixel(0, 0, [f32::NAN, 0.5, 0.5, 1.0]);
        let diff = diff_images(&a, &b);
        assert!(diff.mse.is_finite() && diff.psnr.is_finite() && diff.ssim_lite.is_finite());
        assert!(diff.changed_pct >= 24.9);

        let p_obj = std::env::temp_dir().join("facet_bad_idx.obj");
        let _ = fs::write(&p_obj, "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt nan 0\nvt 1 1\nvt 0 0\nf 0 1 2\nf -999999999 1 2\n");
        let m = MeshData::load_obj(1, &p_obj).unwrap();
        let _ = fs::remove_file(&p_obj);
        let rep = analyze_mesh(&m, None);
        assert_eq!(rep.degen, 2);
        assert!(rep.uv_cov > 0.99);
    }
}
