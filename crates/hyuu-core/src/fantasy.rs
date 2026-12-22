//! Fantasy parts: horns, animal ears, tails, fins, crests, tusks and wings.
//!
//! They are generated, not modelled: each part is swept along a centre line
//! built from its settings and placed on the finished body (after the exact
//! height), so it fits any head and body. Every vertex follows a body vertex
//! (for skin weights in exports), and tails and wings bring their own bones.
//! Beards (see [`crate::beard`]) are generated the same way and come out of
//! [`build`] with the rest.
//! Like hair, fantasy parts don't count towards the entered height.

use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::assets::AlphaMode;
use crate::color::Rgb;
use crate::morph::MorphModel;
use crate::rig::{ue_skeleton, Skeleton, V3};
use crate::spec::{CharacterSpec, VALUE_LIMIT};
use crate::surface::Image;
use crate::vecmath::{add, cross, dot, lerp, mul, norm, sub};
pub use crate::wings::{WingStyle, Wings};

// ------------------------------------------------------------------ options

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct FantasyParts {
    pub horns: Option<Horns>,
    pub ears: Option<AnimalEars>,
    pub tail: Option<Tail>,
    pub fins: Option<Fins>,
    pub crest: Option<Crest>,
    pub tusks: Option<Tusks>,
    pub wings: Option<Wings>,
}

impl FantasyParts {
    pub fn is_empty(&self) -> bool {
        self == &FantasyParts::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HornStyle {
    Straight,
    #[default]
    Curved,
    /// Spiralling back, down and forward around the ear.
    Ram,
    /// Branching, with tines.
    Antlers,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Horns {
    pub style: HornStyle,
    /// Overall size (1 = average for the style).
    pub size: f32,
    pub length: f32,
    pub thickness: f32,
    /// How much they bend (negative bends forward).
    pub curve: f32,
    /// Outward lean, -1..1.
    pub spread: f32,
    /// Forward (+) or backward (-) lean.
    pub tilt: f32,
    /// Where on the head: 0 = forehead, 1 = back of the head.
    pub placement: f32,
    /// `None` = dark horn colour.
    pub color: Option<Rgb>,
}

impl Default for Horns {
    fn default() -> Self {
        Self { style: HornStyle::Curved, size: 1.0, length: 1.0, thickness: 1.0, curve: 0.5, spread: 0.3, tilt: 0.0, placement: 0.3, color: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EarStyle {
    #[default]
    Cat,
    Fox,
    Wolf,
    Rabbit,
}

/// Animal ears on top of the head (pointed human ears are a shape control
/// of the ears region).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AnimalEars {
    pub style: EarStyle,
    pub size: f32,
    pub length: f32,
    /// Outward lean, -1..1.
    pub spread: f32,
    /// Bend: + folds forward, - backward (droopy rabbit ears).
    pub droop: f32,
    /// 0 = top of the head, 1 = sides.
    pub placement: f32,
    /// `None` = hair colour.
    pub color: Option<Rgb>,
}

impl Default for AnimalEars {
    fn default() -> Self {
        Self { style: EarStyle::Cat, size: 1.0, length: 1.0, spread: 0.3, droop: 0.0, placement: 0.3, color: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TailStyle {
    /// Long and slim.
    #[default]
    Cat,
    /// Bushy.
    Fox,
    /// Thick at the base, tapering.
    Reptile,
    /// Slim, with a spade tip.
    Demon,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Tail {
    pub style: TailStyle,
    pub length: f32,
    pub thickness: f32,
    /// How much it curls up towards the tip (negative curls down).
    pub curl: f32,
    /// Raised (+) or lowered (-) at the base.
    pub lift: f32,
    /// `None` = hair colour for furred tails, skin colour for the others.
    pub color: Option<Rgb>,
}

impl Default for Tail {
    fn default() -> Self {
        Self { style: TailStyle::Cat, length: 1.0, thickness: 1.0, curl: 0.5, lift: 0.0, color: None }
    }
}

/// Fins; each size is 0 for none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Fins {
    /// Along the spine.
    pub back: f32,
    /// Outer edge of the forearms.
    pub forearms: f32,
    /// Backs of the calves.
    pub calves: f32,
    /// Fan fins on the sides of the head.
    pub head: f32,
    /// `None` = skin colour.
    pub color: Option<Rgb>,
}

impl Default for Fins {
    fn default() -> Self {
        Self { back: 1.0, forearms: 0.0, calves: 0.0, head: 0.0, color: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrestStyle {
    /// A row of spikes.
    #[default]
    Spikes,
    /// One fin-like ridge.
    Ridge,
    /// A row of long feathers sweeping back.
    Feathers,
}

/// A crest along the middle of the head, from the forehead back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Crest {
    pub style: CrestStyle,
    pub height: f32,
    /// Spikes or feathers, 1..64.
    pub count: u32,
    /// How far back it runs: 0 = top of the head only, 1 = down to the neck.
    pub extent: f32,
    /// `None` = horn colour for spikes, skin colour for a ridge, hair colour for feathers.
    pub color: Option<Rgb>,
}

impl Default for Crest {
    fn default() -> Self {
        Self { style: CrestStyle::Spikes, height: 1.0, count: 7, extent: 0.6, color: None }
    }
}

/// Tusks rising from the lower jaw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Tusks {
    pub length: f32,
    pub thickness: f32,
    /// Outward bend.
    pub curve: f32,
    /// Outward lean, -1..1.
    pub spread: f32,
    /// `None` = ivory.
    pub color: Option<Rgb>,
}

impl Default for Tusks {
    fn default() -> Self {
        Self { length: 1.0, thickness: 1.0, curve: 0.3, spread: 0.0, color: None }
    }
}

/// Range checks, in the spec's style (`problems` collects messages).
pub fn check(f: &FantasyParts, p: &mut Vec<String>) {
    let size = |p: &mut Vec<String>, name: &str, v: f32| {
        if !v.is_finite() || !(0.0..=VALUE_LIMIT).contains(&v) {
            p.push(format!("fantasy.{name} must be between 0 and {VALUE_LIMIT}"));
        }
    };
    let signed = |p: &mut Vec<String>, name: &str, v: f32| {
        if !v.is_finite() || !(-VALUE_LIMIT..=VALUE_LIMIT).contains(&v) {
            p.push(format!("fantasy.{name} must be between -{VALUE_LIMIT} and {VALUE_LIMIT}"));
        }
    };
    let unit = |p: &mut Vec<String>, name: &str, v: f32| {
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            p.push(format!("fantasy.{name} must be between 0 and 1"));
        }
    };
    if let Some(h) = &f.horns {
        size(p, "horns.size", h.size);
        size(p, "horns.length", h.length);
        size(p, "horns.thickness", h.thickness);
        signed(p, "horns.curve", h.curve);
        signed(p, "horns.spread", h.spread);
        signed(p, "horns.tilt", h.tilt);
        unit(p, "horns.placement", h.placement);
    }
    if let Some(e) = &f.ears {
        size(p, "ears.size", e.size);
        size(p, "ears.length", e.length);
        signed(p, "ears.spread", e.spread);
        signed(p, "ears.droop", e.droop);
        unit(p, "ears.placement", e.placement);
    }
    if let Some(t) = &f.tail {
        size(p, "tail.length", t.length);
        size(p, "tail.thickness", t.thickness);
        signed(p, "tail.curl", t.curl);
        signed(p, "tail.lift", t.lift);
    }
    if let Some(x) = &f.fins {
        size(p, "fins.back", x.back);
        size(p, "fins.forearms", x.forearms);
        size(p, "fins.calves", x.calves);
        size(p, "fins.head", x.head);
    }
    if let Some(c) = &f.crest {
        size(p, "crest.height", c.height);
        unit(p, "crest.extent", c.extent);
        if !(1..=64).contains(&c.count) {
            p.push("fantasy.crest.count must be between 1 and 64".into());
        }
    }
    if let Some(t) = &f.tusks {
        size(p, "tusks.length", t.length);
        size(p, "tusks.thickness", t.thickness);
        signed(p, "tusks.curve", t.curve);
        signed(p, "tusks.spread", t.spread);
    }
    if let Some(w) = &f.wings {
        size(p, "wings.size", w.size);
        size(p, "wings.length", w.length);
        size(p, "wings.width", w.width);
        signed(p, "wings.spread", w.spread);
        signed(p, "wings.lift", w.lift);
        unit(p, "wings.placement", w.placement);
    }
}

// ------------------------------------------------------------------ output

/// A greyscale + alpha picture multiplied with a part's colour.
#[derive(Debug, Clone, PartialEq)]
pub struct PartTexture {
    /// Same key, same picture.
    pub key: &'static str,
    pub image: Arc<Image>,
    /// Average brightness of the picture (sRGB 0..1).
    pub mean: f32,
    /// Strands of hair: flattened by styles with little hair detail.
    pub hair: bool,
}

/// One generated part, in metres on the finished body.
#[derive(Debug, Clone, PartialEq)]
pub struct FantasyMesh {
    /// `Horns`, `AnimalEars`, `Tail`, `Fins`, `Crest`, `Tusks`, `Wings` or `Beard`.
    pub name: &'static str,
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// The body vertex each vertex follows (its skin weights in exports).
    pub attach: Vec<u32>,
    /// Weights on the part's own bones (index into [`FantasyBuild::bones`]);
    /// empty for parts without any.
    pub bone_weights: Vec<[(u8, f32); 2]>,
    /// sRGB 0..1.
    pub color: [f32; 3],
    pub roughness: f32,
    pub texture: Option<PartTexture>,
    pub alpha: AlphaMode,
    pub double_sided: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BoneParent {
    /// A bone of the body's skeleton, by name.
    Body(&'static str),
    /// Another bone of this build.
    Part(usize),
}

/// A bone a part brings along (`tail_01`, `wing_01_l`).
#[derive(Debug, Clone, PartialEq)]
pub struct PartBone {
    pub name: String,
    pub parent: BoneParent,
    pub head: V3,
    pub tail: V3,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FantasyBuild {
    pub meshes: Vec<FantasyMesh>,
    /// Parents come before their children.
    pub bones: Vec<PartBone>,
}

/// Number of tail bones.
pub const TAIL_BONES: usize = 5;

// ------------------------------------------------------------------ vector helpers

/// `v` with its component along unit `axis` removed, normalised.
pub(crate) fn perp(v: V3, axis: V3) -> V3 {
    norm(sub(v, mul(axis, dot(v, axis))))
}
/// Rotates `v` about unit `k` by `angle` (Rodrigues).
pub(crate) fn rotate(v: V3, k: V3, angle: f32) -> V3 {
    let (s, c) = angle.sin_cos();
    add(add(mul(v, c), mul(cross(k, v), s)), mul(k, dot(k, v) * (1.0 - c)))
}

pub(crate) fn srgb(c: Rgb) -> [f32; 3] {
    c.0.map(|v| v as f32 / 255.0)
}

// ------------------------------------------------------------------ sweeping

/// One cross-section: an ellipse around `center` with half-sizes `ha` along
/// `a` and `hb` along the third axis; `cup` bends its edges towards `cup_dir`.
#[derive(Clone, Copy)]
pub(crate) struct Ring {
    pub center: V3,
    pub a: V3,
    /// The second axis, if fixed (blades); otherwise square to `a` and the line.
    pub b: Option<V3>,
    pub ha: f32,
    pub hb: f32,
    pub cup: f32,
    pub attach: u32,
    pub bones: [(u8, f32); 2],
}

#[derive(Default)]
pub(crate) struct Builder {
    pub positions: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    attach: Vec<u32>,
    bones: Vec<[(u8, f32); 2]>,
    /// Pairs of vertices at the same place (UV seams, tips) whose normals are shared.
    welds: Vec<Vec<u32>>,
}

impl Builder {
    pub fn vertex(&mut self, p: V3, uv: [f32; 2], attach: u32, bones: [(u8, f32); 2]) -> u32 {
        self.positions.push(p);
        self.uvs.push(uv);
        self.attach.push(attach);
        self.bones.push(bones);
        (self.positions.len() - 1) as u32
    }

    /// Sweeps cross-sections along a line; the first is capped, the last
    /// closes to a point when its size is zero. `cup_dir`, if given, is the
    /// side the edges bend towards.
    pub fn sweep(&mut self, rings: &[Ring], sides: usize, cup_dir: Option<V3>) {
        let n = rings.len();
        if n < 2 {
            return;
        }
        let first = self.positions.len() as u32;
        for i in 0..n {
            let r = rings[i];
            let t = norm(sub(rings[(i + 1).min(n - 1)].center, rings[i.saturating_sub(1)].center));
            let (mut a, mut b) = match r.b {
                Some(bb) => {
                    let bb = norm(bb);
                    let a = perp(r.a, bb);
                    // Keep the winding: a x b along the line.
                    (if dot(cross(a, bb), t) < 0.0 { mul(a, -1.0) } else { a }, bb)
                }
                None => {
                    let a = perp(r.a, t);
                    (a, cross(t, a))
                }
            };
            if let Some(d) = cup_dir {
                if dot(b, d) < 0.0 {
                    // Keep the winding (a x b = t) and bend towards `d`.
                    a = mul(a, -1.0);
                    b = mul(b, -1.0);
                }
            }
            let cup = r.cup;
            let v = i as f32 / (n - 1) as f32;
            let mut ring_ids = Vec::with_capacity(sides + 1);
            for k in 0..=sides {
                let th = std::f32::consts::TAU * k as f32 / sides as f32;
                let (s, c) = th.sin_cos();
                let off_b = r.hb * s + cup * r.ha * c * c;
                let p = add(add(r.center, mul(a, r.ha * c)), mul(b, off_b));
                ring_ids.push(self.vertex(p, [k as f32 / sides as f32, v], r.attach, r.bones));
            }
            self.welds.push(vec![ring_ids[0], ring_ids[sides]]);
            if r.ha <= 1e-7 && r.hb <= 1e-7 {
                self.welds.push(ring_ids.clone());
            }
        }
        let id = |i: usize, k: usize| first + (i * (sides + 1) + k) as u32;
        for i in 0..n - 1 {
            for k in 0..sides {
                self.indices.extend_from_slice(&[id(i, k), id(i, k + 1), id(i + 1, k)]);
                self.indices.extend_from_slice(&[id(i, k + 1), id(i + 1, k + 1), id(i + 1, k)]);
            }
        }
        // Base cap.
        let r0 = rings[0];
        let c = self.vertex(r0.center, [0.5, 0.0], r0.attach, r0.bones);
        for k in 0..sides {
            self.indices.extend_from_slice(&[c, id(0, k + 1), id(0, k)]);
        }
    }

    pub fn finish(self, name: &'static str, color: [f32; 3], roughness: f32) -> FantasyMesh {
        let mut normals = vec![[0f32; 3]; self.positions.len()];
        for t in self.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| i as usize);
            let n = cross(sub(self.positions[b], self.positions[a]), sub(self.positions[c], self.positions[a]));
            for v in [a, b, c] {
                normals[v] = add(normals[v], n);
            }
        }
        for w in &self.welds {
            let sum = w.iter().fold([0f32; 3], |s, &v| add(s, normals[v as usize]));
            for &v in w {
                normals[v as usize] = sum;
            }
        }
        let normals = normals.into_iter().map(norm).collect();
        let has_bones = self.bones.iter().any(|t| t[0].1 > 0.0 || t[1].1 > 0.0);
        FantasyMesh {
            name,
            positions: self.positions,
            normals,
            uvs: self.uvs,
            indices: self.indices,
            attach: self.attach,
            bone_weights: if has_bones { self.bones } else { Vec::new() },
            color,
            roughness,
            texture: None,
            alpha: AlphaMode::Opaque,
            double_sided: false,
        }
    }
}

pub(crate) const NO_BONES: [(u8, f32); 2] = [(0, 0.0), (0, 0.0)];

/// Rings along a centre line, with a size profile `size(t) -> (ha, hb)`.
pub(crate) fn rings_along(line: &[V3], a0: V3, attach: impl Fn(usize) -> u32, size: impl Fn(f32) -> (f32, f32), cup: f32) -> Vec<Ring> {
    let n = line.len();
    let mut a = a0;
    (0..n)
        .map(|i| {
            let t = norm(sub(line[(i + 1).min(n - 1)], line[i.saturating_sub(1)]));
            a = perp(a, t);
            let s = i as f32 / (n - 1).max(1) as f32;
            let (ha, hb) = size(s);
            Ring { center: line[i], a, b: None, ha, hb, cup, attach: attach(i), bones: NO_BONES }
        })
        .collect()
}

/// A bending line: `steps` segments from `start` going `dir`, turning by
/// `bend(t)` radians per step about `axis`, with step lengths `step(t)`.
pub(crate) fn bent_line(start: V3, dir: V3, axis: V3, steps: usize, step: impl Fn(f32) -> f32, bend: impl Fn(f32) -> f32, drift: V3) -> Vec<V3> {
    let mut out = vec![start];
    let mut p = start;
    let mut d = norm(dir);
    let axis = norm(axis);
    for i in 0..steps {
        let t = (i as f32 + 0.5) / steps as f32;
        d = norm(rotate(d, axis, bend(t)));
        p = add(add(p, mul(d, step(t))), mul(drift, step(t)));
        out.push(p);
    }
    out
}

// ------------------------------------------------------------------ the body

/// What the generator needs to know about the finished body.
pub(crate) struct Body<'a> {
    pub positions: &'a [V3],
    /// Main bone of each base vertex.
    bone: Vec<u16>,
    body: &'a [bool],
    skeleton: Skeleton,
    pub up: V3,
    pub front: V3,
    /// Character's left.
    pub left: V3,
    pub height: f32,
    pub head_center: V3,
    pub head_r: f32,
}

impl Body<'_> {
    pub fn bone(&self, name: &str) -> Option<usize> {
        self.skeleton.index(name)
    }

    pub fn joint(&self, name: &str) -> Option<V3> {
        self.bone(name).map(|i| self.skeleton.bones[i].head)
    }

    /// Which vertices are the body itself (not helper geometry).
    pub fn body_mask(&self) -> &[bool] {
        self.body
    }

    /// Body vertices whose main bone is one of `bones`.
    pub fn verts<'b>(&'b self, bones: &'b [usize]) -> impl Iterator<Item = usize> + 'b {
        (0..self.positions.len()).filter(move |&v| self.body[v] && bones.contains(&(self.bone[v] as usize)))
    }

    /// The vertex of `set` furthest out from `center` in direction `dir`.
    pub fn surface(&self, set: &[usize], center: V3, dir: V3) -> Option<(u32, V3)> {
        let dir = norm(dir);
        set.iter()
            .map(|&v| (v, dot(norm(sub(self.positions[v], center)), dir)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(v, _)| (v as u32, self.positions[v]))
    }

    pub fn head_set(&self) -> Vec<usize> {
        let ids: Vec<usize> = ["head", "jaw", "eye_l", "eye_r"].iter().filter_map(|n| self.bone(n)).collect();
        self.verts(&ids).collect()
    }
}

fn body<'a>(model: &'a MorphModel, positions: &'a [V3]) -> Option<Body<'a>> {
    let pack = model.pack();
    let skeleton = ue_skeleton(pack, positions);
    let influences = model.influences();
    if skeleton.bones.is_empty() || influences.len() != positions.len() {
        return None;
    }
    let bone: Vec<u16> = influences.iter().map(|w| w[0].0).collect();
    let mask = model.body_mask();
    let up = [0.0, 1.0, 0.0];
    let head_i = skeleton.index("head")?;
    let head = skeleton.bones[head_i].head;
    let eye = skeleton.index("eye_l").map(|i| skeleton.bones[i].head).unwrap_or(add(head, [0.0, 0.0, 1.0]));
    let front = if eye[2] >= head[2] { [0.0, 0.0, 1.0] } else { [0.0, 0.0, -1.0] };
    let left = [1.0, 0.0, 0.0];
    let ys = positions.iter().zip(mask).filter(|(_, &m)| m).map(|(p, _)| p[1]);
    let (lo, hi) = ys.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), y| (l.min(y), h.max(y)));
    let mut b = Body { positions, bone, body: mask, skeleton, up, front, left, height: (hi - lo).max(0.01), head_center: head, head_r: 0.1 };
    let hs = b.head_set();
    if hs.is_empty() {
        return None;
    }
    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    for &v in &hs {
        for k in 0..3 {
            mn[k] = mn[k].min(positions[v][k]);
            mx[k] = mx[k].max(positions[v][k]);
        }
    }
    // The skull: from the jaw line up (the bounding box of the head bone's
    // vertices reaches down the neck).
    let top = mx[1];
    let r = 0.5 * (mx[0] - mn[0]).max(mx[2] - mn[2]) * 0.95;
    b.head_center = [0.5 * (mn[0] + mx[0]), top - r, 0.5 * (mn[2] + mx[2])];
    b.head_r = r;
    Some(b)
}

// ------------------------------------------------------------------ parts

const HORN: [f32; 3] = [0.23, 0.19, 0.16];
const IVORY: [f32; 3] = [0.91, 0.87, 0.78];

fn horns(b: &Body, h: &Horns, color: [f32; 3]) -> Option<FantasyMesh> {
    let set = b.head_set();
    let r = b.head_r;
    let mut m = Builder::default();
    for side in [1.0f32, -1.0] {
        let lat = mul(b.left, side);
        let pl = h.placement.clamp(0.0, 1.0);
        let dir = add(add(mul(b.up, 0.8), mul(b.front, 0.6 - 1.2 * pl)), mul(lat, 0.5));
        let (attach, o) = b.surface(&set, b.head_center, dir)?;
        let n = norm(sub(o, b.head_center));
        let start = sub(o, mul(n, 0.012 * r / 0.1));
        let d0 = norm(add(add(mul(b.up, 1.0), mul(lat, 0.25 + 0.8 * h.spread)), mul(b.front, 0.5 * h.tilt + 0.2 * (0.5 - pl))));
        let d0 = norm(lerp(n, d0, 0.65));
        let k = h.size;
        let (length, thick) = match h.style {
            HornStyle::Straight => (0.9, 0.17),
            HornStyle::Curved => (1.2, 0.17),
            HornStyle::Ram => (2.6, 0.24),
            HornStyle::Antlers => (2.0, 0.09),
        };
        let length = length * r * k * h.length;
        let r0 = thick * r * k * h.thickness;
        let steps = 24;
        let back = mul(b.front, -1.0);
        let axis = norm(cross(d0, back));
        let line = match h.style {
            HornStyle::Straight => bent_line(start, d0, axis, steps, |_| length / steps as f32, |_| h.curve * 0.15 / steps as f32, [0.0; 3]),
            HornStyle::Curved => bent_line(start, d0, axis, steps, |_| length / steps as f32, |t| h.curve * 2.2 * t * 2.0 / steps as f32, [0.0; 3]),
            HornStyle::Ram => {
                // Out to the side, then a spiral back, down and forward.
                let d = norm(add(add(mul(b.up, 0.7), mul(lat, 0.35)), mul(back, 0.3)));
                let axis = norm(add(lat, mul(b.up, -0.15)));
                let axis = if dot(cross(axis, d), back) < 0.0 { mul(axis, -1.0) } else { axis };
                bent_line(start, d, axis, steps * 2, |t| length / (steps * 2) as f32 * (1.3 - 0.6 * t), |_| (0.7 + h.curve) * 4.0 / (steps * 2) as f32, mul(lat, 0.12))
            }
            HornStyle::Antlers => bent_line(start, d0, axis, steps, |_| length / steps as f32, |_| h.curve * 1.2 / steps as f32, mul(lat, 0.15)),
        };
        let profile = |t: f32| -> f32 {
            match h.style {
                HornStyle::Ram => r0 * (1.0 - 0.8 * t),
                HornStyle::Antlers => r0 * (1.0 - 0.75 * t),
                _ => r0 * (1.0 - t).powf(0.85),
            }
        };
        let rings = rings_along(&line, b.front, |_| attach, |t| {
            let rad = if t >= 1.0 { 0.0 } else { profile(t) };
            (rad, rad * if h.style == HornStyle::Ram { 0.8 } else { 1.0 })
        }, 0.0);
        m.sweep(&rings, 12, None);
        if h.style == HornStyle::Antlers {
            let n = line.len() - 1;
            for (j, at) in [0.3f32, 0.55, 0.78].iter().enumerate() {
                let i = (at * n as f32) as usize;
                let p = line[i];
                let rad = profile(*at) * 0.8;
                let d = norm(add(add(mul(b.up, 1.0), mul(b.front, 0.7)), mul(lat, 0.1 * j as f32)));
                let tl = length * 0.38 * (1.0 - 0.25 * j as f32);
                let tine = bent_line(sub(p, mul(d, rad)), d, norm(cross(d, back)), 8, |_| tl / 8.0, |_| 0.06, [0.0; 3]);
                let rings = rings_along(&tine, b.front, |_| attach, |t| {
                    let x = if t >= 1.0 { 0.0 } else { rad * (1.0 - t).powf(0.8) };
                    (x, x)
                }, 0.0);
                m.sweep(&rings, 8, None);
            }
        }
    }
    Some(m.finish("Horns", color, 0.5))
}

fn ears(b: &Body, e: &AnimalEars, color: [f32; 3]) -> Option<FantasyMesh> {
    let set = b.head_set();
    let r = b.head_r;
    let mut m = Builder::default();
    let (length, width) = match e.style {
        EarStyle::Cat => (0.6, 0.33),
        EarStyle::Fox => (0.85, 0.34),
        EarStyle::Wolf => (0.75, 0.38),
        EarStyle::Rabbit => (1.8, 0.22),
    };
    let length = length * r * e.size * e.length;
    let width = width * r * e.size;
    for side in [1.0f32, -1.0] {
        let lat = mul(b.left, side);
        let pl = e.placement.clamp(0.0, 1.0);
        let dir = add(add(mul(b.up, 1.0 - 0.7 * pl), mul(lat, 0.4 + 0.9 * pl)), mul(b.front, -0.1));
        let (attach, o) = b.surface(&set, b.head_center, dir)?;
        let n = norm(sub(o, b.head_center));
        let start = sub(o, mul(n, 0.15 * width));
        let d0 = norm(add(add(mul(n, 0.6), mul(b.up, 0.8)), add(mul(lat, 0.6 * e.spread), mul(b.front, -0.15))));
        let axis = norm(cross(d0, b.front));
        let steps = 14;
        let line = bent_line(start, d0, axis, steps, |_| length / steps as f32, |t| e.droop * 1.6 * (0.3 + t) / steps as f32, [0.0; 3]);
        let style = e.style;
        let rings = rings_along(&line, lat, |_| attach, |t| {
            let w = match style {
                EarStyle::Rabbit => width * (0.75 + 0.45 * (std::f32::consts::PI * t).sin()) * (1.0 - t.powi(6)).max(0.0).sqrt(),
                EarStyle::Wolf => width * (1.0 - t).powf(0.8),
                _ => width * (1.0 - t).powf(0.95),
            };
            (w, 0.16 * w + 0.002 * (1.0 - t))
        }, 0.35);
        m.sweep(&rings, 14, Some(b.front));
    }
    Some(m.finish("AnimalEars", color, 0.85))
}

/// The tail's centre line, from inside the body out to the tip.
fn tail_line(b: &Body, t: &Tail) -> Option<(u32, Vec<V3>)> {
    let ids: Vec<usize> = ["pelvis", "spine_01"].iter().filter_map(|n| b.bone(n)).collect();
    let set: Vec<usize> = b.verts(&ids).collect();
    let pelvis = b.joint("pelvis")?;
    let back = mul(b.front, -1.0);
    let (attach, o) = b.surface(&set, pelvis, add(back, mul(b.up, -0.12)))?;
    let scale = b.height / 1.7;
    let start = add(o, mul(b.front, 0.025 * scale));
    let length = 0.75 * scale * t.length;
    let d0 = norm(add(back, mul(b.up, 0.9 * t.lift - 0.45)));
    let axis = norm(cross(d0, b.up));
    let steps = 28;
    // Turn up towards the tip (curl), after an initial droop.
    let line = bent_line(start, d0, axis, steps, |_| length / steps as f32, |x| (t.curl * 2.4 * x - 0.25 * (1.0 - x)) * 2.0 / steps as f32, [0.0; 3]);
    Some((attach, line))
}

fn tail(b: &Body, t: &Tail, color: [f32; 3]) -> Option<(FantasyMesh, Vec<V3>)> {
    let (attach, line) = tail_line(b, t)?;
    let scale = b.height / 1.7;
    let r0 = match t.style {
        TailStyle::Cat | TailStyle::Demon => 0.022,
        TailStyle::Fox => 0.05,
        TailStyle::Reptile => 0.075,
    } * scale
        * t.thickness;
    let style = t.style;
    let profile = move |x: f32| -> f32 {
        let tip = if x > 0.9 { (1.0 - ((x - 0.9) / 0.1).powi(2)).max(0.0).sqrt() } else { 1.0 };
        match style {
            TailStyle::Cat => r0 * (1.0 - 0.35 * x) * tip,
            TailStyle::Demon => r0 * (1.0 - 0.6 * x),
            TailStyle::Fox => r0 * (0.45 * (1.0 - x) + 1.15 * (std::f32::consts::PI * x.powf(0.8)).sin()) * tip,
            TailStyle::Reptile => r0 * (1.0 - x).powf(1.1),
        }
    };
    // Bones: joints evenly along the line.
    let n = line.len() - 1;
    let joints: Vec<V3> = (0..=TAIL_BONES).map(|j| line[(j * n) / TAIL_BONES]).collect();
    let weights = |x: f32| -> [(u8, f32); 2] {
        let f = (x * TAIL_BONES as f32 - 0.5).clamp(0.0, (TAIL_BONES - 1) as f32);
        let k0 = f.floor() as usize;
        let k1 = (k0 + 1).min(TAIL_BONES - 1);
        let w = f - k0 as f32;
        [(k0 as u8, 1.0 - w), (k1 as u8, w)]
    };
    let mut rings = rings_along(&line, b.left, |_| attach, |x| {
        let rad = if x >= 1.0 && style != TailStyle::Demon { 0.0 } else { profile(x) };
        (rad, rad * if style == TailStyle::Reptile { 0.85 } else { 1.0 })
    }, 0.0);
    for (i, r) in rings.iter_mut().enumerate() {
        r.bones = weights(i as f32 / n as f32);
    }
    let mut m = Builder::default();
    m.sweep(&rings, 14, None);
    if style == TailStyle::Demon {
        let end = line[n];
        let dir = norm(sub(line[n], line[n - 1]));
        let sl = 0.09 * scale * t.thickness.max(0.3);
        let spade: Vec<V3> = (0..=10).map(|i| add(sub(end, mul(dir, 0.15 * sl)), mul(dir, sl * i as f32 / 10.0))).collect();
        let tip_w = weights(1.0);
        let mut sr = rings_along(&spade, b.left, |_| attach, |s| {
            let w = 0.45 * sl * if s < 0.4 { 0.3 + 0.7 * s / 0.4 } else { (1.0 - s) / 0.6 };
            (w, 0.12 * w + 0.001)
        }, 0.0);
        for r in sr.iter_mut() {
            r.bones = tip_w;
        }
        m.sweep(&sr, 10, None);
    }
    Some((m.finish("Tail", color, if matches!(style, TailStyle::Cat | TailStyle::Fox) { 0.85 } else { 0.55 }), joints))
}

/// Fin rays: a scalloped edge with `n` points.
fn rays(s: f32, n: f32) -> f32 {
    0.72 + 0.28 * (std::f32::consts::PI * n * s).sin().abs()
}

/// A thin blade standing on a base line: `base[i]` with outward `out[i]`,
/// height `h[i]`, half-thickness `thick`. Each cross-section is a flat
/// ellipse from the base point out to the blade's edge.
/// The base line is smoothed first (body vertices zig-zag); `lateral`, if
/// given, is the direction the blade's flat sides face.
fn blade(m: &mut Builder, base: &[(u32, V3)], out: &[V3], h: &[f32], thick: f32, lateral: Option<V3>) {
    let n = base.len();
    let mut pts: Vec<V3> = base.iter().map(|b| b.1).collect();
    for _ in 0..3 {
        pts = (0..n).map(|i| {
            let (a, c) = (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)]);
            mul(add(add(a, c), mul(pts[i], 2.0)), 0.25)
        }).collect();
    }
    let rings: Vec<Ring> = (0..n)
        .map(|i| {
            let t = norm(sub(pts[(i + 1).min(n - 1)], pts[i.saturating_sub(1)]));
            let (attach, p) = (base[i].0, pts[i]);
            Ring {
                center: add(p, mul(out[i], 0.5 * h[i] - 0.003)),
                a: lateral.unwrap_or_else(|| norm(cross(out[i], t))),
                b: Some(out[i]),
                ha: thick,
                hb: 0.5 * h[i] + 0.003,
                cup: 0.0,
                attach,
                bones: NO_BONES,
            }
        })
        .collect();
    m.sweep(&rings, 10, None);
}

fn fins(b: &Body, f: &Fins, color: [f32; 3]) -> Option<FantasyMesh> {
    let scale = b.height / 1.7;
    let back = mul(b.front, -1.0);
    let mut m = Builder::default();
    let thick = 0.0035 * scale;
    let k = 40;
    if f.back > 0.0 {
        let ids: Vec<usize> = ["pelvis", "spine_01", "spine_02", "spine_03", "spine_04", "spine_05"].iter().filter_map(|n| b.bone(n)).collect();
        let set: Vec<usize> = b.verts(&ids).collect();
        let (top, bot) = (b.joint("spine_05")?[1] + 0.02 * scale, b.joint("spine_01")?[1] - 0.04 * scale);
        let mid_x = set.iter().map(|&v| b.positions[v][0]).sum::<f32>() / set.len().max(1) as f32;
        let band = (top - bot) / k as f32;
        let mut base = Vec::new();
        for i in 0..k {
            let y = top - (i as f32 + 0.5) * band;
            let v = set
                .iter()
                .filter(|&&v| (b.positions[v][1] - y).abs() < band.max(0.02 * scale) && (b.positions[v][0] - mid_x).abs() < 0.012 * scale)
                .max_by(|&&x, &&y| dot(b.positions[x], back).total_cmp(&dot(b.positions[y], back)))?;
            base.push((*v as u32, b.positions[*v]));
        }
        let out: Vec<V3> = (0..k).map(|_| norm(add(back, mul(b.up, -0.55)))).collect();
        let h: Vec<f32> = (0..k)
            .map(|i| {
                let s = i as f32 / (k - 1) as f32;
                0.2 * scale * f.back * (std::f32::consts::PI * s).sin().max(0.0).powf(0.7) * (1.0 - 0.35 * s) * rays(s, 5.0)
            })
            .collect();
        blade(&mut m, &base, &out, &h, thick, Some(b.left));
    }
    for side in [1.0f32, -1.0] {
        let lat = mul(b.left, side);
        let sfx = if side > 0.0 { "l" } else { "r" };
        for (size, from, to, bone) in [(f.forearms, "lowerarm", "hand", "lowerarm"), (f.calves, "calf", "foot", "calf")] {
            if size <= 0.0 {
                continue;
            }
            let (Some(a), Some(z), Some(bi)) = (b.joint(&format!("{from}_{sfx}")), b.joint(&format!("{to}_{sfx}")), b.bone(&format!("{bone}_{sfx}"))) else { continue };
            let set: Vec<usize> = b.verts(&[bi]).collect();
            let ax = norm(sub(z, a));
            let outward = perp(back, ax);
            let mut base = Vec::new();
            for i in 0..k {
                let s = 0.12 + 0.8 * i as f32 / (k - 1) as f32;
                let q = lerp(a, z, s);
                let v = set
                    .iter()
                    .max_by(|&&x, &&y| {
                        let score = |v: usize| dot(sub(b.positions[v], q), outward) - 2.0 * dot(sub(b.positions[v], q), ax).abs();
                        score(x).total_cmp(&score(y))
                    })?;
                base.push((*v as u32, b.positions[*v]));
            }
            let out: Vec<V3> = (0..k).map(|_| norm(sub(outward, mul(ax, 0.6)))).collect();
            let h: Vec<f32> = (0..k)
                .map(|i| {
                    let s = i as f32 / (k - 1) as f32;
                    0.09 * scale * size * (std::f32::consts::PI * s).sin().max(0.0).powf(0.6) * (1.0 - 0.5 * s) * rays(s, 3.0)
                })
                .collect();
            blade(&mut m, &base, &out, &h, thick, None);
        }
        if f.head > 0.0 {
            let set = b.head_set();
            let mut base = Vec::new();
            for i in 0..k {
                let s = i as f32 / (k - 1) as f32;
                let dir = add(add(lat, mul(b.up, -0.25 + 0.75 * s)), mul(b.front, -0.2));
                base.push(b.surface(&set, b.head_center, dir)?);
            }
            let out: Vec<V3> = (0..k).map(|_| norm(add(add(mul(lat, 0.5), mul(b.front, -0.85)), mul(b.up, 0.1)))).collect();
            let h: Vec<f32> = (0..k)
                .map(|i| {
                    let s = i as f32 / (k - 1) as f32;
                    0.9 * b.head_r * f.head * (std::f32::consts::PI * s).sin().max(0.0).powf(0.5) * (0.5 + 0.5 * s) * rays(s, 4.0)
                })
                .collect();
            blade(&mut m, &base, &out, &h, thick, None);
        }
    }
    if m.positions.is_empty() {
        return None;
    }
    Some(m.finish("Fins", color, 0.4))
}

fn crest(b: &Body, c: &Crest, color: [f32; 3]) -> Option<FantasyMesh> {
    let set = b.head_set();
    let r = b.head_r;
    let back = mul(b.front, -1.0);
    let k = 18;
    let ext = c.extent.clamp(0.0, 1.0);
    let line: Vec<(u32, V3)> = (0..k)
        .map(|i| {
            let s = i as f32 / (k - 1) as f32;
            let phi = 0.55 - s * (0.6 + 1.6 * ext);
            b.surface(&set, b.head_center, add(mul(b.up, phi.cos()), mul(b.front, phi.sin())))
        })
        .collect::<Option<_>>()?;
    let normal = |p: V3| norm(sub(p, b.head_center));
    let mut m = Builder::default();
    match c.style {
        CrestStyle::Ridge => {
            let out: Vec<V3> = line.iter().map(|&(_, p)| norm(add(normal(p), mul(back, 0.45)))).collect();
            let h: Vec<f32> = (0..k)
                .map(|i| {
                    let s = i as f32 / (k - 1) as f32;
                    0.7 * r * c.height * (std::f32::consts::PI * s).sin().max(0.0).powf(0.6) * (1.0 - 0.3 * s) * rays(s, 4.0)
                })
                .collect();
            blade(&mut m, &line, &out, &h, 0.04 * r, Some(b.left));
        }
        CrestStyle::Spikes | CrestStyle::Feathers => {
            let count = c.count.clamp(1, 64) as usize;
            for j in 0..count {
                let s = if count == 1 { 0.3 } else { j as f32 / (count - 1) as f32 };
                let f = s * (k - 1) as f32;
                let i = (f as usize).min(k - 2);
                let (attach, p) = (line[i].0, lerp(line[i].1, line[i + 1].1, f - i as f32));
                let n = normal(p);
                if c.style == CrestStyle::Spikes {
                    let hgt = 0.85 * r * c.height * (0.55 + 0.45 * (std::f32::consts::PI * s).sin());
                    let r0 = 0.11 * r * c.height.sqrt().max(0.2);
                    let d = norm(add(n, mul(back, 0.6)));
                    let l = bent_line(sub(p, mul(d, 0.3 * r0)), d, cross(d, back), 6, |_| hgt / 6.0, |_| 0.05, [0.0; 3]);
                    let rings = rings_along(&l, b.left, |_| attach, |t| {
                        let x = if t >= 1.0 { 0.0 } else { r0 * (1.0 - t) };
                        (x * 0.55, x)
                    }, 0.0);
                    m.sweep(&rings, 8, None);
                } else {
                    let hgt = 1.5 * r * c.height * (0.6 + 0.4 * (std::f32::consts::PI * s).sin());
                    let w = 0.13 * r * c.height.sqrt().max(0.2);
                    let d = norm(add(mul(n, 0.6), mul(back, 0.8)));
                    let axis = norm(cross(d, back));
                    let l = bent_line(sub(p, mul(d, 0.01 * r)), d, axis, 10, |_| hgt / 10.0, |_| 0.08, [0.0; 3]);
                    let rings = rings_along(&l, b.left, |_| attach, |t| {
                        let x = w * (std::f32::consts::PI * (0.12 + 0.88 * t)).sin().max(0.0);
                        (x, 0.08 * x + 0.0015 * (1.0 - t))
                    }, 0.0);
                    m.sweep(&rings, 10, None);
                }
            }
        }
    }
    let rough = if c.style == CrestStyle::Feathers { 0.8 } else { 0.5 };
    Some(m.finish("Crest", color, rough))
}

fn tusks(model: &MorphModel, b: &Body, t: &Tusks, color: [f32; 3]) -> Option<FantasyMesh> {
    let teeth = model.pack().vertex_group("helper-lower-teeth")?;
    let pts: Vec<V3> = teeth.vertices.iter().map(|&v| b.positions[v as usize]).collect();
    let n = pts.len().max(1) as f32;
    let c = pts.iter().fold([0f32; 3], |s, &p| add(s, mul(p, 1.0 / n)));
    let half_w = pts.iter().map(|p| dot(sub(*p, c), b.left).abs()).fold(0.0, f32::max);
    let r = b.head_r;
    let jaw: Vec<usize> = b.bone("jaw").map(|j| b.verts(&[j]).collect()).unwrap_or_default();
    let mut m = Builder::default();
    for side in [1.0f32, -1.0] {
        let lat = mul(b.left, side);
        let target = add(c, mul(lat, 0.8 * half_w));
        // The front of the lower lip there.
        let (attach, lip) = jaw
            .iter()
            .filter(|&&v| {
                let d = sub(b.positions[v], target);
                dot(d, b.left).abs() < 0.12 * r && dot(d, b.up).abs() < 0.12 * r
            })
            .max_by(|&&x, &&y| dot(b.positions[x], b.front).total_cmp(&dot(b.positions[y], b.front)))
            .map(|&v| (v as u32, b.positions[v]))?;
        let start = add(sub(lip, mul(b.front, 0.05 * r)), mul(b.up, -0.04 * r));
        let length = 0.42 * r * t.length;
        let r0 = 0.065 * r * t.thickness;
        let d0 = norm(add(add(b.up, mul(b.front, 0.2)), mul(lat, 0.15 + 0.5 * t.spread)));
        let toward = norm(add(mul(lat, 1.0), mul(b.front, -0.4)));
        let axis = norm(cross(d0, toward));
        let line = bent_line(start, d0, axis, 12, |_| length / 12.0, |_| t.curve * 0.9 / 12.0, [0.0; 3]);
        let rings = rings_along(&line, b.front, |_| attach, |x| {
            let rad = if x >= 1.0 { 0.0 } else { r0 * (1.0 - x).powf(0.7) };
            (rad, rad)
        }, 0.0);
        m.sweep(&rings, 10, None);
    }
    Some(m.finish("Tusks", color, 0.35))
}

/// Builds every fantasy part and the beard the character has, on `positions` (the
/// evaluated body: every base-mesh vertex, metres).
pub fn build(model: &MorphModel, spec: &CharacterSpec, positions: &[V3]) -> FantasyBuild {
    let f = &spec.fantasy;
    let bearded = crate::beard::grows(spec);
    if f.is_empty() && !bearded {
        return FantasyBuild::default();
    }
    let Some(b) = body(model, positions) else { return FantasyBuild::default() };
    let skin = crate::surface::skin_tone(&spec.surface.skin);
    let hair = srgb(spec.surface.hair_color);
    let pick = |c: &Option<Rgb>, auto: [f32; 3]| c.map(srgb).unwrap_or(auto);
    let mut out = FantasyBuild::default();
    if let Some(h) = &f.horns {
        out.meshes.extend(horns(&b, h, pick(&h.color, HORN)));
    }
    if let Some(e) = &f.ears {
        out.meshes.extend(ears(&b, e, pick(&e.color, hair)));
    }
    if let Some(t) = &f.tail {
        let auto = if matches!(t.style, TailStyle::Cat | TailStyle::Fox) { hair } else { skin };
        if let Some((mesh, joints)) = tail(&b, t, pick(&t.color, auto)) {
            out.meshes.push(mesh);
            for (i, w) in joints.windows(2).enumerate() {
                let parent = if i == 0 { BoneParent::Body("pelvis") } else { BoneParent::Part(i - 1) };
                out.bones.push(PartBone { name: format!("tail_{:02}", i + 1), parent, head: w[0], tail: w[1] });
            }
        }
    }
    if let Some(x) = &f.fins {
        out.meshes.extend(fins(&b, x, pick(&x.color, skin.map(|v| v * 0.85))));
    }
    if let Some(c) = &f.crest {
        let auto = match c.style {
            CrestStyle::Spikes => HORN,
            CrestStyle::Ridge => skin.map(|v| v * 0.85),
            CrestStyle::Feathers => hair,
        };
        out.meshes.extend(crest(&b, c, pick(&c.color, auto)));
    }
    if let Some(t) = &f.tusks {
        out.meshes.extend(tusks(model, &b, t, pick(&t.color, IVORY)));
    }
    if let Some(w) = &f.wings {
        crate::wings::build(&b, w, w.color.map(srgb), skin, &mut out);
    }
    if bearded {
        out.meshes.extend(crate::beard::build(model, &b, spec, hair));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vecmath::len;

    #[test]
    fn sweep_winds_outward_and_closes_the_tip() {
        let line: Vec<V3> = (0..=4).map(|i| [0.0, i as f32 * 0.1, 0.0]).collect();
        let rings = rings_along(&line, [1.0, 0.0, 0.0], |_| 0, |t| {
            let r = if t >= 1.0 { 0.0 } else { 0.05 };
            (r, r)
        }, 0.0);
        let mut b = Builder::default();
        b.sweep(&rings, 8, None);
        let m = b.finish("Test", [1.0; 3], 0.5);
        // Side normals point away from the axis.
        let side = m.positions.iter().zip(&m.normals).filter(|(p, _)| p[1] > 0.05 && p[1] < 0.35);
        for (p, n) in side {
            assert!(p[0] * n[0] + p[2] * n[2] > 0.0, "{p:?} {n:?}");
        }
        assert_eq!(m.indices.len() % 3, 0);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
    }

    #[test]
    fn rotation_keeps_length() {
        let v = rotate([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 1.0);
        assert!((len(v) - 1.0).abs() < 1e-6);
        let v = rotate([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_2);
        assert!((v[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn options_round_trip_and_check() {
        let f: FantasyParts = serde_json::from_str(r#"{ "horns": { "style": "ram" }, "crest": { "count": 0 } }"#).unwrap();
        assert_eq!(f.horns.as_ref().unwrap().style, HornStyle::Ram);
        assert_eq!(f.horns.as_ref().unwrap().size, 1.0);
        let mut p = Vec::new();
        check(&f, &mut p);
        assert!(p.iter().any(|m| m.contains("crest.count")), "{p:?}");
    }
}
