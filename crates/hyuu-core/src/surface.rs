//! Skin and eye textures.
//!
//! The skin is built per texel of the body's UV layout:
//! 1. a base tone from melanin and hemoglobin (or a custom colour),
//! 2. times detail maps taken from MakeHuman's reference skins (lips, nipples,
//!    nails, pores, wrinkles), blended by sex and age,
//! 3. plus generated layers: vitiligo, pores, freckles, moles, and painted
//!    hair (stubble and beards, buzz cuts, body hair).
//!
//! Generated layers use 3D noise on the body's rest shape rather than the UV
//! square, so patterns don't break at UV seams and regions (face, forearms)
//! can be found by position.

use crate::assets::{AssetPack, IrisDisc};
use crate::color::Rgb;
use crate::spec::{CharacterSpec, SkinTone};

/// An RGBA8 image, row 0 at the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// Copies the rows bottom-up, the order WebGL expects for raw pixel data.
    pub fn write_bottom_up(&self, out: &mut [u8]) {
        let row = self.width as usize * 4;
        for (y, src) in self.rgba.chunks_exact(row).enumerate() {
            let dst = (self.height as usize - 1 - y) * row;
            out[dst..dst + row].copy_from_slice(src);
        }
    }
}

struct Decoded {
    width: u32,
    height: u32,
    channels: usize,
    data: Vec<u8>,
}

fn decode_png(bytes: &[u8]) -> Result<Decoded, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("PNG too large")?;
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    data.truncate(info.buffer_size());
    Ok(Decoded { width: info.width, height: info.height, channels: info.color_type.samples(), data })
}

fn texture(pack: &AssetPack, name: &str) -> Result<Decoded, String> {
    let t = pack.texture(name).ok_or_else(|| format!("texture {name} missing"))?;
    decode_png(&t.png).map_err(|e| format!("{name}: {e}"))
}

// ---------------------------------------------------------------- colour

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn rgb(c: Rgb) -> [f32; 3] {
    c.0.map(|v| v as f32 / 255.0)
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Natural skin tone (sRGB 0..1) from melanin (light..dark) and hemoglobin (redness).
pub fn natural_tone(melanin: f32, hemoglobin: f32) -> [f32; 3] {
    const STOPS: [[f32; 3]; 5] = [[0.96, 0.84, 0.76], [0.89, 0.71, 0.59], [0.75, 0.54, 0.39], [0.52, 0.35, 0.24], [0.27, 0.18, 0.12]];
    let m = melanin.clamp(0.0, 1.0) * 4.0;
    let i = (m.floor() as usize).min(3);
    let c = lerp3(STOPS[i], STOPS[i + 1], m - i as f32);
    let k = hemoglobin.clamp(0.0, 1.0) - 0.5;
    [c[0] * (1.0 + 0.10 * k), c[1] * (1.0 - 0.06 * k), c[2] * (1.0 - 0.06 * k)]
}

/// The skin's base colour (sRGB 0..1).
pub fn skin_tone(s: &SkinTone) -> [f32; 3] {
    s.custom_color.map(rgb).unwrap_or_else(|| natural_tone(s.melanin, s.hemoglobin))
}

// ---------------------------------------------------------------- noise

fn hash(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343) ^ (y as u32).wrapping_mul(0xD816_3841) ^ (z as u32).wrapping_mul(0xCB1A_B31F) ^ seed.wrapping_mul(0x9E37_79B9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Value noise in 0..1.
fn vnoise(p: [f32; 3], seed: u32) -> f32 {
    let i = p.map(|c| c.floor());
    let f = [p[0] - i[0], p[1] - i[1], p[2] - i[2]].map(|t| t * t * (3.0 - 2.0 * t));
    let (x, y, z) = (i[0] as i32, i[1] as i32, i[2] as i32);
    let v = |dx, dy, dz| unit(hash(x + dx, y + dy, z + dz, seed));
    let lx = |dy, dz| v(0, dy, dz) + (v(1, dy, dz) - v(0, dy, dz)) * f[0];
    let ly = |dz| lx(0, dz) + (lx(1, dz) - lx(0, dz)) * f[1];
    ly(0) + (ly(1) - ly(0)) * f[2]
}

fn fbm(p: [f32; 3], seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut q = p;
    for o in 0..4 {
        sum += amp * vnoise(q, seed.wrapping_add(o));
        q = q.map(|c| c * 2.03);
        amp *= 0.5;
    }
    sum / 0.9375
}

fn scale(p: [f32; 3], s: f32) -> [f32; 3] {
    p.map(|c| c / s)
}

/// A round dot per cell (cells of `cell` metres). Returns the dot's coverage
/// 0..1 and a random 0..1 for its strength, if this cell has a dot.
fn dots(p: [f32; 3], cell: f32, chance: f32, radius: (f32, f32), seed: u32) -> Option<(f32, f32)> {
    let q = scale(p, cell);
    let c = q.map(|v| v.floor());
    let (x, y, z) = (c[0] as i32, c[1] as i32, c[2] as i32);
    if unit(hash(x, y, z, seed)) >= chance {
        return None;
    }
    let h = |k: u32| unit(hash(x, y, z, seed.wrapping_add(k)));
    // Radius as a fraction of the cell; the centre keeps the whole dot inside it.
    let r = radius.0 + (radius.1 - radius.0) * h(4);
    let centre = [r + (1.0 - 2.0 * r) * h(1), r + (1.0 - 2.0 * r) * h(2), r + (1.0 - 2.0 * r) * h(3)];
    let d = ((q[0] - c[0] - centre[0]).powi(2) + (q[1] - c[1] - centre[1]).powi(2) + (q[2] - c[2] - centre[2]).powi(2)).sqrt();
    let cover = 1.0 - smoothstep(r * 0.55, r, d);
    (cover > 0.0).then_some((cover, h(5)))
}

fn dist_to_segment(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> (f32, f32) {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2.max(1e-9)).clamp(0.0, 1.0);
    let q = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    (((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt(), t)
}

/// Soft capsule weight: 1 inside radius*0.6, 0 beyond radius.
fn capsule(p: [f32; 3], a: [f32; 3], b: [f32; 3], r: f32, max_t: f32) -> f32 {
    let (d, t) = dist_to_segment(p, a, b);
    (1.0 - smoothstep(r * 0.6, r, d)) * (1.0 - smoothstep(max_t - 0.08, max_t, t))
}

// ---------------------------------------------------------------- landmarks

/// Points on the rest-shape body (the pack's unmorphed mesh), character's left side (+x).
#[derive(Debug, Clone, Copy)]
struct Landmarks {
    chin_y: f32,
    mouth_y: f32,
    nose_y: f32,
    eye_y: f32,
    neck_y: f32,
    shoulder: [f32; 3],
    elbow: [f32; 3],
    hand: [f32; 3],
    hip: [f32; 3],
    knee: [f32; 3],
    ankle: [f32; 3],
    chest_lo: f32,
    chest_hi: f32,
    pelvis_y: f32,
}

impl Landmarks {
    fn new(pack: &AssetPack) -> Result<Landmarks, String> {
        let c = |g: &str| -> Result<[f32; 3], String> {
            let grp = pack.vertex_group(g).ok_or_else(|| format!("landmark group {g} missing"))?;
            let mut s = [0f32; 3];
            for &v in &grp.vertices {
                for (k, sk) in s.iter_mut().enumerate() {
                    *sk += pack.positions[v as usize][k];
                }
            }
            Ok(s.map(|v| v / grp.vertices.len().max(1) as f32))
        };
        let mouth_y = (c("helper-upper-teeth")?[1] + c("helper-lower-teeth")?[1]) / 2.0;
        let eye_y = (c("joint-l-eye")?[1] + c("joint-r-eye")?[1]) / 2.0;
        Ok(Landmarks {
            chin_y: c("joint-jaw")?[1],
            mouth_y,
            nose_y: mouth_y + 0.3 * (eye_y - mouth_y),
            eye_y,
            neck_y: c("joint-neck")?[1],
            shoulder: c("joint-l-shoulder")?,
            elbow: c("joint-l-elbow")?,
            hand: c("joint-l-hand")?,
            hip: c("joint-l-upper-leg")?,
            knee: c("joint-l-knee")?,
            ankle: c("joint-l-ankle")?,
            chest_lo: c("joint-spine-1")?[1],
            chest_hi: c("joint-l-clavicle")?[1] - 0.03,
            pelvis_y: c("joint-pelvis")?[1],
        })
    }

    /// Painted facial hair coverage for a style (0..1), before density.
    fn beard(&self, style: &str, p: [f32; 3]) -> f32 {
        let (ax, y, z) = (p[0].abs(), p[1], p[2]);
        if y < self.chin_y - 0.045 || y > self.eye_y + 0.01 || ax > 0.09 {
            return 0.0;
        }
        let u = self.eye_y - self.chin_y;
        let v = (y - self.chin_y) / u;
        let nose_v = (self.nose_y - self.chin_y) / u;
        let mouth_v = (self.mouth_y - self.chin_y) / u;
        let mustache = (1.0 - smoothstep(nose_v - 0.03, nose_v + 0.01, v))
            * smoothstep(mouth_v - 0.02, mouth_v + 0.04, v)
            * (1.0 - smoothstep(0.024, 0.032, ax))
            * smoothstep(0.10, 0.12, z);
        let goatee = (1.0 - smoothstep(mouth_v - 0.06, mouth_v - 0.02, v)) * smoothstep(-0.25, -0.1, v) * (1.0 - smoothstep(0.018, 0.026, ax)) * smoothstep(0.08, 0.10, z);
        match style {
            "builtin:mustache" => mustache,
            "builtin:goatee" => mustache.max(goatee),
            "builtin:full_beard" | "builtin:stubble" => {
                // Below a line from the nose wing up to the sideburns, in front of the ears.
                let line = if ax < 0.026 { nose_v } else { nose_v - 0.07 + smoothstep(0.03, 0.075, ax) * 0.42 };
                let face = (1.0 - smoothstep(line - 0.04, line + 0.02, v)) * smoothstep(0.0, 0.015, z);
                // Under the chin, down the front of the throat.
                let throat = smoothstep(-0.34, -0.22, v) * smoothstep(0.025, 0.05, z) * (1.0 - smoothstep(0.045, 0.065, ax));
                // The jaw side stops just under the jawline; only the throat goes lower.
                let lower = if v < 0.0 { throat.max(face * smoothstep(0.03, 0.06, z) * smoothstep(-0.14, -0.04, v)) } else { face };
                lower.max(mustache)
            }
            _ => 0.0,
        }
    }

    /// Painted scalp hair coverage (buzz cut).
    fn scalp(&self, p: [f32; 3]) -> f32 {
        let (ax, y, z) = (p[0].abs(), p[1], p[2]);
        if y < self.neck_y || ax > 0.11 {
            return 0.0;
        }
        // Hairline height by depth: forehead, temples, above the ears, nape.
        const KEYS: [(f32, f32); 5] = [(-0.06, -0.035), (-0.04, -0.025), (0.0, 0.055), (0.04, 0.075), (0.09, 0.115)];
        let base = self.mouth_y;
        let hl = if z <= KEYS[0].0 {
            KEYS[0].1
        } else if z >= KEYS[4].0 {
            KEYS[4].1
        } else {
            let k = KEYS.windows(2).find(|w| z <= w[1].0).unwrap();
            k[0].1 + (k[1].1 - k[0].1) * (z - k[0].0) / (k[1].0 - k[0].0)
        };
        let ear = (ax > 0.058 && y > self.eye_y - 0.05 && y < self.eye_y + 0.02 && z > -0.035 && z < 0.03) as u8 as f32;
        smoothstep(base + hl - 0.004, base + hl + 0.006, y) * (1.0 - ear)
    }

    /// Painted body hair coverage. Chest and belly hair follow body sex.
    fn body_hair(&self, p: [f32; 3], sex: f32) -> f32 {
        let q = [p[0].abs(), p[1], p[2]];
        let forearm = capsule(q, self.elbow, self.hand, 0.055, 0.82);
        let upper_arm = capsule(q, self.shoulder, self.elbow, 0.065, 1.0) * 0.45;
        let shin = capsule(q, self.knee, self.ankle, 0.075, 0.9);
        let thigh = capsule(q, self.hip, self.knee, 0.11, 1.0) * 0.5;
        let chest = (1.0 - smoothstep(0.05, 0.12, q[0])) * smoothstep(self.chest_lo, self.chest_lo + 0.03, q[1]) * (1.0 - smoothstep(self.chest_hi - 0.03, self.chest_hi, q[1])) * smoothstep(0.03, 0.06, q[2]);
        let belly = (1.0 - smoothstep(0.008, 0.022, q[0])) * smoothstep(self.pelvis_y + 0.04, self.pelvis_y + 0.08, q[1]) * (1.0 - smoothstep(self.chest_lo - 0.03, self.chest_lo, q[1])) * smoothstep(0.0, 0.03, q[2]);
        forearm.max(upper_arm).max(shin).max(thigh).max(sex * chest.max(belly))
    }

    /// Where freckles gather: face, shoulders, forearms.
    fn freckle_region(&self, p: [f32; 3]) -> f32 {
        let q = [p[0].abs(), p[1], p[2]];
        let nose = [0.0, self.nose_y + 0.015, 0.15];
        let cheek = [0.038, self.nose_y + 0.005, 0.125];
        let d = |a: [f32; 3]| ((q[0] - a[0]).powi(2) + (q[1] - a[1]).powi(2) + (q[2] - a[2]).powi(2)).sqrt();
        let face = (1.0 - smoothstep(0.02, 0.05, d(nose).min(d(cheek)))) * smoothstep(0.08, 0.1, q[2]);
        let shoulders = (1.0 - smoothstep(0.04, 0.09, (q[1] - self.shoulder[1]).abs())) * smoothstep(0.03, 0.07, q[0]) * (1.0 - smoothstep(0.2, 0.25, q[0])) * 0.7;
        let arms = capsule(q, self.elbow, self.hand, 0.06, 0.85) * 0.45;
        face.max(shoulders).max(arms)
    }
}

// ---------------------------------------------------------------- skin

struct DetailMap {
    sex: f32,
    age: f32,
    size: u32,
    rgb: Vec<u8>,
}

/// Prepared skin data for one texture size; reuse it for every bake.
pub struct SkinBaker {
    size: u32,
    /// Covered texels: index into the image, and the rest-shape position there.
    texels: Vec<(u32, [f32; 3])>,
    details: Vec<DetailMap>,
    marks: Landmarks,
}

impl SkinBaker {
    pub fn new(pack: &AssetPack, size: u32) -> Result<SkinBaker, String> {
        let body = pack.face_group("body").ok_or("no body face group")?;
        let r = &pack.render;
        let tris = &r.indices[body.start as usize..(body.start + body.count) as usize];
        let s = size as f32;
        let mut seen = vec![false; (size * size) as usize];
        let mut texels = Vec::new();
        for t in tris.chunks_exact(3) {
            let t = [t[0], t[1], t[2]];
            let uv = t.map(|i| r.uvs[i as usize]).map(|u| [u[0] * s, (1.0 - u[1]) * s]);
            let pos = t.map(|i| pack.positions[r.source_vertex[i as usize] as usize]);
            let area = (uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1]) - (uv[2][0] - uv[0][0]) * (uv[1][1] - uv[0][1]);
            if area.abs() < 1e-9 {
                continue;
            }
            let x0 = uv.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
            let x1 = uv.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil().min(s - 1.0) as u32;
            let y0 = uv.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
            let y1 = uv.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil().min(s - 1.0) as u32;
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let i = (y * size + x) as usize;
                    if seen[i] {
                        continue;
                    }
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let e = |a: [f32; 2], b: [f32; 2]| ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / area;
                    let w = [e(uv[1], uv[2]), e(uv[2], uv[0]), e(uv[0], uv[1])];
                    if w.iter().all(|&v| v >= -0.03) {
                        seen[i] = true;
                        let p = std::array::from_fn(|k| w[0] * pos[0][k] + w[1] * pos[1][k] + w[2] * pos[2][k]);
                        texels.push((i as u32, p));
                    }
                }
            }
        }
        let mut details = Vec::new();
        for d in &pack.skin.detail {
            let img = texture(pack, &d.texture)?;
            if img.channels != 3 || img.width != img.height {
                return Err(format!("{}: expected a square RGB image", d.texture));
            }
            details.push(DetailMap { sex: d.sex, age: d.age_years, size: img.width, rgb: img.data });
        }
        Ok(SkinBaker { size, texels, details, marks: Landmarks::new(pack)? })
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn bake(&self, spec: &CharacterSpec) -> Image {
        let s = &spec.surface;
        let d = &s.details;
        let g = &spec.global;
        let seed = spec.seed;
        let tone = skin_tone(&s.skin);
        let pale = if s.skin.custom_color.is_some() { lerp3(tone, [0.95, 0.92, 0.9], 0.6) } else { natural_tone(0.0, s.skin.hemoglobin * 0.8) };
        let hair = rgb(s.hair_color);
        let hair_age = ((g.age_years - 12.0) / 8.0).clamp(0.0, 1.0);

        // Detail map weights from sex and age (wrinkles push toward the older maps).
        let old = ((g.age_years - 25.0) / 45.0 + d.wrinkles * 0.7).clamp(0.0, 1.0);
        let weights: Vec<f32> = self
            .details
            .iter()
            .map(|m| {
                let ws = if m.sex < 0.5 { 1.0 - g.sex } else { g.sex };
                let wa = if m.age < 40.0 { 1.0 - old } else { old };
                ws * wa
            })
            .collect();
        let total: f32 = weights.iter().sum::<f32>().max(1e-6);

        let facial = spec.hair.facial.style.as_deref().filter(|_| spec.hair.facial.density > 0.0 && hair_age > 0.0);
        let buzz = spec.hair.scalp.style.as_deref() == Some("builtin:buzz");
        let body_hair = spec.hair.body.style.is_some() && spec.hair.body.density > 0.0 && hair_age > 0.0;

        let n = (self.size * self.size) as usize;
        let fill = tone.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut rgba = Vec::with_capacity(n * 4);
        for _ in 0..n {
            rgba.extend_from_slice(&[fill[0], fill[1], fill[2], 255]);
        }

        for &(i, p) in &self.texels {
            let (x, y) = (i % self.size, i / self.size);
            let mut ratio = [0f32; 3];
            for (m, &w) in self.details.iter().zip(&weights) {
                if w <= 0.0 {
                    continue;
                }
                let mx = (x * m.size / self.size) as usize;
                let my = (y * m.size / self.size) as usize;
                let o = (my * m.size as usize + mx) * 3;
                for k in 0..3 {
                    ratio[k] += w * m.rgb[o + k] as f32 / 128.0;
                }
            }
            let ratio = ratio.map(|r| r / total);
            let lips = smoothstep(1.10, 1.22, ratio[0] / ratio[1].max(0.05));

            let mut c = tone;
            if d.vitiligo > 0.0 {
                let thr = 1.0 - d.vitiligo * 0.55;
                let patch = smoothstep(thr - 0.03, thr + 0.03, fbm(scale(p, 0.05), seed ^ 0x51));
                c = lerp3(c, pale, patch);
            }
            c = [c[0] * ratio[0], c[1] * ratio[1], c[2] * ratio[2]];

            if d.pores > 0.0 {
                let v = vnoise(scale(p, 0.0007), seed ^ 0x77) - 0.5;
                c = c.map(|ch| ch * (1.0 + v * 0.16 * d.pores));
            }
            if d.freckles > 0.0 {
                let region = self.marks.freckle_region(p);
                if region > 0.0 {
                    if let Some((cover, strength)) = dots(p, 0.006, d.freckles * region * 0.85, (0.15, 0.3), seed ^ 0xF4) {
                        let k = cover * (0.25 + 0.4 * strength) * (1.0 - lips);
                        c = [c[0] * (1.0 - 0.28 * k), c[1] * (1.0 - 0.42 * k), c[2] * (1.0 - 0.52 * k)];
                    }
                }
            }
            if d.moles > 0.0 {
                if let Some((cover, _)) = dots(p, 0.03, d.moles * 0.22, (0.05, 0.1), seed ^ 0x40) {
                    let k = cover * (1.0 - lips);
                    c = [c[0] * (1.0 - 0.55 * k), c[1] * (1.0 - 0.63 * k), c[2] * (1.0 - 0.68 * k)];
                }
            }

            let paint = |c: &mut [f32; 3], mask: f32, density: f32, length: f32, cell: f32, salt: u32| {
                if mask <= 0.0 {
                    return;
                }
                let n = vnoise(scale(p, cell), seed ^ salt);
                let strands = smoothstep(0.78 - 0.45 * density, 0.93 - 0.45 * density, n) * (0.45 + 0.5 * length);
                let solid = length * density * 0.75 * (0.8 + 0.2 * vnoise(scale(p, 0.01), seed ^ salt ^ 1));
                let shade = 0.75 + 0.35 * n;
                *c = lerp3(*c, hair.map(|h| h * shade), (mask * strands.max(solid)).clamp(0.0, 1.0));
            };
            if let Some(style) = facial {
                let m = self.marks.beard(style, p) * (1.0 - lips) * hair_age;
                let (density, length) = if style == "builtin:stubble" { (spec.hair.facial.density, spec.hair.facial.length.min(0.15)) } else { (spec.hair.facial.density, spec.hair.facial.length) };
                paint(&mut c, m, density, length, 0.0011, 0xB1);
            }
            if buzz {
                let m = self.marks.scalp(p);
                paint(&mut c, m, spec.hair.scalp.density, spec.hair.scalp.length.min(0.4), 0.0010, 0x5C);
            }
            if body_hair {
                let m = self.marks.body_hair(p, g.sex) * hair_age;
                paint(&mut c, m * 0.8, spec.hair.body.density, spec.hair.body.length * 0.5, 0.0016, 0xB0);
            }

            let o = i as usize * 4;
            for k in 0..3 {
                rgba[o + k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        Image { width: self.size, height: self.size, rgba }
    }
}

// ---------------------------------------------------------------- eyes

pub struct EyeBaker {
    width: u32,
    height: u32,
    base: Vec<u8>,
    mask: Vec<u8>,
    irises: Vec<IrisDisc>,
}

impl EyeBaker {
    pub fn new(pack: &AssetPack) -> Result<EyeBaker, String> {
        let e = &pack.eye;
        let base = texture(pack, &e.texture)?;
        let mask = texture(pack, &e.iris_mask)?;
        if base.channels != 4 || mask.channels != 1 || (base.width, base.height) != (mask.width, mask.height) {
            return Err("eye textures have unexpected formats".into());
        }
        Ok(EyeBaker { width: base.width, height: base.height, base: base.data, mask: mask.data, irises: e.irises.clone() })
    }

    pub fn bake(&self, spec: &CharacterSpec) -> Image {
        let s = &spec.surface;
        let left = rgb(s.eye_color).map(srgb_to_linear);
        let right = rgb(s.eye_color_right.unwrap_or(s.eye_color)).map(srgb_to_linear);
        let mut rgba = self.base.clone();
        let half = srgb_to_linear(0.5);
        for (i, &m) in self.mask.iter().enumerate() {
            if m == 0 {
                continue;
            }
            let (x, y) = (i as u32 % self.width, i as u32 / self.width);
            let uv = [(x as f32 + 0.5) / self.width as f32, 1.0 - (y as f32 + 0.5) / self.height as f32];
            let disc = self.irises.iter().min_by(|a, b| {
                let da = (uv[0] - a.center[0]).hypot(uv[1] - a.center[1]);
                let db = (uv[0] - b.center[0]).hypot(uv[1] - b.center[1]);
                da.total_cmp(&db)
            });
            let col = if disc.is_none_or(|d| d.left) { left } else { right };
            let t = m as f32 / 255.0;
            for k in 0..3 {
                let g = srgb_to_linear(self.base[i * 4 + k] as f32 / 255.0);
                let iris = linear_to_srgb(g / half * col[k]);
                let orig = self.base[i * 4 + k] as f32 / 255.0;
                rgba[i * 4 + k] = ((orig * (1.0 - t) + iris * t) * 255.0).round() as u8;
            }
        }
        Image { width: self.width, height: self.height, rgba }
    }
}

/// Linear-light multiplier for tinted parts (hair, eyebrows, eyelashes), so the
/// part shows the chosen hair colour on average. Eyelashes come out darker.
pub fn hair_tint(spec: &CharacterSpec, tint_mean: f32, eyelashes: bool) -> [f32; 3] {
    let c = rgb(spec.surface.hair_color).map(srgb_to_linear);
    let k = if eyelashes { 0.45 } else { 1.0 };
    c.map(|v| v * k / srgb_to_linear(tint_mean.max(0.05)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_darken_with_melanin_and_redden_with_hemoglobin() {
        let light = natural_tone(0.0, 0.5);
        let dark = natural_tone(1.0, 0.5);
        assert!(light.iter().zip(&dark).all(|(l, d)| l > d));
        let red = natural_tone(0.5, 1.0);
        let pale = natural_tone(0.5, 0.0);
        assert!(red[0] / red[1] > pale[0] / pale[1]);
    }

    #[test]
    fn noise_is_deterministic_and_in_range() {
        for i in 0..200 {
            let p = [i as f32 * 0.37, i as f32 * -0.11, 0.5];
            let v = vnoise(p, 7);
            assert!((0.0..=1.0).contains(&v));
            assert_eq!(v, vnoise(p, 7));
            assert!((0.0..=1.0).contains(&fbm(p, 3)));
        }
    }

    #[test]
    fn png_round_trip() {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[1, 2, 3, 4, 5, 6]).unwrap();
        }
        let d = decode_png(&bytes).unwrap();
        assert_eq!((d.width, d.height, d.channels), (2, 1, 3));
        assert_eq!(d.data, vec![1, 2, 3, 4, 5, 6]);
    }
}
