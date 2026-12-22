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

/// Most pixels a picture may have (8192 x 8192). Pictures come embedded in
/// shared files, and a few kilobytes of PNG can unpack to gigabytes.
const MAX_PIXELS: u64 = 8192 * 8192;

fn decode_png(bytes: &[u8]) -> Result<Decoded, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w as u64 * h as u64 > MAX_PIXELS {
        return Err(format!("the picture is too large ({w} x {h} pixels)"));
    }
    let size = reader.output_buffer_size().ok_or("PNG too large")?;
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    data.truncate(info.buffer_size());
    Ok(Decoded { width: info.width, height: info.height, channels: info.color_type.samples(), data })
}

/// Decodes a PNG into RGBA8.
pub fn decode_png_rgba(bytes: &[u8]) -> Result<Image, String> {
    let d = decode_png(bytes)?;
    let px = (d.width * d.height) as usize;
    if d.data.len() < px * d.channels {
        return Err("PNG data is short".into());
    }
    let mut rgba = Vec::with_capacity(px * 4);
    for p in d.data.chunks_exact(d.channels).take(px) {
        match d.channels {
            1 => rgba.extend_from_slice(&[p[0], p[0], p[0], 255]),
            2 => rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]),
            3 => rgba.extend_from_slice(&[p[0], p[1], p[2], 255]),
            _ => rgba.extend_from_slice(&p[..4]),
        }
    }
    Ok(Image { width: d.width, height: d.height, rgba })
}

/// Encodes an image as PNG; `alpha` false drops the alpha channel.
pub fn encode_png(img: &Image, alpha: bool) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut w = enc.write_header().expect("PNG header");
        if alpha {
            w.write_image_data(&img.rgba).expect("PNG data");
        } else {
            let rgb: Vec<u8> = img.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            w.write_image_data(&rgb).expect("PNG data");
        }
    }
    out
}

/// Decodes one of the pack's textures into RGBA8.
pub fn pack_texture_rgba(pack: &AssetPack, name: &str) -> Result<Image, String> {
    let t = pack.texture(name).ok_or_else(|| format!("texture {name} missing"))?;
    decode_png_rgba(&t.png).map_err(|e| format!("{name}: {e}"))
}

fn texture(pack: &AssetPack, name: &str) -> Result<Decoded, String> {
    let t = pack.texture(name).ok_or_else(|| format!("texture {name} missing"))?;
    decode_png(&t.png).map_err(|e| format!("{name}: {e}"))
}

// ---------------------------------------------------------------- colour

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn linear_to_srgb(c: f32) -> f32 {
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

pub(crate) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Value noise in 0..1.
pub(crate) fn vnoise(p: [f32; 3], seed: u32) -> f32 {
    let i = p.map(|c| c.floor());
    let f = [p[0] - i[0], p[1] - i[1], p[2] - i[2]].map(|t| t * t * (3.0 - 2.0 * t));
    let (x, y, z) = (i[0] as i32, i[1] as i32, i[2] as i32);
    let v = |dx, dy, dz| unit(hash(x + dx, y + dy, z + dz, seed));
    let lx = |dy, dz| v(0, dy, dz) + (v(1, dy, dz) - v(0, dy, dz)) * f[0];
    let ly = |dz| lx(0, dz) + (lx(1, dz) - lx(0, dz)) * f[1];
    ly(0) + (ly(1) - ly(0)) * f[2]
}

pub(crate) fn fbm(p: [f32; 3], seed: u32) -> f32 {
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
pub(crate) struct Landmarks {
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

/// See [`Landmarks::beard_place`].
pub(crate) struct BeardPlace {
    pub moustache: f32,
    pub chin: f32,
}

impl Landmarks {
    pub(crate) fn new(pack: &AssetPack) -> Result<Landmarks, String> {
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

    /// Facial hair coverage for a style (0..1), before density.
    pub(crate) fn beard(&self, style: &str, p: [f32; 3]) -> f32 {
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
        // Below a line from the nose wing up to the sideburns, in front of the ears.
        let line = if ax < 0.026 { nose_v } else { nose_v - 0.07 + smoothstep(0.03, 0.075, ax) * 0.42 };
        let face = (1.0 - smoothstep(line - 0.04, line + 0.02, v)) * smoothstep(0.0, 0.015, z);
        // Under the chin, down the front of the throat.
        let throat = smoothstep(-0.34, -0.22, v) * smoothstep(0.025, 0.05, z) * (1.0 - smoothstep(0.045, 0.065, ax));
        // The jaw side stops just under the jawline; only the throat goes lower.
        let lower = if v < 0.0 { throat.max(face * smoothstep(0.03, 0.06, z) * smoothstep(-0.14, -0.04, v)) } else { face };
        // Hair stays in front of the ear and its lobe.
        let ear = 0.034 + 0.030 * smoothstep(self.eye_y - 0.066, self.eye_y - 0.050, y);
        // Beards have a trimmed neckline, higher towards the ears.
        let lower = if style == "builtin:stubble" { lower } else { lower * smoothstep(-0.06, 0.03, v - 0.30 * smoothstep(0.03, 0.075, ax)) * smoothstep(ear, ear + 0.010, z) };
        match style {
            "builtin:mustache" | "builtin:handlebar" => mustache,
            "builtin:goatee" => mustache.max(goatee),
            "builtin:full_beard" | "builtin:stubble" => lower.max(mustache),
            // Along the jaw and chin, without a moustache.
            "builtin:chin_curtain" => lower * (1.0 - smoothstep(mouth_v - 0.10, mouth_v - 0.04, v) * (1.0 - smoothstep(0.045, 0.060, ax))),
            // Wide sideburns joined by a moustache, with a bare chin.
            "builtin:mutton_chops" => mustache.max(lower * smoothstep(0.024, 0.036, ax)),
            _ => 0.0,
        }
    }

    /// Whether a place on the face belongs to the moustache, and how close it
    /// is to the point of the chin (both 0..1).
    pub(crate) fn beard_place(&self, p: [f32; 3]) -> BeardPlace {
        let u = self.eye_y - self.chin_y;
        let v = (p[1] - self.chin_y) / u;
        let mouth_v = (self.mouth_y - self.chin_y) / u;
        let ax = p[0].abs();
        BeardPlace {
            moustache: if v > mouth_v && ax < 0.034 && p[2] > 0.09 { 1.0 } else { 0.0 },
            chin: (1.0 - smoothstep(0.010, 0.056, ax)) * (1.0 - smoothstep(0.02, mouth_v, v)) * smoothstep(0.04, 0.09, p[2]),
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

    /// Anime cheek blush: a soft oval on each cheek.
    fn blush(&self, p: [f32; 3]) -> f32 {
        let q = [p[0].abs(), p[1], p[2]];
        let c = [0.040, self.nose_y + 0.004, 0.118];
        let d = (((q[0] - c[0]) / 0.020).powi(2) + ((q[1] - c[1]) / 0.011).powi(2)).sqrt();
        (1.0 - smoothstep(0.35, 1.0, d)) * smoothstep(0.08, 0.1, q[2])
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

struct Texel {
    /// Index into the image.
    index: u32,
    /// Body triangle it lies on.
    tri: u32,
    /// Rest-shape position.
    pos: [f32; 3],
}

struct BodyTri {
    /// UV corners (v up, as stored in the mesh).
    uv: [[f32; 2]; 3],
    pos: [[f32; 3]; 3],
    normal: [f32; 3],
}

/// The skin textures of one character.
pub struct SkinMaps {
    /// sRGB colour.
    pub color: Image,
    /// Tangent-space normal map (OpenGL convention: green points up in UV space).
    pub normal: Option<Image>,
    /// Occlusion in red, roughness in green, metalness (zero) in blue.
    pub orm: Option<Image>,
}

/// Prepared skin data for one texture size; reuse it for every bake.
pub struct SkinBaker {
    size: u32,
    texels: Vec<Texel>,
    tris: Vec<BodyTri>,
    covered: Vec<bool>,
    details: Vec<DetailMap>,
    marks: Landmarks,
    images: crate::decals::ImageCache,
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt().max(1e-12);
    a.map(|v| v / l)
}

/// A decal ready to project: centre, axes and size on the rest shape.
struct PlacedDecal {
    source: crate::decals::Source,
    center: [f32; 3],
    normal: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    width: f32,
    height: f32,
    opacity: f32,
    seed: u32,
}

impl SkinBaker {
    pub fn new(pack: &AssetPack, size: u32) -> Result<SkinBaker, String> {
        let body = pack.face_group("body").ok_or("no body face group")?;
        let r = &pack.render;
        let tris_idx = &r.indices[body.start as usize..(body.start + body.count) as usize];
        let s = size as f32;
        let mut covered = vec![false; (size * size) as usize];
        let mut texels = Vec::new();
        let mut tris = Vec::new();
        for t in tris_idx.chunks_exact(3) {
            let t = [t[0], t[1], t[2]];
            let tuv = t.map(|i| r.uvs[i as usize]);
            let uv = tuv.map(|u| [u[0] * s, (1.0 - u[1]) * s]);
            let pos = t.map(|i| pack.positions[r.source_vertex[i as usize] as usize]);
            let area = (uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1]) - (uv[2][0] - uv[0][0]) * (uv[1][1] - uv[0][1]);
            if area.abs() < 1e-9 {
                continue;
            }
            let tri = tris.len() as u32;
            tris.push(BodyTri { uv: tuv, pos, normal: norm3(cross3(sub3(pos[1], pos[0]), sub3(pos[2], pos[0]))) });
            let x0 = uv.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
            let x1 = uv.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil().min(s - 1.0) as u32;
            let y0 = uv.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
            let y1 = uv.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil().min(s - 1.0) as u32;
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let i = (y * size + x) as usize;
                    if covered[i] {
                        continue;
                    }
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let e = |a: [f32; 2], b: [f32; 2]| ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / area;
                    let w = [e(uv[1], uv[2]), e(uv[2], uv[0]), e(uv[0], uv[1])];
                    if w.iter().all(|&v| v >= -0.03) {
                        covered[i] = true;
                        let p = std::array::from_fn(|k| w[0] * pos[0][k] + w[1] * pos[1][k] + w[2] * pos[2][k]);
                        texels.push(Texel { index: i as u32, tri, pos: p });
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
        Ok(SkinBaker { size, texels, tris, covered, details, marks: Landmarks::new(pack)?, images: Default::default() })
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    /// The rest-shape point and outward normal under a UV position (v up).
    pub fn surface_point(&self, uv: [f32; 2]) -> Option<([f32; 3], [f32; 3])> {
        self.tris.iter().find_map(|t| {
            let [a, b, c] = t.uv;
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-12 {
                return None;
            }
            let e = |p: [f32; 2], q: [f32; 2]| ((q[0] - p[0]) * (uv[1] - p[1]) - (q[1] - p[1]) * (uv[0] - p[0])) / area;
            let w = [e(b, c), e(c, a), e(a, b)];
            w.iter().all(|&v| v >= -1e-4).then(|| (std::array::from_fn(|k| w[0] * t.pos[0][k] + w[1] * t.pos[1][k] + w[2] * t.pos[2][k]), t.normal))
        })
    }

    fn placed_decals(&self, spec: &CharacterSpec) -> Vec<PlacedDecal> {
        let d = &spec.surface.details;
        let mut out = Vec::new();
        for (list, decals) in [(1u32, &d.birthmarks), (2, &d.scars), (3, &d.tattoos)] {
            for (i, dec) in decals.iter().enumerate() {
                let Some(source) = self.images.source(&dec.image) else { continue };
                let Some((center, normal)) = self.surface_point(dec.uv_center) else { continue };
                // "Up" is the body's up direction laid onto the skin (or forward on top surfaces).
                let lay = |v: [f32; 3]| {
                    let p = sub3(v, normal.map(|k| k * dot3(v, normal)));
                    (dot3(p, p) > 1e-4).then(|| norm3(p))
                };
                let up0 = lay([0.0, 1.0, 0.0]).or_else(|| lay([0.0, 0.0, 1.0])).unwrap_or([1.0, 0.0, 0.0]);
                let right0 = cross3(up0, normal);
                let (sa, ca) = dec.rotation_deg.to_radians().sin_cos();
                let right = std::array::from_fn(|k| right0[k] * ca + up0[k] * sa);
                let up = std::array::from_fn(|k| up0[k] * ca - right0[k] * sa);
                let width = dec.scale.max(0.001);
                out.push(PlacedDecal {
                    height: width * source.aspect(),
                    source,
                    center,
                    normal,
                    right,
                    up,
                    width,
                    opacity: dec.opacity,
                    seed: spec.seed ^ (list << 16) ^ i as u32,
                });
            }
        }
        out
    }

    /// The colour texture (for the live preview).
    pub fn bake(&self, spec: &CharacterSpec) -> Image {
        self.bake_maps(spec, false).color
    }

    /// Colour, and with `extra` also the normal and occlusion/roughness maps
    /// (for export). Exported maps are padded past UV island edges so
    /// filtering doesn't pick up the background.
    pub fn bake_maps(&self, spec: &CharacterSpec, extra: bool) -> SkinMaps {
        let s = &spec.surface;
        let d = &s.details;
        let g = &spec.global;
        let seed = spec.seed;
        let tone = skin_tone(&s.skin);
        let pale = if s.skin.custom_color.is_some() { lerp3(tone, [0.95, 0.92, 0.9], 0.6) } else { natural_tone(0.0, s.skin.hemoglobin * 0.8) };
        let hair = rgb(s.hair_color);
        let hair_age = crate::beard::maturity(g.age_years as f64);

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

        // Beards are real hair (see `beard`); only stubble is drawn on the skin.
        let facial = spec.hair.facial.style.as_deref().filter(|s| *s == "builtin:stubble" && spec.hair.facial.density > 0.0 && hair_age > 0.0);
        let buzz = spec.hair.scalp.style.as_deref() == Some("builtin:buzz");
        let body_hair = spec.hair.body.style.is_some() && spec.hair.body.density > 0.0 && hair_age > 0.0;

        // The art style: skin detail (down to flat colour), blush and lip tint.
        let look = crate::style::look(spec);
        let detail = look.skin_detail;
        let flat = (1.0 - detail).clamp(0.0, 1.0);

        let n = (self.size * self.size) as usize;
        let fill = tone.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut rgba = Vec::with_capacity(n * 4);
        for _ in 0..n {
            rgba.extend_from_slice(&[fill[0], fill[1], fill[2], 255]);
        }
        let mut heights = if extra { vec![0f32; n] } else { Vec::new() };
        let mut rough = if extra { vec![0.52f32; n] } else { Vec::new() };
        let pore_bump = 0.12 + 0.6 * d.pores;

        for tx in &self.texels {
            let (i, p) = (tx.index, tx.pos);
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
            let ratio = if flat > 0.0 { lerp3(ratio, lerp3([1.0; 3], [1.08, 0.9, 0.92], lips), flat) } else { ratio };
            let mut h = (0.3 * ratio[0] + 0.59 * ratio[1] + 0.11 * ratio[2] - 1.0) * 0.5;
            let mut r = 0.52 + (0.36 - 0.52) * lips;

            let mut c = tone;
            if d.vitiligo > 0.0 {
                let thr = 1.0 - d.vitiligo * 0.55;
                let patch = smoothstep(thr - 0.03, thr + 0.03, fbm(scale(p, 0.05), seed ^ 0x51));
                c = lerp3(c, pale, patch);
            }
            c = [c[0] * ratio[0], c[1] * ratio[1], c[2] * ratio[2]];

            if (d.pores > 0.0 || extra) && detail > 0.0 {
                let v = (vnoise(scale(p, 0.0007), seed ^ 0x77) - 0.5) * detail;
                c = c.map(|ch| ch * (1.0 + v * 0.16 * d.pores));
                h += v * 0.5 * pore_bump * (1.0 - lips);
                r += v * 0.06;
            }
            if detail != 1.0 {
                h *= detail;
                r += (0.8 - r) * flat;
            }
            if look.blush > 0.0 {
                let b = (self.marks.blush(p) * look.blush).min(1.0);
                if b > 0.0 {
                    c = lerp3(c, [c[0] * 1.02, c[1] * 0.78, c[2] * 0.8], b);
                }
            }
            if look.lip_tint > 0.0 && lips > 0.0 {
                c = lerp3(c, [c[0] * 1.04, c[1] * 0.72, c[2] * 0.78], (lips * look.lip_tint).min(1.0));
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
                    h += 0.25 * k;
                }
            }

            let paint = |c: &mut [f32; 3], mask: f32, density: f32, length: f32, cell: f32, salt: u32| -> f32 {
                if mask <= 0.0 {
                    return 0.0;
                }
                let n = vnoise(scale(p, cell), seed ^ salt);
                let strands = smoothstep(0.78 - 0.45 * density, 0.93 - 0.45 * density, n) * (0.45 + 0.5 * length);
                let solid = length * density * 0.75 * (0.8 + 0.2 * vnoise(scale(p, 0.01), seed ^ salt ^ 1));
                let shade = 0.75 + 0.35 * n;
                let k = (mask * strands.max(solid)).clamp(0.0, 1.0);
                *c = lerp3(*c, hair.map(|h| h * shade), k);
                k
            };
            let mut hair_cover = 0.0f32;
            if let Some(style) = facial {
                let m = self.marks.beard(style, p) * (1.0 - lips) * hair_age;
                let (density, length) = (spec.hair.facial.density, spec.hair.facial.length.min(0.15));
                hair_cover = hair_cover.max(paint(&mut c, m, density, length, 0.0011, 0xB1));
            }
            if buzz {
                let m = self.marks.scalp(p);
                hair_cover = hair_cover.max(paint(&mut c, m, spec.hair.scalp.density, spec.hair.scalp.length.min(0.4), 0.0010, 0x5C));
            }
            if body_hair {
                let m = self.marks.body_hair(p, g.sex) * hair_age;
                hair_cover = hair_cover.max(paint(&mut c, m * 0.8, spec.hair.body.density, spec.hair.body.length * 0.5, 0.0016, 0xB0));
            }

            let o = i as usize * 4;
            for k in 0..3 {
                rgba[o + k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            if extra {
                heights[i as usize] = h;
                rough[i as usize] = r + (0.72 - r) * hair_cover;
            }
        }

        // Decals, projected onto the rest shape around their centres.
        for dec in self.placed_decals(spec) {
            let reach = dec.width.max(dec.height) * 0.75;
            for tx in &self.texels {
                let dv = sub3(tx.pos, dec.center);
                if dot3(dv, dv) > reach * reach {
                    continue;
                }
                let depth = dot3(dv, dec.normal);
                if depth < -0.35 * reach || depth > 0.5 * reach || dot3(self.tris[tx.tri as usize].normal, dec.normal) < 0.2 {
                    continue;
                }
                let s_ = dot3(dv, dec.right) / dec.width + 0.5;
                let t_ = 0.5 - dot3(dv, dec.up) / dec.height;
                let Some(mark) = dec.source.sample(s_, t_, dec.seed) else { continue };
                let a = (mark.alpha * dec.opacity).clamp(0.0, 1.0);
                let o = tx.index as usize * 4;
                let c: [f32; 3] = std::array::from_fn(|k| rgba[o + k] as f32 / 255.0);
                let out = match mark.effect {
                    crate::decals::Effect::Scar => lerp3(c, [c[0] * 1.04 + 0.08, c[1] * 0.96 + 0.05, c[2] * 0.96 + 0.06], a * 0.8),
                    crate::decals::Effect::Multiply(m) => lerp3(c, [c[0] * m[0], c[1] * m[1], c[2] * m[2]], a),
                };
                for k in 0..3 {
                    rgba[o + k] = (out[k].clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                if extra {
                    heights[tx.index as usize] += mark.height * dec.opacity;
                    if let Some(r) = mark.roughness {
                        let cur = &mut rough[tx.index as usize];
                        *cur += (r - *cur) * a;
                    }
                }
            }
        }

        let mut color = Image { width: self.size, height: self.size, rgba };
        if !extra {
            return SkinMaps { color, normal: None, orm: None };
        }

        // Normal map from the height field (neighbours outside the UV islands count as flat).
        let size = self.size as usize;
        let k = 2.0 * self.size as f32 / 1024.0;
        let h_at = |x: isize, y: isize, here: f32| -> f32 {
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                return here;
            }
            let i = y as usize * size + x as usize;
            if self.covered[i] { heights[i] } else { here }
        };
        let mut normal = vec![0u8; n * 4];
        let mut orm = vec![0u8; n * 4];
        for i in 0..n {
            let (x, y) = ((i % size) as isize, (i / size) as isize);
            let here = heights[i];
            let dx = (h_at(x + 1, y, here) - h_at(x - 1, y, here)) * 0.5;
            let dy = (h_at(x, y + 1, here) - h_at(x, y - 1, here)) * 0.5;
            let v = norm3([-dx * k, dy * k, 1.0]);
            normal[i * 4..i * 4 + 4].copy_from_slice(&[((v[0] * 0.5 + 0.5) * 255.0).round() as u8, ((v[1] * 0.5 + 0.5) * 255.0).round() as u8, ((v[2] * 0.5 + 0.5) * 255.0).round() as u8, 255]);
            let ao = (1.0 + here.min(0.0) * 0.6).clamp(0.55, 1.0);
            orm[i * 4..i * 4 + 4].copy_from_slice(&[(ao * 255.0).round() as u8, (rough[i].clamp(0.05, 1.0) * 255.0).round() as u8, 0, 255]);
        }
        let mut normal = Image { width: self.size, height: self.size, rgba: normal };
        let mut orm = Image { width: self.size, height: self.size, rgba: orm };
        let pad = (self.size / 128).max(4);
        for img in [&mut color, &mut normal, &mut orm] {
            dilate(img, &self.covered, pad);
        }
        SkinMaps { color, normal: Some(normal), orm: Some(orm) }
    }
}

/// Grows UV islands outward by `passes` texels, copying the nearest covered
/// neighbour, so texture filtering at seams doesn't pick up background.
pub fn dilate(img: &mut Image, covered: &[bool], passes: u32) {
    let (w, h) = (img.width as usize, img.height as usize);
    let mut done = covered.to_vec();
    for _ in 0..passes {
        let mut next = done.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if done[i] {
                    continue;
                }
                let mut acc = [0u32; 4];
                let mut count = 0;
                for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if done[j] {
                        for k in 0..4 {
                            acc[k] += img.rgba[j * 4 + k] as u32;
                        }
                        count += 1;
                    }
                }
                if count > 0 {
                    for k in 0..4 {
                        img.rgba[i * 4 + k] = (acc[k] / count) as u8;
                    }
                    next[i] = true;
                }
            }
        }
        done = next;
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
        let look = crate::style::look(spec);
        if look.anime_eyes > 0.0 {
            self.paint_anime(&mut rgba, left, right, &look);
            return Image { width: self.width, height: self.height, rgba };
        }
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

impl EyeBaker {
    /// Anime eyes: a large, slightly tall iris with a dark rim, a gradient
    /// from a dark top to a lighter bottom, a big pupil and two white
    /// highlights, on a flat white eyeball. Blended over the realistic eye by
    /// `amount`.
    fn paint_anime(&self, rgba: &mut [u8], left: [f32; 3], right: [f32; 3], look: &crate::style::ResolvedLook) {
        let amount = look.anime_eyes.min(1.0);
        let sclera = [0.96f32, 0.965, 0.985];
        let (w, h) = (self.width as f32, self.height as f32);
        for i in 0..(self.width * self.height) as usize {
            let (x, y) = (i as u32 % self.width, i as u32 / self.width);
            let uv = [(x as f32 + 0.5) / w, 1.0 - (y as f32 + 0.5) / h];
            let Some(disc) = self.irises.iter().min_by(|a, b| {
                let da = (uv[0] - a.center[0]).hypot(uv[1] - a.center[1]) / a.radius;
                let db = (uv[0] - b.center[0]).hypot(uv[1] - b.center[1]) / b.radius;
                da.total_cmp(&db)
            }) else {
                continue;
            };
            // Only the eyeballs; the clear cornea's own patch of the texture stays as it is.
            if (uv[0] - disc.center[0]).hypot(uv[1] - disc.center[1]) > disc.radius * 2.6f32.max(1.6 * look.iris_size) {
                continue;
            }
            let col = if disc.left { left } else { right };
            let r = disc.radius * 1.45 * look.iris_size;
            let (dx, dy) = ((uv[0] - disc.center[0]) / r, (uv[1] - disc.center[1]) / (r * 1.12));
            let d = dx.hypot(dy);
            let mut c = sclera;
            if d < 1.0 {
                // Top of the iris is darker (shadow of the lid), bottom lighter.
                let grad = 0.5 + 0.5 * dy; // 0 at the bottom, 1 at the top
                let mut iris = col.map(|v| v * (1.35 - 0.95 * grad));
                // A lighter band low in the iris.
                let band = smoothstep(0.35, 0.6, d) * (1.0 - smoothstep(0.75, 0.9, d)) * smoothstep(0.1, -0.4, dy);
                iris = lerp3(iris, col.map(|v| (v * 1.9).min(1.0)), band * 0.6);
                // Dark rim and pupil.
                let rim = smoothstep(0.82, 0.9, d);
                iris = lerp3(iris, col.map(|v| v * 0.18), rim);
                let pupil = 1.0 - smoothstep(0.36, 0.42, d);
                iris = lerp3(iris, col.map(|v| v * 0.08), pupil);
                // Highlights (both eyes lit from the same side).
                let hl = |cx: f32, cy: f32, rx: f32, ry: f32| 1.0 - smoothstep(0.85, 1.0, ((dx - cx) / rx).hypot((dy - cy) / ry));
                let shine = hl(0.3, 0.38, 0.22, 0.18).max(0.85 * hl(-0.32, -0.42, 0.09, 0.08));
                iris = lerp3(iris, [1.0; 3], (shine * look.eye_highlights).min(1.0));
                let edge = 1.0 - smoothstep(0.97, 1.0, d);
                c = lerp3(sclera, iris, edge);
            }
            for k in 0..3 {
                let a = rgba[i * 4 + k] as f32 / 255.0;
                let b = linear_to_srgb(c[k].clamp(0.0, 1.0));
                rgba[i * 4 + k] = ((a * (1.0 - amount) + b * amount) * 255.0).round() as u8;
            }
        }
    }
}

/// Stylised hair: the strand texture flattened toward its average grey by
/// `1 - detail` (0 = one flat tone), with crisp cut-out edges below detail
/// 0.5. `img` is the grey + alpha strand texture; the tint stays in the
/// material colour as for realistic hair.
pub fn stylize_hair(img: &Image, tint_mean: f32, detail: f32) -> Image {
    let mut out = img.clone();
    let flat = (1.0 - detail).clamp(0.0, 1.0);
    if flat <= 0.0 {
        return out;
    }
    let mean = srgb_to_linear(tint_mean.clamp(0.05, 1.0));
    for px in out.rgba.chunks_exact_mut(4) {
        for k in 0..3 {
            let g = srgb_to_linear(px[k] as f32 / 255.0);
            px[k] = (linear_to_srgb(g + (mean - g) * flat) * 255.0).round() as u8;
        }
        if detail < 0.5 {
            px[3] = if px[3] >= 128 { 255 } else { 0 };
        }
    }
    out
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
    fn enormous_pictures_are_refused() {
        // A few kilobytes that would unpack to hundreds of megabytes.
        let side = 9000u32;
        let mut bytes = Vec::new();
        let mut enc = png::Encoder::new(&mut bytes, side, side);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::One);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&vec![0; (side as usize).div_ceil(8) * side as usize]).unwrap();
        w.finish().unwrap();
        assert!(bytes.len() < 1 << 20);
        assert!(decode_png_rgba(&bytes).is_err());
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
