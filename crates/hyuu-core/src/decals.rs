//! Scars, birthmarks and tattoos placed on the skin.
//!
//! A decal is either built in (drawn here, so it suits any skin tone) or a
//! picture embedded in the character file as a PNG data URI
//! (`data:image/png;base64,...`), so characters and presets stay one file.
//! The skin compositor projects each decal onto the body around its centre,
//! in 3D, so decals cross UV seams cleanly.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::surface::{decode_png_rgba, fbm, smoothstep, vnoise, Image};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecalKind {
    Scar,
    Birthmark,
    Tattoo,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct BuiltinDecal {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: DecalKind,
    /// Height divided by width.
    pub aspect: f32,
}

pub const BUILTIN: &[BuiltinDecal] = &[
    BuiltinDecal { id: "builtin:scar_line", name: "Healed cut", kind: DecalKind::Scar, aspect: 0.25 },
    BuiltinDecal { id: "builtin:scar_stitched", name: "Stitched cut", kind: DecalKind::Scar, aspect: 0.3 },
    BuiltinDecal { id: "builtin:scar_claw", name: "Claw marks", kind: DecalKind::Scar, aspect: 1.0 },
    BuiltinDecal { id: "builtin:scar_round", name: "Burn scar", kind: DecalKind::Scar, aspect: 1.0 },
    BuiltinDecal { id: "builtin:birthmark_port_wine", name: "Port-wine stain", kind: DecalKind::Birthmark, aspect: 0.8 },
    BuiltinDecal { id: "builtin:birthmark_cafe", name: "Café-au-lait spot", kind: DecalKind::Birthmark, aspect: 0.7 },
    BuiltinDecal { id: "builtin:birthmark_slate", name: "Slate-grey patch", kind: DecalKind::Birthmark, aspect: 0.8 },
    BuiltinDecal { id: "builtin:tattoo_star", name: "Star (outline)", kind: DecalKind::Tattoo, aspect: 1.0 },
    BuiltinDecal { id: "builtin:tattoo_band", name: "Zigzag band", kind: DecalKind::Tattoo, aspect: 0.25 },
];

pub fn builtin(id: &str) -> Option<&'static BuiltinDecal> {
    BUILTIN.iter().find(|d| d.id == id)
}

pub const DATA_URI_PREFIX: &str = "data:image/png;base64,";

/// A square PNG picture of a built-in decal on plain skin, for pickers.
pub fn thumbnail(id: &str, size: u32) -> Option<Vec<u8>> {
    let b = builtin(id)?;
    let src = Source::Builtin(b);
    let skin = [0.80f32, 0.60, 0.48];
    // Fit the decal into the square with a small margin; scars get a darker
    // backdrop so the pale tissue shows.
    let (w, h) = if b.aspect <= 1.0 { (0.9, 0.9 * b.aspect) } else { (0.9 / b.aspect, 0.9) };
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = ((x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
            let (s, t) = ((fx - 0.5) / w + 0.5, (fy - 0.5) / h + 0.5);
            let base = if b.kind == DecalKind::Scar { [0.62, 0.43, 0.33] } else { skin };
            let c = match src.sample(s, t, 7) {
                Some(m) => {
                    let a = m.alpha.clamp(0.0, 1.0);
                    let target = match m.effect {
                        Effect::Scar => [base[0] * 1.04 + 0.08, base[1] * 0.96 + 0.05, base[2] * 0.96 + 0.06],
                        Effect::Multiply(k) => [base[0] * k[0], base[1] * k[1], base[2] * k[2]],
                    };
                    let a = if matches!(m.effect, Effect::Scar) { a * 0.8 } else { a };
                    std::array::from_fn::<f32, 3, _>(|i| base[i] + (target[i] - base[i]) * a)
                }
                None => base,
            };
            rgba.extend(c.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            rgba.push(255);
        }
    }
    Some(crate::surface::encode_png(&Image { width: size, height: size, rgba }, false))
}

/// What a decal does at one point of the skin.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    /// Coverage 0..1 (before the decal's opacity).
    pub alpha: f32,
    pub effect: Effect,
    /// Bump, roughly -1..1 (raised scar tissue is positive).
    pub height: f32,
    pub roughness: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Effect {
    /// Lighter, pinker scar tissue.
    Scar,
    /// Multiplies the skin colour (ink, pigment), sRGB 0..1.
    Multiply([f32; 3]),
}

pub(crate) enum Source {
    Builtin(&'static BuiltinDecal),
    Image(Arc<Image>),
}

impl Source {
    pub fn aspect(&self) -> f32 {
        match self {
            Source::Builtin(b) => b.aspect,
            Source::Image(img) => img.height as f32 / img.width.max(1) as f32,
        }
    }

    /// `s` runs left to right and `t` top to bottom, both 0..1.
    pub fn sample(&self, s: f32, t: f32, seed: u32) -> Option<Mark> {
        if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
            return None;
        }
        match self {
            Source::Builtin(b) => draw_builtin(b.id, s, t, seed),
            Source::Image(img) => {
                let px = sample_bilinear(img, s, t);
                (px[3] > 0.003).then_some(Mark { alpha: px[3], effect: Effect::Multiply([px[0], px[1], px[2]]), height: 0.0, roughness: None })
            }
        }
    }
}

fn sample_bilinear(img: &Image, s: f32, t: f32) -> [f32; 4] {
    let (w, h) = (img.width as f32, img.height as f32);
    let x = (s * w - 0.5).clamp(0.0, w - 1.0);
    let y = (t * h - 0.5).clamp(0.0, h - 1.0);
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(img.width - 1), (y0 + 1).min(img.height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = |x: u32, y: u32| {
        let o = (y * img.width + x) as usize * 4;
        std::array::from_fn::<f32, 4, _>(|k| img.rgba[o + k] as f32 / 255.0)
    };
    let (a, b, c, d) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
}

const INK: [f32; 3] = [0.13, 0.15, 0.21];

/// Coverage of a tapered line of half-width `hw` at distance `d` from its centre line.
fn line(d: f32, hw: f32) -> f32 {
    1.0 - smoothstep(hw * 0.55, hw, d.abs())
}

fn draw_builtin(id: &str, s: f32, t: f32, seed: u32) -> Option<Mark> {
    let n2 = |x: f32, y: f32, salt: u32| vnoise([x, y, 0.5], seed ^ salt);
    let f2 = |x: f32, y: f32, salt: u32| fbm([x, y, 0.5], seed ^ salt);
    let taper = |x: f32| (std::f32::consts::PI * x).sin().max(0.0).powf(0.6);
    let scar = |a: f32, height: f32| (a > 0.003).then_some(Mark { alpha: a, effect: Effect::Scar, height: height * a, roughness: Some(0.34) });
    let tint = |a: f32, c: [f32; 3]| (a > 0.003).then_some(Mark { alpha: a, effect: Effect::Multiply(c), height: 0.0, roughness: None });
    match id {
        "builtin:scar_line" => {
            let wob = (n2(s * 5.0, 0.0, 0x11) - 0.5) * 0.25;
            scar(line(t - 0.5 - wob, 0.2 * taper(s)), 0.8)
        }
        "builtin:scar_stitched" => {
            let wob = (n2(s * 4.0, 0.0, 0x12) - 0.5) * 0.15;
            let d = t - 0.5 - wob;
            let cut = line(d, 0.11 * taper(s));
            // Stitch marks across the cut, and their needle holes.
            let k = (s * 9.0).fract() - 0.5;
            let inside = s > 0.06 && s < 0.94;
            let stitch = if inside { line(k / 9.0 * 4.0, 0.02) * (1.0 - smoothstep(0.3, 0.38, d.abs())) } else { 0.0 };
            let hole = if inside { 1.0 - smoothstep(0.02, 0.045, ((k / 9.0 * 4.0).powi(2) + (d.abs() - 0.36).powi(2) * 0.3).sqrt()) } else { 0.0 };
            scar(cut.max(stitch * 0.8).max(hole * 0.7), 0.6)
        }
        "builtin:scar_claw" => {
            let along = (s + t) * std::f32::consts::FRAC_1_SQRT_2;
            let across = (s - t) * std::f32::consts::FRAC_1_SQRT_2;
            let x = (along - 0.12) / 1.18;
            let a = [-0.2f32, 0.0, 0.2]
                .iter()
                .enumerate()
                .map(|(k, &c)| {
                    let wob = (n2(along * 4.0, k as f32 * 3.0, 0x13) - 0.5) * 0.04;
                    line(across - c - wob, 0.05 * taper(x.clamp(0.0, 1.0)))
                })
                .fold(0.0, f32::max);
            scar(a, 0.7)
        }
        "builtin:scar_round" => {
            let r = ((s - 0.5).hypot(t - 0.5)) * 2.0;
            let edge = 0.78 + (f2(s * 4.0, t * 4.0, 0x14) - 0.5) * 0.35;
            let a = 1.0 - smoothstep(edge - 0.12, edge, r);
            let height = if r > edge - 0.2 { 0.5 } else { -0.3 + 0.3 * f2(s * 9.0, t * 9.0, 0x15) };
            scar(a, height)
        }
        "builtin:birthmark_port_wine" => {
            let r = ((s - 0.5).hypot(t - 0.5)) * 2.0;
            let v = f2(s * 3.0, t * 3.0, 0x21) * 1.4 - r * 0.75;
            tint(smoothstep(0.08, 0.16, v) * 0.85, [0.80, 0.42, 0.50])
        }
        "builtin:birthmark_cafe" => {
            let r = ((s - 0.5).hypot(t - 0.5)) * 2.0;
            let edge = 0.85 + (f2(s * 3.0, t * 3.0, 0x22) - 0.5) * 0.25;
            tint((1.0 - smoothstep(edge - 0.15, edge, r)) * 0.75, [0.86, 0.73, 0.61])
        }
        "builtin:birthmark_slate" => {
            let r = ((s - 0.5).hypot(t - 0.5)) * 2.0;
            let v = 1.0 - r + (f2(s * 2.5, t * 2.5, 0x23) - 0.5) * 0.6;
            tint(smoothstep(0.0, 0.45, v) * 0.7, [0.70, 0.75, 0.88])
        }
        "builtin:tattoo_star" => {
            let (x, y) = (s - 0.5, 0.5 - t);
            let r = x.hypot(y);
            let ang = y.atan2(x) - std::f32::consts::FRAC_PI_2;
            let sector = std::f32::consts::TAU / 5.0;
            let a = (ang.rem_euclid(sector) / sector - 0.5).abs() * 2.0; // 0 at a point, 1 between points
            let radius = 0.47 - a * 0.27;
            tint(line(r - radius, 0.028), INK)
        }
        "builtin:tattoo_band" => {
            let tri = ((s * 8.0).fract() - 0.5).abs() * 2.0;
            let zig = 0.5 + (tri - 0.5) * 0.5;
            let a = line(t - 0.12, 0.06).max(line(t - 0.88, 0.06)).max(line(t - zig, 0.05));
            tint(a, INK)
        }
        _ => None,
    }
}

/// Decodes an embedded picture (`data:image/png;base64,...`).
pub fn decode_data_uri(uri: &str) -> Result<Image, String> {
    let data = uri.strip_prefix(DATA_URI_PREFIX).ok_or("only PNG pictures can be embedded")?;
    let bytes = base64_decode(data)?;
    decode_png_rgba(&bytes)
}

fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a') as u32 + 26),
            b'0'..=b'9' => Some((c - b'0') as u32 + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= val(c).ok_or("bad base64 data")? << (18 - 6 * i);
        }
        let bytes = acc.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    Ok(out)
}

/// Decoded embedded pictures, kept between bakes.
#[derive(Default)]
pub(crate) struct ImageCache(Mutex<HashMap<u64, Arc<Image>>>);

impl ImageCache {
    pub fn source(&self, image: &str) -> Option<Source> {
        if let Some(b) = builtin(image) {
            return Some(Source::Builtin(b));
        }
        if !image.starts_with(DATA_URI_PREFIX) {
            return None; // Files next to the character are resolved by the desktop app before baking.
        }
        let key = fnv(image.as_bytes());
        let mut cache = self.0.lock().ok()?;
        if let Some(img) = cache.get(&key) {
            return Some(Source::Image(img.clone()));
        }
        let img = Arc::new(decode_data_uri(image).ok()?);
        if cache.len() > 32 {
            cache.clear();
        }
        cache.insert(key, img.clone());
        Some(Source::Image(img))
    }
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_known_values() {
        assert_eq!(base64_decode("TWFu").unwrap(), b"Man");
        assert_eq!(base64_decode("TWE=").unwrap(), b"Ma");
        assert_eq!(base64_decode("TQ==").unwrap(), b"M");
        assert!(base64_decode("T!==").is_err());
    }

    #[test]
    fn every_builtin_draws_something_in_the_middle_area() {
        for b in BUILTIN {
            let src = Source::Builtin(b);
            let hits = (0..40).flat_map(|i| (0..40).map(move |j| ((i as f32 + 0.5) / 40.0, (j as f32 + 0.5) / 40.0))).filter(|&(s, t)| src.sample(s, t, 7).is_some()).count();
            assert!(hits > 20, "{} covers {hits} of 1600 samples", b.id);
            assert!(hits < 1500, "{} covers nearly everything", b.id);
            assert!(src.sample(1.5, 0.5, 7).is_none());
        }
    }
}
