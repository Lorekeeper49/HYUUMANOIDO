//! Wings: feathered, bat, butterfly and dragonfly.
//!
//! Each wing lies in a gently curved sheet that stands on the back between
//! the shoulder blades. Shapes are drawn in the sheet's own coordinates (`u`
//! out, `v` up) and then placed on the body, so all styles share the same
//! spread, lift and bend. Wings get their own bones under `spine_05`.

use std::f32::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::assets::AlphaMode;
use crate::color::Rgb;
use crate::fantasy::{Body, BoneParent, Builder, FantasyBuild, PartBone, PartTexture, Ring};
use crate::surface::{smoothstep, vnoise, Image};
use crate::vecmath::{add, cross, dot, mul, norm, sub, V3};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WingStyle {
    /// Rows of feathers on a folding arm.
    #[default]
    Feathered,
    /// Skin stretched between long fingers.
    Bat,
    /// Two broad patterned lobes on each side.
    Butterfly,
    /// Two long, narrow, clear lobes on each side.
    Dragonfly,
}

/// A pair of wings on the upper back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Wings {
    pub style: WingStyle,
    /// Overall size (1 = average for the style).
    pub size: f32,
    /// Reach from the back to the tip.
    pub length: f32,
    /// Feather length, or how deep the wing is.
    pub width: f32,
    /// 0 = folded behind the back, 1 = fully open.
    pub spread: f32,
    /// Lowered (-) or raised (+), -1..1.
    pub lift: f32,
    /// 0 = middle of the back, 1 = top of the shoulder blades.
    pub placement: f32,
    /// `None` = white feathers, dark skin colour for bat wings, pale blue for the others.
    pub color: Option<Rgb>,
}

impl Default for Wings {
    fn default() -> Self {
        Self { style: WingStyle::Feathered, size: 1.0, length: 1.0, width: 1.0, spread: 0.7, lift: 0.2, placement: 0.6, color: None }
    }
}

type P2 = [f32; 2];
type Bones = [(u8, f32); 2];

fn at2(a: P2, b: P2, t: f32) -> P2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
/// From `p`, `l` metres in the direction `deg` degrees above straight out.
fn step(p: P2, deg: f32, l: f32) -> P2 {
    let (s, c) = deg.to_radians().sin_cos();
    [p[0] + c * l, p[1] + s * l]
}

/// The sheet a wing lies in.
struct Sheet {
    root: V3,
    out: V3,
    up: V3,
    /// Towards the back.
    normal: V3,
    /// Reach used for the bend.
    span: f32,
    attach: u32,
}

impl Sheet {
    /// `w` is the offset from the sheet, towards the back.
    fn place(&self, p: P2, w: f32) -> V3 {
        // The tips bend forward a little, like a hand held open.
        let bend = -0.14 * (p[0].max(0.0) / self.span).powi(2) * self.span;
        add(add(add(self.root, mul(self.out, p[0])), mul(self.up, p[1])), mul(self.normal, w + bend))
    }
}

fn sheet(b: &Body, w: &Wings, side: f32, span: f32) -> Option<Sheet> {
    let scale = b.height / 1.7;
    let back = mul(b.front, -1.0);
    let lat = mul(b.left, side);
    let (lo, hi) = (b.joint("spine_03")?, b.joint("spine_05")?);
    let y = lo[1] + (hi[1] - lo[1]) * (0.35 + 0.65 * w.placement.clamp(0.0, 1.0));
    let ids: Vec<usize> = ["spine_02", "spine_03", "spine_04", "spine_05", "clavicle_l", "clavicle_r"].iter().filter_map(|n| b.bone(n)).collect();
    let x = 0.045 * scale;
    let (attach, p) = b
        .verts(&ids)
        .filter(|&v| dot(sub(b.positions[v], hi), back) > 0.0)
        .map(|v| (v, b.positions[v]))
        .min_by(|a, c| {
            let d = |p: V3| (dot(p, lat) - x).powi(2) + (p[1] - y).powi(2);
            d(a.1).total_cmp(&d(c.1))
        })?;
    // How far the wing turns back from straight sideways.
    let turn = (78.0 - 64.0 * w.spread.clamp(-0.1, 1.25)).to_radians();
    let out = add(mul(lat, turn.cos()), mul(back, turn.sin()));
    let normal = norm(sub(back, mul(out, dot(back, out))));
    Some(Sheet { root: add(p, mul(b.front, 0.018 * scale)), out, up: b.up, normal, span: span.max(1e-3), attach: attach as u32 })
}

/// A round or flat bar through `line` (points in the sheet), `r` metres thick.
fn bar(m: &mut Builder, s: &Sheet, line: &[(P2, f32)], r: impl Fn(f32) -> f32, bones: impl Fn(f32) -> Bones, sides: usize) {
    let n = line.len() - 1;
    let rings: Vec<Ring> = line
        .iter()
        .enumerate()
        .map(|(i, &(p, w))| {
            let t = i as f32 / n as f32;
            let k = if i == n { 0.0 } else { r(t) };
            Ring { center: s.place(p, w), a: s.normal, b: None, ha: k, hb: k, cup: 0.0, attach: s.attach, bones: bones(t) }
        })
        .collect();
    m.sweep(&rings, sides, None);
}

/// One feather from `from`, `l` long and `w` wide, lying `lay` off the sheet.
#[allow(clippy::too_many_arguments)]
fn feather(m: &mut Builder, s: &Sheet, from: P2, deg: f32, l: f32, w: f32, lay: f32, bones: Bones) {
    const N: usize = 7;
    // Feathers curve down towards the body near the tip.
    let line: Vec<V3> = {
        let mut p = from;
        let mut out = vec![s.place(p, lay)];
        for i in 0..N {
            let t = (i as f32 + 0.5) / N as f32;
            p = step(p, deg - 9.0 * t, l / N as f32);
            out.push(s.place(p, lay));
        }
        out
    };
    let rings: Vec<Ring> = (0..=N)
        .map(|i| {
            let t = i as f32 / N as f32;
            let along = norm(sub(line[(i + 1).min(N)], line[i.saturating_sub(1)]));
            // Narrow quill, full middle, rounded tip.
            let k = (0.35 + 0.65 * smoothstep(0.0, 0.35, t)) * (1.0 - t.powi(5)).max(0.0).sqrt();
            Ring { center: line[i], a: cross(s.normal, along), b: Some(s.normal), ha: 0.5 * w * k, hb: 0.03 * w * k, cup: 0.0, attach: s.attach, bones }
        })
        .collect();
    m.sweep(&rings, 6, None);
}

/// The wing arm in the sheet: root, elbow, wrist, tip, and the hand's angle.
fn arm(w: &Wings, span: f32) -> ([P2; 4], f32) {
    let open = w.spread.clamp(-0.1, 1.25);
    let lift = 28.0 * w.lift;
    let hand = -72.0 + 66.0 * open + lift;
    let elbow = step([0.0, 0.0], 62.0 - 14.0 * open + lift, 0.27 * span);
    let wrist = step(elbow, 58.0 - 38.0 * open + lift, 0.33 * span);
    ([[0.0, 0.0], elbow, wrist, step(wrist, hand, 0.3 * span)], hand)
}

/// A point along the arm, 0 = root, 1 = tip, with the corners rounded.
fn along_arm(a: &[P2; 4], t: f32) -> P2 {
    let raw = |t: f32| {
        let f = (t.clamp(0.0, 1.0) * 3.0).min(2.9999);
        let i = f as usize;
        at2(a[i], a[i + 1], f - i as f32)
    };
    let h = 0.09f32.min(t).min(1.0 - t).max(0.0);
    let (p, q, r) = (raw(t - h), raw(t), raw(t + h));
    [(p[0] + 2.0 * q[0] + r[0]) / 4.0, (p[1] + 2.0 * q[1] + r[1]) / 4.0]
}

/// Bones along the arm, blended around the joints. `first` = this wing's first bone.
fn arm_bones(first: u8, t: f32) -> Bones {
    let f = (t.clamp(0.0, 1.0) * 3.0).min(2.9999);
    let i = f as u8;
    let x = f - i as f32;
    if x > 0.75 && i < 2 {
        let k = (x - 0.75) * 2.0;
        [(first + i, 1.0 - k), (first + i + 1, k)]
    } else if x < 0.25 && i > 0 {
        let k = (0.25 - x) * 2.0;
        [(first + i, 1.0 - k), (first + i - 1, k)]
    } else {
        [(first + i, 1.0), (0, 0.0)]
    }
}

fn feathered(m: &mut Builder, s: &Sheet, w: &Wings, first: u8) {
    let (a, hand) = arm(w, s.span);
    let line: Vec<(P2, f32)> = (0..=20).map(|i| (along_arm(&a, i as f32 / 20.0), 0.0)).collect();
    bar(m, s, &line, |t| s.span * 0.032 * (1.0 - 0.75 * t), |t| arm_bones(first, t), 8);
    // Feather direction turns from straight down at the body to nearly along the hand.
    let angle = |t: f32| {
        let end = hand - 6.0;
        -97.0 + (end + 97.0) * smoothstep(0.12, 1.05, t)
    };
    let k = s.span * w.width;
    let row = |m: &mut Builder, n: usize, from: f32, to: f32, length: &dyn Fn(f32) -> f32, width: f32, lay: f32| {
        for i in 0..n {
            let t = from + (to - from) * i as f32 / (n - 1) as f32;
            // Each feather lies a little over its neighbour.
            let over = 0.0022 * s.span * (i % 2) as f32;
            feather(m, s, along_arm(&a, t), angle(t), length(t) * k, width * s.span, lay + over * lay.signum(), arm_bones(first, t));
        }
    };
    let flight = |t: f32| 0.34 + 0.34 * smoothstep(0.1, 0.8, t) - 0.10 * smoothstep(0.85, 1.0, t);
    row(m, 24, 0.05, 1.0, &flight, 0.075, 0.001);
    for face in [1.0f32, -1.0] {
        row(m, 20, 0.04, 0.97, &|t| 0.52 * flight(t), 0.07, face * 0.012 * s.span);
        row(m, 18, 0.03, 0.94, &|t| 0.29 * flight(t), 0.065, face * 0.021 * s.span);
        row(m, 16, 0.03, 0.9, &|t| 0.16 * flight(t), 0.06, face * 0.029 * s.span);
    }
}

/// Texture halves for bat wings: skin on the left, bone on the right.
const SKIN_U: f32 = 0.25;
const BONE_U: f32 = 0.75;

fn bat(m: &mut Builder, s: &Sheet, w: &Wings, first: u8) {
    let (a, hand) = arm(w, s.span);
    let wrist = a[2];
    let r = 0.02 * s.span;
    let start = m.positions.len();
    let line: Vec<(P2, f32)> = (0..=12).map(|i| (at2_path(&a[..3], i as f32 / 12.0), 0.0)).collect();
    bar(m, s, &line, |t| r * (1.25 - 0.5 * t), |t| arm_bones(first, t * 0.66), 8);
    // The thumb: a claw at the wrist.
    let claw: Vec<(P2, f32)> = (0..=6).map(|i| (step(wrist, 75.0 - 8.0 * i as f32, 0.012 * i as f32 * s.span), 0.0)).collect();
    bar(m, s, &claw, |t| r * 0.7 * (1.0 - t), |_| [(first + 2, 1.0), (0, 0.0)], 6);
    // Four fingers fanned from the wrist.
    let down = -100.0;
    let fingers: Vec<Vec<P2>> = (0..4)
        .map(|f| {
            let q = f as f32 / 3.0;
            let deg = hand + 4.0 + (down - hand - 4.0) * q * 0.86;
            let l = s.span * (0.66 - 0.12 * q) * if f == 0 { 1.0 } else { w.width.max(0.05).sqrt() };
            let mut p = wrist;
            let mut out = vec![p];
            for i in 0..12 {
                p = step(p, deg + 9.0 - 20.0 * i as f32 / 11.0, l / 12.0);
                out.push(p);
            }
            out
        })
        .collect();
    for f in &fingers {
        let line: Vec<(P2, f32)> = f.iter().map(|&p| (p, 0.0)).collect();
        bar(m, s, &line, |t| r * 0.6 * (1.0 - 0.75 * t), |_| [(first + 2, 1.0), (0, 0.0)], 6);
    }
    for uv in &mut m.uvs[start..] {
        *uv = [BONE_U, 0.5];
    }
    // Membrane panels: finger to finger, then the last finger to the arm and the back.
    let low = [0.02 * s.span, -0.30 * s.span * w.width];
    let inner = [wrist, a[1], a[0], low];
    for f in 0..4 {
        let near = &fingers[f];
        let last = f == 3;
        let (nu, nv) = (14usize, if last { 14 } else { 10 });
        let base = m.positions.len() as u32;
        for i in 0..=nu {
            let t = i as f32 / nu as f32;
            for j in 0..=nv {
                let q = j as f32 / nv as f32;
                // The free edge is drawn in between the fingers.
                let scallop = 1.0 - (if last { 0.30 } else { 0.24 }) * (PI * q).sin().max(0.0).powf(0.8);
                let x = t * scallop;
                let p1 = at2_path(near, x);
                let p2 = if last { at2_path(&inner, x) } else { at2_path(&fingers[f + 1], x) };
                let billow = 0.05 * s.span * (PI * q).sin() * (PI * (0.15 + 0.7 * t)).sin();
                let p = at2(p1, p2, q);
                let bones = if last {
                    let k = q;
                    [(first + 2, 1.0 - k), (first + if x < 0.33 { 1 } else { 0 }, k)]
                } else {
                    [(first + 2, 1.0), (0, 0.0)]
                };
                m.vertex(s.place(p, billow), [SKIN_U, q], s.attach, bones);
            }
        }
        grid(m, base, nu, nv);
    }
}

/// A point along a polyline by its share of the points.
fn at2_path(p: &[P2], t: f32) -> P2 {
    let f = (t.clamp(0.0, 1.0) * (p.len() - 1) as f32).min(p.len() as f32 - 1.0001);
    let i = f as usize;
    at2(p[i], p[i + 1], f - i as f32)
}

fn grid(m: &mut Builder, base: u32, nu: usize, nv: usize) {
    let id = |i: usize, j: usize| base + (i * (nv + 1) + j) as u32;
    for i in 0..nu {
        for j in 0..nv {
            m.indices.extend_from_slice(&[id(i, j), id(i + 1, j), id(i, j + 1)]);
            m.indices.extend_from_slice(&[id(i, j + 1), id(i + 1, j), id(i + 1, j + 1)]);
        }
    }
}

/// One insect lobe: a fan of rays from the root. `reach(q)` is the length of
/// the ray at `q` (0 = leading edge, 1 = trailing edge) and `deg(q)` its angle.
fn lobe(m: &mut Builder, s: &Sheet, reach: impl Fn(f32) -> f32, deg: impl Fn(f32) -> f32, lay: f32, v: [f32; 2], bone: u8) {
    let (nu, nv) = (12usize, 36usize);
    let base = m.positions.len() as u32;
    for i in 0..=nu {
        let r = i as f32 / nu as f32;
        for j in 0..=nv {
            let q = j as f32 / nv as f32;
            let p = step([0.0, 0.0], deg(q), r * reach(q));
            // A slight ripple between the veins.
            let w = lay + 0.012 * s.span * r * (TAU * 2.5 * q).sin();
            m.vertex(s.place(p, w), [q, v[0] + (v[1] - v[0]) * (0.01 + 0.98 * r)], s.attach, [(bone, 1.0), (0, 0.0)]);
        }
    }
    grid(m, base, nu, nv);
}

fn butterfly(m: &mut Builder, s: &Sheet, w: &Wings, first: u8) {
    let lift = 24.0 * w.lift;
    let k = s.span;
    let wide = w.width;
    // Fore wing: a swept-back triangle with a rounded tip. Hind wing: rounder, with a tail.
    let fore = |q: f32| k * (0.42 + 0.58 * (1.0 - smoothstep(0.02, 0.62, q)) + 0.09 * smoothstep(0.55, 0.95, q)) * edge(q);
    let hind = |q: f32| k * (0.50 + 0.14 * (PI * q).sin() + 0.20 * (-((q - 0.72) / 0.09).powi(2)).exp()) * edge(q);
    lobe(m, s, fore, |q| 62.0 + lift - (72.0 * wide.min(1.6)) * q, 0.004 * k, [0.0, 0.5], first);
    lobe(m, s, hind, |q| 4.0 + lift * 0.6 - (84.0 * wide.min(1.6)) * q, -0.004 * k, [0.5, 1.0], first + 1);
}

/// Rounds a lobe's two outer corners.
fn edge(q: f32) -> f32 {
    let c = |x: f32| (1.0 - (1.0 - (x / 0.12).min(1.0)).powi(2)).max(0.0).sqrt();
    0.72 + 0.28 * c(q) * c(1.0 - q)
}

fn dragonfly(m: &mut Builder, s: &Sheet, w: &Wings, first: u8) {
    let lift = 24.0 * w.lift;
    // Long leaves: the shape as (distance along, offset across), turned into rays.
    let leaf = |q: f32, l: f32, wd: f32| -> P2 {
        let th = PI * (1.0 - 2.0 * q) * 0.5;
        // Down one side and back up the other, meeting at the tip.
        let x = th.cos().max(0.0).powf(0.45);
        let bulge = th.sin() * (0.55 + 0.45 * x);
        [l * x.max(0.05), wd * bulge * if bulge < 0.0 { 1.35 } else { 0.8 }]
    };
    let k = s.span;
    for (n, (deg, l, wd, v)) in [(26.0, 1.0, 0.085, [0.0, 0.5]), (-10.0, 0.9, 0.10, [0.5, 1.0])].into_iter().enumerate() {
        let wd = wd * k * w.width;
        let ray = |q: f32| leaf(q, l * k, wd);
        lobe(m, s, |q| { let p = ray(q); (p[0] * p[0] + p[1] * p[1]).sqrt() }, |q| { let p = ray(q); deg + lift + p[1].atan2(p[0]).to_degrees() }, 0.004 * k * (1.0 - 2.0 * n as f32), v, first + n as u8);
    }
}

fn texture(key: &'static str, cell: &'static OnceLock<Arc<Image>>, size: u32, f: impl Fn(f32, f32) -> [f32; 2]) -> PartTexture {
    let image = cell.get_or_init(|| {
        let mut rgba = Vec::with_capacity((size * size * 4) as usize);
        for y in 0..size {
            for x in 0..size {
                let [g, a] = f((x as f32 + 0.5) / size as f32, 1.0 - (y as f32 + 0.5) / size as f32);
                let g = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba.extend([g, g, g, (a.clamp(0.0, 1.0) * 255.0).round() as u8]);
            }
        }
        Arc::new(Image { width: size, height: size, rgba })
    });
    PartTexture { key, image: image.clone(), mean: 0.8, hair: false }
}

/// Dark line around `q = k / n`, `w` wide.
fn vein(q: f32, n: f32, w: f32) -> f32 {
    let d = ((q * n + 0.5).fract() - 0.5).abs() / n;
    1.0 - smoothstep(w * 0.5, w, d)
}

fn butterfly_texture() -> PartTexture {
    static T: OnceLock<Arc<Image>> = OnceLock::new();
    texture("wings_butterfly", &T, 512, |q, v| {
        let hind = v >= 0.5;
        let r = (v * 2.0).fract();
        let veins = vein(q, if hind { 7.0 } else { 8.0 }, 0.007 / r.max(0.15)) * smoothstep(0.05, 0.3, r);
        // Dark border with a row of light spots, a paler heart.
        let wave = 0.02 * (TAU * q * 8.0).cos();
        let border = smoothstep(0.80 + wave, 0.86 + wave, r).max(1.0 - smoothstep(0.012, 0.03, q.min(1.0 - q)));
        let cell = (q * 8.0).fract() - 0.5;
        let spot = 1.0 - smoothstep(0.55, 1.0, ((cell / 0.24).powi(2) + ((r - 0.925) / 0.026).powi(2)).sqrt());
        let mut g = 1.0 - 0.28 * smoothstep(0.35, 0.8, r) - 0.10 * vnoise([q * 24.0, r * 5.0, 0.0], 5);
        g = g * (1.0 - 0.72 * veins) * (1.0 - 0.82 * border);
        g = g.max(spot * 0.95);
        [g, 0.86 + 0.14 * border.max(veins)]
    })
}

fn dragonfly_texture() -> PartTexture {
    static T: OnceLock<Arc<Image>> = OnceLock::new();
    texture("wings_dragonfly", &T, 512, |q, v| {
        let r = (v * 2.0).fract();
        let long = vein(q, 13.0, 0.0045 / r.max(0.2));
        let cross_veins = vein(r + 0.02 * (TAU * q * 6.0).sin() + 0.5 / 22.0 * ((q * 13.0).floor() % 2.0), 22.0, 0.0035);
        let rim = 1.0 - smoothstep(0.006, 0.016, q.min(1.0 - q));
        let mark = smoothstep(0.80, 0.82, r) * (1.0 - smoothstep(0.90, 0.92, r)) * (1.0 - smoothstep(0.30, 0.34, q));
        let line = (long * 0.8).max(cross_veins * 0.6).max(rim).max(mark * 0.8);
        [1.0 - 0.7 * line, 0.34 + 0.6 * line]
    })
}

fn bat_texture() -> PartTexture {
    static T: OnceLock<Arc<Image>> = OnceLock::new();
    // Bone darker than the skin; a few faint veins in the skin.
    texture("wings_bat", &T, 128, |u, v| [if u > 0.5 { 0.62 } else { 0.94 - 0.12 * vein(v, 5.0, 0.02) }, 1.0])
}

pub(crate) fn build(b: &Body, w: &Wings, color: Option<[f32; 3]>, skin: [f32; 3], out: &mut FantasyBuild) {
    if w.size <= 0.0 || w.length <= 0.0 {
        return;
    }
    let reach = match w.style {
        WingStyle::Feathered => 1.15,
        WingStyle::Bat => 1.2,
        WingStyle::Butterfly => 0.85,
        WingStyle::Dragonfly => 0.95,
    };
    let span = reach * b.height / 1.7 * w.size * w.length;
    let mut m = Builder::default();
    for (side, sfx) in [(1.0f32, "l"), (-1.0, "r")] {
        let Some(s) = sheet(b, w, side, span) else { return };
        let first = out.bones.len();
        let f = first as u8;
        // Joints in the sheet: a chain for arms, one bone per lobe for insects.
        let bones: Vec<(P2, P2, BoneParent)> = match w.style {
            WingStyle::Feathered | WingStyle::Bat => {
                let (a, _) = arm(w, span);
                (0..3).map(|i| (a[i], a[i + 1], if i == 0 { BoneParent::Body("spine_05") } else { BoneParent::Part(first + i - 1) })).collect()
            }
            _ => {
                let lift = 24.0 * w.lift;
                [38.0 + lift, -30.0 + lift * 0.6].into_iter().map(|d| ([0.0; 2], step([0.0; 2], d, 0.6 * span), BoneParent::Body("spine_05"))).collect()
            }
        };
        for (i, (h, t, parent)) in bones.into_iter().enumerate() {
            out.bones.push(PartBone { name: format!("wing_{:02}_{sfx}", i + 1), parent, head: s.place(h, 0.0), tail: s.place(t, 0.0) });
        }
        match w.style {
            WingStyle::Feathered => feathered(&mut m, &s, w, f),
            WingStyle::Bat => bat(&mut m, &s, w, f),
            WingStyle::Butterfly => butterfly(&mut m, &s, w, f),
            WingStyle::Dragonfly => dragonfly(&mut m, &s, w, f),
        }
    }
    let (auto, rough) = match w.style {
        WingStyle::Feathered => ([0.93, 0.92, 0.90], 0.85),
        WingStyle::Bat => (skin.map(|v| v * 0.55), 0.6),
        WingStyle::Butterfly => ([0.55, 0.78, 0.95], 0.55),
        WingStyle::Dragonfly => ([0.80, 0.92, 0.95], 0.3),
    };
    let mut mesh = m.finish("Wings", color.unwrap_or(auto), rough);
    mesh.double_sided = w.style != WingStyle::Feathered;
    (mesh.texture, mesh.alpha) = match w.style {
        WingStyle::Feathered => (None, AlphaMode::Opaque),
        WingStyle::Bat => (Some(bat_texture()), AlphaMode::Opaque),
        WingStyle::Butterfly => (Some(butterfly_texture()), AlphaMode::Blend),
        WingStyle::Dragonfly => (Some(dragonfly_texture()), AlphaMode::Blend),
    };
    out.meshes.push(mesh);
}
