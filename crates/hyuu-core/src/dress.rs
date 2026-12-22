//! Builds the garments a character wears on its evaluated body.
//!
//! **Designed garments** are cut from the body's own surface: every body
//! vertex gets a coverage value from the garment's settings (sleeve length,
//! neckline, hem...), worked out once on the neutral template body from
//! landmarks and skin weights (smooth across joints, so edges come out
//! clean). Triangles are clipped where the value crosses zero, and the piece
//! is offset outward, smoothed for looser fits and given thickness. Because
//! the cut is made in the mesh's topology, it fits every body.
//!
//! Where cloth doesn't follow the skin, a *loft* is used instead: rings
//! around the body's outline at each height (a convex hull, like cloth pulled
//! round it). Skirts and long hems below the hips, shoes and socks (no toes
//! showing) and hoods (no ears) are lofts. Hems are welded to the piece above.
//!
//! **Modelled garments** (asset pack or `.hyuugarment`) are fitted like hair.
//!
//! Layers go on in order (underwear, base, outer, coat, accessories): each
//! garment sits at least a small gap outside everything already worn there.
//! Shoe soles lift the whole character; the entered height stays barefoot.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::assets::{AssetPack, Fit, PartAsset, PartKind};
use crate::clothing::*;
use crate::garment::{self, GarmentFile};
use crate::morph::MorphModel;
use crate::rig::ue_skeleton;
use crate::spec::CharacterSpec;
use crate::vecmath::*;

pub type Influences = [(u16, f32); 4];

/// Gap between layers, metres.
const GAP: f32 = 0.0015;
/// Skin weight (0..1) to "metres" for coverage values.
const K: f32 = 0.15;
/// Body is hidden only this far inside a garment's edges.
const HIDE_MARGIN: f32 = 0.025;
/// Points around each loft ring.
const SEGMENTS: usize = 64;

// UV charts: torso, head, then arm, leg and foot, left before right.
const TORSO: u8 = 0;
const HEAD: u8 = 1;

// ------------------------------------------------------------------ output

/// One garment, ready to draw or export.
#[derive(Debug, Clone, PartialEq)]
pub struct GarmentMesh {
    pub name: String,
    pub layer: Layer,
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    /// v up; designed garments in texture repeats ([`crate::fabric::tile_m`]).
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Bone influences on the exported skeleton (empty without a rig).
    pub skin: Vec<Influences>,
    /// Base-mesh vertices each vertex follows (for carrying blendshapes over);
    /// empty when the garment doesn't follow single body points.
    pub sources: Vec<[(u32, f32); 3]>,
    pub look: GarmentLook,
}

/// Where a garment's textures come from.
#[derive(Debug, Clone, PartialEq)]
pub enum MapSource {
    /// Baked from the fabric settings ([`crate::fabric::bake`]).
    Fabric(FabricValues),
    /// Textures in the asset pack.
    Pack { color: Option<String>, normal: Option<String> },
    /// An embedded PNG (data URI) colour texture.
    Picture(String),
    /// Plain colour.
    Plain,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GarmentLook {
    /// Same key, same maps: for caching textures.
    pub key: String,
    pub maps: MapSource,
    /// sRGB colour the colour map is multiplied by (or the colour itself without one).
    pub tint: [f32; 3],
    pub roughness: f32,
    pub sheen: f32,
    pub metalness: f32,
    /// The colour map's alpha cuts holes.
    pub cutout: bool,
    /// Single-surface garments (modelled ones) are drawn from both sides.
    pub double_sided: bool,
}

/// Texture files (PNG) of a garment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GarmentMaps {
    pub color: Option<Vec<u8>>,
    pub normal: Option<Vec<u8>>,
    /// Occlusion (R), roughness (G), metalness (B).
    pub orm: Option<Vec<u8>>,
}

/// Bakes or fetches a garment's textures (`size`: pixels, for baked fabric).
pub fn garment_maps(pack: &AssetPack, look: &GarmentLook, size: u32) -> GarmentMaps {
    use crate::surface::encode_png;
    match &look.maps {
        MapSource::Fabric(f) => {
            let m = crate::fabric::bake(f, size);
            GarmentMaps { color: Some(encode_png(&m.color, false)), normal: Some(encode_png(&m.normal, false)), orm: Some(encode_png(&m.orm, false)) }
        }
        MapSource::Pack { color, normal } => GarmentMaps {
            color: color.as_deref().and_then(|t| pack.texture(t)).map(|t| t.png.clone()),
            normal: normal.as_deref().and_then(|t| pack.texture(t)).map(|t| t.png.clone()),
            orm: None,
        },
        MapSource::Picture(uri) => GarmentMaps {
            color: uri.strip_prefix(crate::decals::DATA_URI_PREFIX).and_then(|_| crate::decals::decode_data_uri(uri).ok()).map(|img| encode_png(&img, true)),
            ..GarmentMaps::default()
        },
        MapSource::Plain => GarmentMaps::default(),
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dressed {
    /// In wearing order (layer by layer).
    pub garments: Vec<GarmentMesh>,
    /// Base vertices hidden under clothes (empty = none).
    pub hidden: Vec<bool>,
    /// How far shoe soles raised the character, metres. Already applied to
    /// the garments; apply it to the body with [`Dressed::lift_body`].
    pub lift: f32,
    /// Garment assets the character uses that weren't found.
    pub missing: Vec<String>,
    /// What hats and hoods cover, for [`Dressed::tuck_hair`].
    pub head_cover: Option<HeadCover>,
}

/// The inside of hats and hoods as seen from the middle of the head: how far
/// out hair may reach in every direction.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadCover {
    center: V3,
    /// `ROWS` x `COLS` directions, metres; infinite = open.
    reach: Vec<f32>,
}

impl HeadCover {
    const ROWS: usize = 48;
    const COLS: usize = 96;

    fn cell(d: V3, r: f32) -> usize {
        let row = ((d[1] / r).clamp(-1.0, 1.0).acos() / std::f32::consts::PI * Self::ROWS as f32) as usize;
        let col = ((d[0].atan2(d[2]) / TAU + 0.5) * Self::COLS as f32) as usize;
        row.min(Self::ROWS - 1) * Self::COLS + col.min(Self::COLS - 1)
    }

    /// `chin` and `brow` are heights: only garments reaching above the brow
    /// count, and of those only what is above the chin.
    fn new(garments: &[GarmentMesh], center: V3, chin: f32, brow: f32) -> Option<HeadCover> {
        let mut reach = vec![f32::INFINITY; Self::ROWS * Self::COLS];
        let mut any = false;
        for g in garments.iter().filter(|g| g.positions.iter().any(|p| p[1] > brow)) {
            for t in g.indices.chunks_exact(3) {
                let p = [0, 1, 2].map(|k| g.positions[t[k] as usize]);
                if p.iter().any(|q| q[1] < chin) {
                    continue;
                }
                let long = [sub(p[1], p[0]), sub(p[2], p[0]), sub(p[2], p[1])].iter().map(|e| dot(*e, *e).sqrt()).fold(0.0, f32::max);
                let size = dot(sub(p[0], center), sub(p[0], center)).sqrt().max(1e-4);
                let n = ((long / size * Self::COLS as f32 / 4.0).ceil() as usize).clamp(1, 24);
                for i in 0..=n {
                    for j in 0..=n - i {
                        let (a, b) = (i as f32 / n as f32, j as f32 / n as f32);
                        let d = sub(add(add(mul(p[0], 1.0 - a - b), mul(p[1], a)), mul(p[2], b)), center);
                        let r = dot(d, d).sqrt();
                        if r > 1e-5 {
                            let c = &mut reach[Self::cell(d, r)];
                            *c = c.min(r);
                            any = true;
                        }
                    }
                }
            }
        }
        // Cells get narrow towards the crown: there each one looks as far
        // round as a cell at eye level is wide, so none is missed.
        let wide = (0..reach.len())
            .map(|i| {
                let (row, col) = (i / Self::COLS, i % Self::COLS);
                let sin = ((row as f32 + 0.5) / Self::ROWS as f32 * std::f32::consts::PI).sin();
                let w = ((1.0 / sin).ceil() as usize).min(Self::COLS / 2);
                (0..=2 * w).map(|k| reach[row * Self::COLS + (col + Self::COLS + k - w) % Self::COLS]).fold(f32::INFINITY, f32::min)
            })
            .collect();
        any.then_some(HeadCover { center, reach: wide })
    }
}

impl Dressed {
    /// Presses hair that would stick through a hat or hood in under it.
    pub fn tuck_hair(&self, hair: &mut [V3]) {
        let Some(c) = &self.head_cover else { return };
        for p in hair {
            let d = sub(*p, c.center);
            let r = dot(d, d).sqrt();
            if r > 1e-5 {
                let max = c.reach[HeadCover::cell(d, r)] * 0.965;
                if r > max {
                    *p = add(c.center, mul(d, max / r));
                }
            }
        }
    }

    pub fn lift_body(&self, body: &mut [V3]) {
        if self.lift > 0.0 {
            for p in body {
                p[1] += self.lift;
            }
        }
    }

    /// Render-mesh triangle indices with hidden body triangles removed.
    pub fn visible(&self, indices: &[u32], source_vertex: &[u32]) -> Vec<u32> {
        if self.hidden.is_empty() {
            return indices.to_vec();
        }
        let hid = |r: u32| self.hidden.get(source_vertex[r as usize] as usize).copied().unwrap_or(false);
        indices.chunks_exact(3).filter(|t| !(hid(t[0]) && hid(t[1]) && hid(t[2]))).flatten().copied().collect()
    }
}

// ------------------------------------------------------------------ template

#[derive(Debug, Clone, Copy, Default)]
struct W {
    arm: [f32; 2],
    hand: [f32; 2],
    leg: [f32; 2],
    foot: [f32; 2],
    neck: f32,
    head: f32,
}

impl W {
    fn half(&self, o: &W) -> W {
        let m = |a: f32, b: f32| (a + b) * 0.5;
        let m2 = |a: [f32; 2], b: [f32; 2]| [m(a[0], b[0]), m(a[1], b[1])];
        W { arm: m2(self.arm, o.arm), hand: m2(self.hand, o.hand), leg: m2(self.leg, o.leg), foot: m2(self.foot, o.foot), neck: m(self.neck, o.neck), head: m(self.head, o.head) }
    }
}

#[derive(Debug, Clone, Copy)]
struct Axis {
    /// Origin (limbs) or centre (vertical charts).
    a: V3,
    k: V3,
    e0: V3,
    e1: V3,
}

#[derive(Debug, Clone, Copy, Default)]
struct Anchors {
    crotch: f32,
    crotch_vertex: u32,
    top_vertex: u32,
    chin: f32,
    hip: f32,
    navel: f32,
    apex: f32,
    apex_x: f32,
    notch: f32,
    neck_y: f32,
    neck_z: f32,
    torso_cz: f32,
    brow: f32,
    ear_top: f32,
    head_z: f32,
    knee: f32,
    /// Skirt lofts start here (just below the hip joints).
    split: f32,
    wrist_d: f32,
    elbow_d: f32,
    knee_d: f32,
    ankle_d: f32,
    crotch_d: [f32; 2],
}

#[derive(Debug, Clone, Copy, Default)]
struct Bones {
    pelvis: u16,
    thigh: [u16; 2],
    head: u16,
    neck: u16,
}

/// Everything about the neutral template body the cuts need, built once per asset pack.
pub struct Template {
    pos: Vec<V3>,
    normal: Vec<V3>,
    tris: Vec<[u32; 3]>,
    neighbours: Vec<Vec<u32>>,
    w: Vec<W>,
    arm_d: [Vec<f32>; 2],
    leg_d: [Vec<f32>; 2],
    chart: Vec<u8>,
    axes: [Axis; 8],
    /// Smoothed radius along each chart's axis, every [`RADIUS_STEP`]
    /// from `-RADIUS_FROM`: keeps stripes straight.
    radii: [Vec<f32>; 8],
    an: Anchors,
    bones: Bones,
    /// Body vertices skirts hang around.
    tube_candidates: Vec<u32>,
    /// Edges between candidates (indices into the lists).
    tube_edges: Vec<[u32; 2]>,
    leg_edges: [Vec<[u32; 2]>; 2],
    head_edges: Vec<[u32; 2]>,
    /// Body vertices of each leg, and of the head and neck without the face's front.
    leg_candidates: [Vec<u32>; 2],
    head_candidates: Vec<u32>,
    /// Small chest detail that cloth lies flat over.
    chest_detail: Vec<u32>,
    /// Front of the chest down to the ribs, where loose tops hang rather than follow the skin.
    chest_front: Vec<bool>,
    /// Vertices of the separate genital geometry.
    privates: Vec<u32>,
    cache: Mutex<HashMap<String, Arc<Cut>>>,
}

/// Arc-length position of `p` along a polyline.
fn polyline_param(p: V3, line: &[V3]) -> f32 {
    let mut best = (f32::INFINITY, 0.0);
    let mut acc = 0.0;
    for s in line.windows(2) {
        let t = segment_param(p, s[0], s[1]);
        let q = lerp(s[0], s[1], t);
        let d = len(sub(p, q));
        let l = len(sub(s[1], s[0]));
        if d < best.0 {
            best = (d, acc + t * l);
        }
        acc += l;
    }
    best.1
}

fn polyline_len(line: &[V3], upto: usize) -> f32 {
    line.windows(2).take(upto).map(|s| len(sub(s[1], s[0]))).sum()
}

const RADIUS_STEP: f32 = 0.05;
const RADIUS_FROM: f32 = 1.0;
const RADIUS_BINS: usize = 50;

impl Template {
    pub fn new(model: &MorphModel) -> Template {
        let pack = model.pack();
        let pos = pack.positions.clone();
        let n = pos.len();
        let mask = model.body_mask();
        // Body triangles in base-vertex ids.
        let mut tris = Vec::new();
        if let Some(g) = pack.face_group("body") {
            let r = &pack.render;
            for t in r.indices[g.start as usize..(g.start + g.count) as usize].chunks_exact(3) {
                let v = [t[0], t[1], t[2]].map(|i| r.source_vertex[i as usize]);
                if v[0] != v[1] && v[1] != v[2] && v[0] != v[2] {
                    tris.push(v);
                }
            }
        }
        let normal = vertex_normals(&pos, &tris);
        let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); n];
        for t in &tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if !neighbours[a as usize].contains(&b) {
                    neighbours[a as usize].push(b);
                }
                if !neighbours[b as usize].contains(&a) {
                    neighbours[b as usize].push(a);
                }
            }
        }

        let sk = ue_skeleton(pack, &pos);
        let infl = model.influences();
        let names: Vec<&str> = sk.bones.iter().map(|b| b.name.as_str()).collect();
        let side_of = |name: &str| if name.ends_with("_l") { Some(0) } else if name.ends_with("_r") { Some(1) } else { None };
        let mut w = vec![W::default(); n];
        if infl.len() == n {
            for v in 0..n {
                let mut x = W::default();
                for &(b, wt) in &infl[v] {
                    if wt <= 0.0 {
                        continue;
                    }
                    let name = names.get(b as usize).copied().unwrap_or("");
                    let base = name.trim_end_matches("_l").trim_end_matches("_r");
                    match side_of(name) {
                        Some(s) => {
                            let hand = matches!(base, "hand") || base.starts_with("thumb") || base.starts_with("index") || base.starts_with("middle") || base.starts_with("ring") || base.starts_with("pinky");
                            if hand || matches!(base, "upperarm" | "lowerarm") {
                                x.arm[s] += wt;
                            }
                            if hand {
                                x.hand[s] += wt;
                            }
                            if matches!(base, "thigh" | "calf" | "foot" | "ball") {
                                x.leg[s] += wt;
                            }
                            if matches!(base, "foot" | "ball") {
                                x.foot[s] += wt;
                            }
                            if base == "eye" {
                                x.head += wt;
                            }
                        }
                        None => match name {
                            "neck_01" | "neck_02" => x.neck += wt,
                            "head" | "jaw" => x.head += wt,
                            _ => {}
                        },
                    }
                }
                w[v] = x;
            }
        }

        let joint = |name: &str| sk.index(name).map(|i| sk.bones[i].head).unwrap_or([0.0; 3]);
        let tail = |name: &str| sk.index(name).map(|i| sk.bones[i].tail).unwrap_or([0.0; 3]);
        let arm_line = |s: &str| [joint(&format!("upperarm_{s}")), joint(&format!("lowerarm_{s}")), joint(&format!("hand_{s}")), tail(&format!("middle_03_{s}"))];
        let leg_line = |s: &str| [joint(&format!("thigh_{s}")), joint(&format!("calf_{s}")), joint(&format!("foot_{s}")), tail(&format!("ball_{s}"))];
        let lines_arm = [arm_line("l"), arm_line("r")];
        let lines_leg = [leg_line("l"), leg_line("r")];
        let arm_d: [Vec<f32>; 2] = std::array::from_fn(|s| pos.iter().map(|&p| polyline_param(p, &lines_arm[s])).collect());
        let leg_d: [Vec<f32>; 2] = std::array::from_fn(|s| pos.iter().map(|&p| polyline_param(p, &lines_leg[s])).collect());

        let body: Vec<usize> = (0..n).filter(|&v| mask[v]).collect();
        let knee = (joint("calf_l")[1] + joint("calf_r")[1]) * 0.5;
        let crotch_vertex = body
            .iter()
            .copied()
            .filter(|&v| pos[v][0].abs() < 0.008 && pos[v][1] > knee)
            .min_by(|&a, &b| pos[a][1].total_cmp(&pos[b][1]))
            .unwrap_or(0);
        let crotch = pos[crotch_vertex][1];
        let navel = joint("spine_03")[1];
        let shoulder = joint("upperarm_l")[1];
        let apex_p = body
            .iter()
            .map(|&v| pos[v])
            .filter(|p| p[0] > 0.03 && p[0] < 0.14 && p[1] > navel && p[1] < shoulder)
            .fold([0.07, (navel + shoulder) * 0.5, -9.0], |a, p| if p[2] > a[2] { p } else { a });
        let neck_j = joint("neck_01");
        let notch = body
            .iter()
            .copied()
            .filter(|&v| pos[v][0].abs() < 0.012 && w[v].neck > 0.3 && pos[v][2] > neck_j[2])
            .map(|v| pos[v][1])
            .fold(f32::INFINITY, f32::min);
        let notch = if notch.is_finite() { notch } else { neck_j[1] - 0.02 };
        let eye = joint("eye_l");
        let head_j = joint("head");
        let top_vertex = body.iter().copied().max_by(|&a, &b| pos[a][1].total_cmp(&pos[b][1])).unwrap_or(0);
        let hip = (joint("thigh_l")[1] + joint("thigh_r")[1]) * 0.5;
        let crotch_d = std::array::from_fn(|s| polyline_param([lines_leg[s][0][0], crotch, lines_leg[s][0][2]], &lines_leg[s]));
        let an = Anchors {
            crotch,
            crotch_vertex: crotch_vertex as u32,
            top_vertex: top_vertex as u32,
            chin: eye[1] - 0.105,
            hip,
            navel,
            apex: apex_p[1],
            apex_x: apex_p[0],
            notch,
            neck_y: neck_j[1],
            neck_z: neck_j[2],
            torso_cz: (joint("spine_03")[2] + joint("spine_05")[2]) * 0.5,
            brow: eye[1] + 0.025,
            ear_top: eye[1] + 0.03,
            head_z: head_j[2],
            knee,
            split: crotch + 0.07,
            wrist_d: polyline_len(&lines_arm[0], 2),
            elbow_d: polyline_len(&lines_arm[0], 1),
            knee_d: polyline_len(&lines_leg[0], 1),
            ankle_d: polyline_len(&lines_leg[0], 2),
            crotch_d,
        };

        // UV charts: vertical cylinders for torso and head, limb cylinders
        // with the seam on the inside, foot cylinders with the seam underneath.
        let vertical = |c: V3| Axis { a: c, k: [0.0, 1.0, 0.0], e0: [0.0, 0.0, 1.0], e1: [1.0, 0.0, 0.0] };
        let limb = |a: V3, b: V3, outward: V3| {
            let k = norm(sub(b, a));
            let e0 = norm(perp(outward, k));
            Axis { a, k, e0, e1: cross(k, e0) }
        };
        let axes = [
            vertical([0.0, 0.0, an.torso_cz]),
            vertical([0.0, 0.0, an.head_z]),
            limb(lines_arm[0][0], lines_arm[0][2], [1.0, 0.0, 0.0]),
            limb(lines_arm[1][0], lines_arm[1][2], [-1.0, 0.0, 0.0]),
            limb(lines_leg[0][0], lines_leg[0][2], [1.0, 0.0, 0.0]),
            limb(lines_leg[1][0], lines_leg[1][2], [-1.0, 0.0, 0.0]),
            limb(lines_leg[0][2], lines_leg[0][3], [0.0, 1.0, 0.0]),
            limb(lines_leg[1][2], lines_leg[1][3], [0.0, 1.0, 0.0]),
        ];
        let chart = w
            .iter()
            .map(|x| {
                let scores = [
                    1.0 - (x.arm[0] + x.arm[1] + x.leg[0] + x.leg[1] + x.head),
                    x.head,
                    x.arm[0],
                    x.arm[1],
                    x.leg[0] - x.foot[0],
                    x.leg[1] - x.foot[1],
                    x.foot[0],
                    x.foot[1],
                ];
                (0..8).max_by(|&a, &b| scores[a].total_cmp(&scores[b])).unwrap_or(0) as u8
            })
            .collect();

        let bone = |name: &str| sk.index(name).unwrap_or(0) as u16;
        let bones = Bones { pelvis: bone("pelvis"), thigh: [bone("thigh_l"), bone("thigh_r")], head: bone("head"), neck: bone("neck_01") };
        let chart: Vec<u8> = chart;
        let radii: [Vec<f32>; 8] = std::array::from_fn(|c| {
            let ax: &Axis = &axes[c];
            let mut bins = vec![(0f32, 0f32); RADIUS_BINS];
            for &v in body.iter().filter(|&&v| chart[v] as usize == c) {
                let q = sub(pos[v], ax.a);
                let i = ((dot(q, ax.k) + RADIUS_FROM) / RADIUS_STEP).clamp(0.0, RADIUS_BINS as f32 - 1.0) as usize;
                bins[i].0 += len(perp(q, ax.k));
                bins[i].1 += 1.0;
            }
            let (sum, count) = bins.iter().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            let mean = if count > 0.0 { sum / count } else { 0.05 };
            // The torso and head keep one radius, so stripes hang straight.
            if c as u8 == TORSO || c as u8 == HEAD {
                return vec![mean; RADIUS_BINS];
            }
            let known: Vec<(usize, f32)> = bins.iter().enumerate().filter(|(_, b)| b.1 > 0.0).map(|(i, b)| (i, b.0 / b.1)).collect();
            let mut row: Vec<f32> = (0..RADIUS_BINS).map(|i| known.iter().min_by_key(|k| k.0.abs_diff(i)).map_or(mean, |k| k.1)).collect();
            for _ in 0..4 {
                let c = row.clone();
                for i in 1..RADIUS_BINS - 1 {
                    row[i] = (c[i - 1] + 2.0 * c[i] + c[i + 1]) * 0.25;
                }
            }
            row
        });
        let tube_candidates: Vec<u32> = body
            .iter()
            .copied()
            .filter(|&v| w[v].arm[0] + w[v].arm[1] < 0.25 && w[v].head + w[v].neck < 0.3 && pos[v][1] < an.apex)
            .map(|v| v as u32)
            .collect();

        let leg_candidates: [Vec<u32>; 2] = std::array::from_fn(|s| body.iter().filter(|&&v| w[v].leg[s] > 0.5).map(|&v| v as u32).collect());
        let head_candidates: Vec<u32> = body.iter().filter(|&&v| w[v].head + w[v].neck > 0.5 && pos[v][2] < an.head_z + 0.09).map(|&v| v as u32).collect();
        let edges_of = |list: &[u32]| -> Vec<[u32; 2]> {
            let at: HashMap<u32, u32> = list.iter().enumerate().map(|(i, &v)| (v, i as u32)).collect();
            list.iter()
                .enumerate()
                .flat_map(|(i, &v)| neighbours[v as usize].iter().filter_map(|u| at.get(u).copied()).filter(move |&j| j > i as u32).map(move |j| [i as u32, j]).collect::<Vec<_>>())
                .collect()
        };
        let tube_edges = edges_of(&tube_candidates);
        let leg_edges = std::array::from_fn(|s| edges_of(&leg_candidates[s]));
        let head_edges = edges_of(&head_candidates);
        // The detail is where the chest's mesh is finest.
        let fine: Vec<V3> = body
            .iter()
            .filter(|&&v| !neighbours[v].is_empty() && len(sub(pos[v], apex_p)) < 0.06)
            .filter(|&&v| neighbours[v].iter().map(|&u| len(sub(pos[u as usize], pos[v]))).sum::<f32>() < 0.0045 * neighbours[v].len() as f32)
            .map(|&v| pos[v])
            .collect();
        let detail = mul(fine.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / fine.len().max(1) as f32);
        let chest_detail: Vec<u32> = body
            .iter()
            .filter(|&&v| len(sub([pos[v][0].abs(), pos[v][1], pos[v][2]], detail)) < 0.017)
            .map(|&v| v as u32)
            .collect();
        let mut privates: Vec<u32> = pack
            .face_group("helper-genital")
            .map(|g| pack.render.indices[g.start as usize..(g.start + g.count) as usize].iter().map(|&i| pack.render.source_vertex[i as usize]).collect())
            .unwrap_or_default();
        privates.sort_unstable();
        privates.dedup();

        let chest_front = if chest_detail.is_empty() {
            vec![false; pos.len()]
        } else {
            let y = chest_detail.iter().map(|&v| pos[v as usize][1]).sum::<f32>() / chest_detail.len() as f32;
            (0..pos.len()).map(|v| pos[v][2] > 0.0 && pos[v][0].abs() < 0.17 && (y - 0.17..y + 0.06).contains(&pos[v][1]) && w[v].arm[0] + w[v].arm[1] < 0.5).collect()
        };
        Template { pos, normal, tris, neighbours, w, arm_d, leg_d, chart, axes, radii, an, bones, tube_candidates, tube_edges, leg_edges, head_edges, leg_candidates, head_candidates, chest_detail, chest_front, privates, cache: Mutex::new(HashMap::new()) }
    }

    /// Body triangles in base-mesh vertex ids.
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.tris
    }

    /// Skin that cloth lies flat over instead of following.
    pub fn smoothed_under_cloth(&self) -> &[u32] {
        &self.chest_detail
    }

    pub fn neighbours(&self) -> &[Vec<u32>] {
        &self.neighbours
    }

    /// (u, v, period) of a template point in a chart, metres.
    fn chart_uv(&self, chart: u8, p: V3) -> (f32, f32, f32) {
        let ax = &self.axes[chart as usize];
        let q = sub(p, ax.a);
        let along = dot(q, ax.k);
        let x = ((along + RADIUS_FROM) / RADIUS_STEP - 0.5).clamp(0.0, RADIUS_BINS as f32 - 1.001);
        let (i, row) = (x as usize, &self.radii[chart as usize]);
        let r = (row[i] + (row[i + 1] - row[i]) * (x - i as f32)).max(0.01);
        let rad = perp(q, ax.k);
        let v = if chart == TORSO || chart == HEAD { p[1] } else { -along };
        (dot(rad, ax.e1).atan2(dot(rad, ax.e0)) * r, v, TAU * r)
    }

    /// Template height for a hem `length` (0 = under the bust .. 1 = ankle).
    fn hem_y(&self, length: f32) -> f32 {
        let a = &self.an;
        let pts = [
            (0.0, a.apex - 0.085),
            (0.15, a.navel - 0.01),
            (0.3, a.hip),
            (0.45, a.crotch - 0.12),
            (0.6, a.knee),
            (0.8, (a.knee + a.knee - a.ankle_d + a.knee_d) * 0.5),
            (1.0, a.knee - (a.ankle_d - a.knee_d) + 0.012),
        ];
        let l = length.clamp(-0.3, 1.0);
        if l <= pts[0].0 {
            return pts[0].1 + (pts[0].0 - l) * 0.3;
        }
        for s in pts.windows(2) {
            if l <= s[1].0 {
                let t = (l - s[0].0) / (s[1].0 - s[0].0);
                return s[0].1 + (s[1].1 - s[0].1) * t;
            }
        }
        pts[6].1
    }
}

// ------------------------------------------------------------------ topology

/// A garment piece's connectivity, UV layout and edges.
#[derive(Debug, Clone, Default)]
struct Topo {
    tris: Vec<[u32; 3]>,
    render_src: Vec<u32>,
    /// Metres.
    render_uv: Vec<[f32; 2]>,
    render_tris: Vec<[u32; 3]>,
    first_render: Vec<u32>,
    /// Directed boundary edges, in their triangle's winding.
    boundary: Vec<[u32; 2]>,
    neighbours: Vec<Vec<u32>>,
    on_boundary: Vec<bool>,
}

impl Topo {
    fn build(n: usize, tris: Vec<[u32; 3]>, chart_of: impl Fn(u32) -> u8, uv_of: impl Fn(u32, u8) -> (f32, f32, f32)) -> Topo {
        let mut key: HashMap<(u32, u8, bool), u32> = HashMap::new();
        let mut render_src = Vec::new();
        let mut render_uv = Vec::new();
        let mut render_tris = Vec::with_capacity(tris.len());
        for t in &tris {
            let charts = t.map(&chart_of);
            let chart = if charts[1] == charts[2] { charts[1] } else { charts[0] };
            let uv = t.map(|v| uv_of(v, chart));
            let umax = uv.iter().map(|x| x.0).fold(f32::NEG_INFINITY, f32::max);
            let umin = uv.iter().map(|x| x.0).fold(f32::INFINITY, f32::min);
            let pmin = uv.iter().map(|x| x.2).fold(f32::INFINITY, f32::min);
            let wrap = pmin > 0.0 && umax - umin > 0.5 * pmin;
            let mut rt = [0u32; 3];
            for k in 0..3 {
                let wrapped = wrap && uv[k].0 < 0.0;
                let id = *key.entry((t[k], chart, wrapped)).or_insert_with(|| {
                    render_src.push(t[k]);
                    let u = if wrapped { uv[k].0 + uv[k].2 } else { uv[k].0 };
                    render_uv.push([u, uv[k].1]);
                    (render_src.len() - 1) as u32
                });
                rt[k] = id;
            }
            render_tris.push(rt);
        }
        let mut first_render = vec![u32::MAX; n];
        for (r, &s) in render_src.iter().enumerate() {
            if first_render[s as usize] == u32::MAX {
                first_render[s as usize] = r as u32;
            }
        }
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        for t in &tris {
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        let mut boundary = Vec::new();
        for t in &tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if !edges.contains_key(&(b, a)) && edges[&(a, b)] == 1 {
                    boundary.push([a, b]);
                }
            }
        }
        let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); n];
        for t in &tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if !neighbours[a as usize].contains(&b) {
                    neighbours[a as usize].push(b);
                }
                if !neighbours[b as usize].contains(&a) {
                    neighbours[b as usize].push(a);
                }
            }
        }
        let mut on_boundary = vec![false; n];
        for e in &boundary {
            on_boundary[e[0] as usize] = true;
            on_boundary[e[1] as usize] = true;
        }
        Topo { tris, render_src, render_uv, render_tris, first_render, boundary, neighbours, on_boundary }
    }
}

fn top4(acc: &mut Vec<(u16, f32)>) -> Influences {
    acc.retain(|a| a.1 > 0.0);
    acc.sort_by(|a, b| b.1.total_cmp(&a.1));
    acc.truncate(4);
    let total: f32 = acc.iter().map(|a| a.1).sum::<f32>().max(1e-9);
    let mut out = [(0u16, 0f32); 4];
    for (k, a) in acc.iter().enumerate() {
        out[k] = (a.0, a.1 / total);
    }
    out
}

fn blend(infl: &[Influences], parts: &[(u32, f32)]) -> Influences {
    let mut acc: Vec<(u16, f32)> = Vec::new();
    for &(v, k) in parts {
        let k = k.max(0.0);
        if k <= 0.0 {
            continue;
        }
        for &(b, w) in &infl[v as usize] {
            if w <= 0.0 {
                continue;
            }
            match acc.iter_mut().find(|a| a.0 == b) {
                Some(a) => a.1 += w * k,
                None => acc.push((b, w * k)),
            }
        }
    }
    top4(&mut acc)
}

/// Positions, normals, UVs, indices, skin and sources of a finished piece.
type Assembled = (Vec<V3>, Vec<V3>, Vec<[f32; 2]>, Vec<u32>, Vec<Influences>, Vec<[(u32, f32); 3]>);

/// Turns a piece (outer and inner surfaces on its topology) into a closed,
/// render-ready mesh: outer shell, inner shell and rims along open edges.
/// `welded` vertices join another piece, so their edges get no rim.
#[allow(clippy::too_many_arguments)]
fn assemble(topo: &Topo, outer: &[V3], inner: &[V3], shell_n: &[V3], welded: &dyn Fn(u32) -> bool, skin: &[Influences], sources: &[[(u32, f32); 3]], tile: f32) -> Assembled {
    let r = topo.render_src.len();
    let mut pos = Vec::with_capacity(r * 2);
    let mut nrm = Vec::with_capacity(r * 2);
    let mut uvs = Vec::with_capacity(r * 2);
    let mut src = Vec::with_capacity(r * 2);
    for (i, &s) in topo.render_src.iter().enumerate() {
        pos.push(outer[s as usize]);
        nrm.push(shell_n[s as usize]);
        uvs.push([topo.render_uv[i][0] / tile, topo.render_uv[i][1] / tile]);
        src.push(s);
    }
    for (i, &s) in topo.render_src.iter().enumerate() {
        pos.push(inner[s as usize]);
        nrm.push(mul(shell_n[s as usize], -1.0));
        uvs.push([topo.render_uv[i][0] / tile, topo.render_uv[i][1] / tile]);
        src.push(s);
    }
    let mut idx = Vec::with_capacity(topo.render_tris.len() * 6 + topo.boundary.len() * 6);
    for t in &topo.render_tris {
        idx.extend_from_slice(t);
    }
    for t in &topo.render_tris {
        idx.extend_from_slice(&[t[0] + r as u32, t[2] + r as u32, t[1] + r as u32]);
    }
    // Rims: one outer and one inner copy of each boundary vertex.
    let mut rim: HashMap<u32, (u32, u32)> = HashMap::new();
    let rim_start = pos.len();
    let open = || topo.boundary.iter().filter(|e| !(welded(e[0]) && welded(e[1])));
    for e in open() {
        for &v in e {
            rim.entry(v).or_insert_with(|| {
                let uv = topo.first_render.get(v as usize).and_then(|&f| topo.render_uv.get(f as usize)).copied().unwrap_or([0.0; 2]);
                let uv = [uv[0] / tile, uv[1] / tile];
                pos.push(outer[v as usize]);
                pos.push(inner[v as usize]);
                nrm.push([0.0; 3]);
                nrm.push([0.0; 3]);
                uvs.push(uv);
                uvs.push(uv);
                src.push(v);
                src.push(v);
                ((pos.len() - 2) as u32, (pos.len() - 1) as u32)
            });
        }
    }
    for e in open() {
        let (io, ii) = rim[&e[0]];
        let (jo, ji) = rim[&e[1]];
        for t in [[jo, io, ii], [jo, ii, ji]] {
            let [a, b, c] = t.map(|x| pos[x as usize]);
            let n = cross(sub(b, a), sub(c, a));
            for &x in &t {
                nrm[x as usize] = add(nrm[x as usize], n);
            }
            idx.extend_from_slice(&t);
        }
    }
    for n in &mut nrm[rim_start..] {
        *n = norm(*n);
    }
    let skin_out = if skin.is_empty() { Vec::new() } else { src.iter().map(|&s| skin[s as usize]).collect() };
    let src_out = if sources.is_empty() { Vec::new() } else { src.iter().map(|&s| sources[s as usize]).collect() };
    (pos, nrm, uvs, idx, skin_out, src_out)
}

// ------------------------------------------------------------------ cutting

/// A designed garment's piece on the template: which part of the body it covers.
struct Cut {
    /// Each piece vertex as a mix of base vertices (weights sum to 1).
    src: Vec<[(u32, f32); 3]>,
    /// Extra looseness at `fit` (metres) and fixed extra offset (soles, flares, hood).
    ease: Vec<f32>,
    extra: Vec<f32>,
    /// Template frontness of the head (for cap brims).
    head_front: Vec<f32>,
    /// On the hem a skirt loft joins (empty without one).
    weld: Vec<bool>,
    topo: Topo,
    hides: Vec<u32>,
    /// Fine chest detail under the garment, however near its edge.
    flat: Vec<u32>,
    /// The garment covers the crotch, so privates are hidden under it.
    covers_crotch: bool,
    smooth: u32,
}

struct Field {
    f: f32,
    ease: f32,
    extra: f32,
}

fn has_tube(kind: GarmentKind) -> bool {
    use GarmentKind::*;
    matches!(kind, TShirt | Shirt | TankTop | Sweater | Hoodie | Jacket | Coat | Robe | Dress | Skirt)
}

fn is_top(kind: GarmentKind) -> bool {
    use GarmentKind::*;
    matches!(kind, TShirt | Shirt | TankTop | Sweater | Hoodie | Jacket | Coat | Robe | Dress)
}

/// Coverage at a template vertex, or halfway to another one (`mid`: that
/// vertex and the point's position).
fn field(t: &Template, kind: GarmentKind, d: &DesignValues, v: usize, mid: Option<(usize, V3)>) -> Field {
    use GarmentKind::*;
    let (p, w) = match mid {
        Some((u, p)) => (p, t.w[v].half(&t.w[u])),
        None => (t.pos[v], t.w[v]),
    };
    let a = &t.an;
    let not = |x: f32| (0.5 - x) * K;
    let is = |x: f32| (x - 0.5) * K;
    let not_arms = not(w.arm[0]).min(not(w.arm[1]));
    let hypot = |x: f32, z: f32| (x * x + z * z).sqrt().max(1e-4);

    let sleeve_len = if kind == TankTop || kind == Swimsuit { 0.0 } else { d.sleeve_length.clamp(0.0, 1.0) };
    let sleeve_end = |s: usize| sleeve_len * a.wrist_d - t.arm_d[s][v];
    let sleeve = |s: usize| -> f32 {
        if sleeve_len < 0.03 {
            not(w.arm[s])
        } else {
            not(w.arm[s]).max(sleeve_end(s)).min(not(w.hand[s]) + 0.02)
        }
    };
    let neck_f = || -> f32 {
        let nw = d.neck_width.clamp(0.0, 1.5);
        let thr = (0.5 - 0.45 * nw).max(0.04);
        let f1 = (thr - (w.neck + w.head)) * K;
        let front = smoothstep((p[2] - a.neck_z) / hypot(p[0], p[2] - a.neck_z), -0.3, 0.8);
        let wdt = 0.06 + 0.1 * nw;
        let xr = (p[0].abs() / wdt).min(1.5);
        let round = (1.0 - xr * xr).max(0.0);
        let vee = (1.0 - xr).max(0.0);
        let shape = (round + (vee - round) * d.v_neck.clamp(0.0, 1.0)) * front;
        let back = a.neck_y + 0.03;
        let cut_y = back + (a.notch + 0.006 - back) * front - d.neckline.max(0.0) * 0.26 * shape;
        f1.min(cut_y - p[1])
    };
    let hem = t.hem_y(d.length);
    let tube = has_tube(kind) && hem < a.split;
    let hem_surface = if tube { a.split } else { hem };
    let open = || {
        let g = d.open_front.clamp(0.0, 0.8) * 0.2;
        if g > 0.001 && p[2] > a.torso_cz { p[0].abs() - g * 0.5 } else { 1.0 }
    };
    let waist_y = a.hip + 0.03 + (a.apex - 0.09 - a.hip - 0.03) * d.waist.clamp(-0.5, 1.5);
    let waist_f = waist_y - p[1];
    let underwear = matches!(kind, Briefs | Swimsuit);
    let leg_end = |s: usize| a.crotch_d[s] + d.length.clamp(-0.3, 1.0) * (a.ankle_d - a.crotch_d[s]) - t.leg_d[s][v];
    let leg = |s: usize| {
        if underwear {
            // A slanted leg line, from the crotch up to the hip.
            let rise = (0.75 - 1.8 * d.length).clamp(-1.5, 1.6);
            p[1] - (a.crotch - 0.012 + rise * (p[0].abs() - 0.028).max(0.0))
        } else {
            not(w.leg[s]).max(leg_end(s)).min(not(w.foot[s]) + 0.01)
        }
    };
    let head_front = smoothstep((p[2] - a.head_z) / hypot(p[0], p[2] - a.head_z), -0.2, 0.7);

    let mut f = match kind {
        TShirt | Shirt | TankTop | Sweater | Hoodie | Jacket | Coat | Robe | Dress => {
            sleeve(0).min(sleeve(1)).min(neck_f()).min(p[1] - hem_surface).min(open())
        }
        Trousers | Shorts | Leggings | Boxers | Briefs => waist_f.min(leg(0)).min(leg(1)).min(not_arms),
        Skirt => waist_f.min(p[1] - hem_surface).min(not_arms),
        Bodysuit => sleeve(0).min(sleeve(1)).min(neck_f()).min(leg(0)).min(leg(1)),
        Swimsuit => sleeve(0).min(sleeve(1)).min(neck_f()).min(leg(0)).min(leg(1)),
        Bra => {
            let front = smoothstep((p[2] - a.torso_cz) / hypot(p[0], p[2] - a.torso_cz), -0.2, 0.6);
            let lower = a.apex - 0.055 - 0.03 * d.length.clamp(0.0, 2.0);
            let top = a.apex - 0.015 + 0.06 * front;
            let band = (p[1] - lower).min(top - p[1]).min(not_arms);
            // Straps lean out from the cups to the middle of the shoulder.
            let up = ((p[1] - a.apex) / (a.neck_y - a.apex).max(0.05)).clamp(0.0, 1.0);
            let strap_x = a.apex_x + 0.004 + (0.098 - a.apex_x - 0.004) * up;
            let straps = if d.straps {
                (0.009 - (p[0].abs() - strap_x).abs()).min(p[1] - (a.apex - 0.03)).min(not_arms).min((0.45 - w.neck - w.head) * K)
            } else {
                -1.0
            };
            band.max(straps)
        }
        Socks | Shoes | Boots => {
            let shaft = match kind {
                Shoes => 0.012 + d.length.clamp(0.0, 1.0) * 0.06,
                _ => d.length.clamp(0.0, 2.5) * (a.ankle_d - a.knee_d),
            };
            let side = |s: usize| (is(w.foot[s]) + 0.005).max(t.leg_d[s][v] - (a.ankle_d - shaft)).min(is(w.leg[s])).min(not_arms);
            side(0).max(side(1))
        }
        Gloves => {
            let cuff = 0.015 + d.length.clamp(0.0, 2.5) * (a.wrist_d - a.elbow_d);
            let side = |s: usize| (is(w.hand[s]) + 0.005).max(t.arm_d[s][v] - (a.wrist_d - cuff)).min(is(w.arm[s]));
            side(0).max(side(1))
        }
        Beanie | Cap => {
            let band = if kind == Beanie {
                a.ear_top + 0.012 + (a.brow + 0.015 - a.ear_top - 0.012) * head_front - d.length * 0.05
            } else {
                a.ear_top + 0.03 + (a.brow + 0.022 - a.ear_top - 0.03) * head_front - d.length * 0.04
            };
            (p[1] - band).min(is(w.head))
        }
        Asset => -1.0,
    };
    if !f.is_finite() {
        f = -1.0;
    }

    // Looseness by region, then tight bands and extra shaping.
    let hands = w.hand[0] + w.hand[1];
    let feet = w.foot[0] + w.foot[1];
    let arms = (w.arm[0] + w.arm[1] - hands).max(0.0);
    let legs = (w.leg[0] + w.leg[1] - feet).max(0.0);
    let hn = (w.head + w.neck).min(1.0);
    let torso = (1.0 - arms - legs - hands - feet - hn).max(0.0);
    let fit = d.fit.max(0.0);
    let mut ease = fit * (0.045 * torso + 0.03 * arms + 0.035 * legs + 0.012 * (hands + feet) + 0.02 * hn);
    let mut extra = 0.0;
    if is_top(kind) {
        ease *= smoothstep(neck_f(), 0.0, 0.05).max(hn);
        if sleeve_len >= 0.03 {
            for s in 0..2 {
                let k = (1.0 - smoothstep(sleeve_end(s), 0.0, 0.05)) * w.arm[s];
                ease *= 1.0 - d.cuffs.clamp(0.0, 1.0) * k;
                extra += d.cuffs.clamp(0.0, 1.0) * 0.0025 * k;
                let fl = (1.0 - smoothstep(sleeve_end(s), 0.0, 0.3)).powi(2) * w.arm[s];
                extra += d.sleeve_flare.max(0.0) * 0.09 * fl;
            }
        }
        if !tube && d.cuffs > 0.0 {
            let k = 1.0 - smoothstep(p[1] - hem_surface, 0.0, 0.05);
            ease *= 1.0 - d.cuffs.clamp(0.0, 1.0) * k * 0.7;
        }
    }
    if matches!(kind, Trousers | Shorts | Leggings | Boxers | Briefs | Skirt) {
        ease *= smoothstep(waist_f, 0.0, 0.07);
        extra += d.cuffs.clamp(0.0, 1.0) * 0.002 * (1.0 - smoothstep(waist_f, 0.0, 0.04));
    }
    if matches!(kind, Trousers | Shorts | Leggings | Boxers) {
        for s in 0..2 {
            let span = (a.ankle_d - a.crotch_d[s]).max(0.1);
            let lt = (t.leg_d[s][v] - a.crotch_d[s]) / span;
            extra += d.flare.max(0.0) * 0.06 * smoothstep(lt, 0.5, 1.0) * w.leg[s];
            let k = (1.0 - smoothstep(leg_end(s), 0.0, 0.05)) * w.leg[s];
            ease *= 1.0 - d.cuffs.clamp(0.0, 1.0) * k;
            extra += d.cuffs.clamp(0.0, 1.0) * 0.0025 * k;
        }
    }
    if kind.is_footwear() {
        let down = smoothstep(-t.normal[v][1], 0.3, 0.75);
        extra += feet.min(1.0) * (d.sole_cm.max(0.0) * 0.01 * down + 0.003);
    }
    Field { f, ease, extra: extra.max(0.0) }
}

impl Cut {
    fn new(t: &Template, kind: GarmentKind, d: &DesignValues) -> Cut {
        let n = t.pos.len();
        let mut fv = vec![-1.0f32; n];
        let mut ease = vec![0f32; n];
        let mut extra = vec![0f32; n];
        let mut used = vec![false; n];
        for tri in &t.tris {
            for &v in tri {
                used[v as usize] = true;
            }
        }
        for v in 0..n {
            if used[v] {
                let f = field(t, kind, d, v, None);
                fv[v] = if f.f.abs() < 1e-7 { 1e-7 } else { f.f };
                ease[v] = f.ease;
                extra[v] = f.extra;
            }
        }
        let hides: Vec<u32> = (0..n)
            // Loose edges can be looked into, so the skin near them stays.
            // On the chest only right at the edge: cloth hangs there, and a
            // big bust would press through it.
            .filter(|&v| {
                let margin = if d.open_front > 0.0 { HIDE_MARGIN + 1.5 * ease[v] + 0.06 } else if t.chest_front[v] { 0.012 } else { HIDE_MARGIN + 1.5 * ease[v] };
                used[v] && fv[v] > margin && t.w[v].head + t.w[v].neck < 0.3
            })
            .map(|v| v as u32)
            .collect();

        // With the ring around it: a triangle is only left out when all its corners are.
        let mut flat: Vec<u32> = t.chest_detail.iter().flat_map(|&v| t.neighbours[v as usize].iter().copied().chain([v])).filter(|&v| used[v as usize] && fv[v as usize] > 0.0).collect();
        flat.sort_unstable();
        flat.dedup();

        // Clip the body triangles at f = 0, small pieces on a finer mesh.
        type Src = [(u32, f32); 3];
        let mut nodes: Vec<Src> = (0..n as u32).map(|v| [(v, 1.0), (v, 0.0), (v, 0.0)]).collect();
        let mut tris_in: Vec<[u32; 3]> = t.tris.clone();
        if matches!(kind, GarmentKind::Bra | GarmentKind::Briefs) {
            let mut mids: HashMap<(u32, u32), u32> = HashMap::new();
            let mut fine = Vec::new();
            for tri in &t.tris {
                // Only near the garment: elsewhere nothing is cut.
                if tri.iter().all(|&v| fv[v as usize] < -0.03) {
                    continue;
                }
                let m: [u32; 3] = std::array::from_fn(|k| {
                    let (a, b) = (tri[k], tri[(k + 1) % 3]);
                    *mids.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        nodes.push([(a, 0.5), (b, 0.5), (a, 0.0)]);
                        let (va, vb) = (a as usize, b as usize);
                        let p = lerp(t.pos[va], t.pos[vb], 0.5);
                        let f = field(t, kind, d, va, Some((vb, p))).f;
                        fv.push(if f.abs() < 1e-7 { 1e-7 } else { f });
                        ease.push((ease[va] + ease[vb]) * 0.5);
                        extra.push((extra[va] + extra[vb]) * 0.5);
                        (nodes.len() - 1) as u32
                    })
                });
                fine.extend_from_slice(&[[tri[0], m[0], m[2]], [m[0], tri[1], m[1]], [m[2], m[1], tri[2]], [m[0], m[1], m[2]]]);
            }
            tris_in = fine;
        }
        let mut src: Vec<Src> = Vec::new();
        let mut cut_ease: Vec<f32> = Vec::new();
        let mut cut_extra: Vec<f32> = Vec::new();
        let mut of_node = vec![u32::MAX; nodes.len()];
        let mut of_edge: HashMap<(u32, u32), u32> = HashMap::new();
        let mut tris = Vec::new();
        for tri in &tris_in {
            let inside = tri.map(|v| fv[v as usize] > 0.0);
            let mut poly: Vec<u32> = Vec::with_capacity(4);
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                if inside[k] {
                    if of_node[a as usize] == u32::MAX {
                        of_node[a as usize] = src.len() as u32;
                        src.push(nodes[a as usize]);
                        cut_ease.push(ease[a as usize]);
                        cut_extra.push(extra[a as usize]);
                    }
                    poly.push(of_node[a as usize]);
                }
                if inside[k] != inside[(k + 1) % 3] {
                    poly.push(*of_edge.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        let (i, o) = if inside[k] { (a as usize, b as usize) } else { (b as usize, a as usize) };
                        let tt = (fv[i] / (fv[i] - fv[o])).clamp(0.0, 1.0);
                        src.push(mix(&nodes[i], &nodes[o], tt));
                        cut_ease.push(ease[i] + (ease[o] - ease[i]) * tt);
                        cut_extra.push(extra[i] + (extra[o] - extra[i]) * tt);
                        (src.len() - 1) as u32
                    }));
                }
            }
            for k in 2..poly.len() {
                tris.push([poly[0], poly[k - 1], poly[k]]);
            }
        }
        let tpl: Vec<V3> = src.iter().map(|s| s.iter().fold([0.0; 3], |a, &(v, w)| add(a, mul(t.pos[v as usize], w)))).collect();
        let head_front: Vec<f32> = tpl
            .iter()
            .map(|p| {
                let dz = p[2] - t.an.head_z;
                dz / (p[0] * p[0] + dz * dz).sqrt().max(1e-4)
            })
            .collect();
        // Vertices on the hem a skirt loft is welded to.
        let hem = t.hem_y(d.length);
        let weld: Vec<bool> = if has_tube(kind) && hem < t.an.split {
            tpl.iter().zip(&src).map(|(p, s)| (p[1] - t.an.split).abs() < 2e-4 && t.w[s[0].0 as usize].arm.iter().sum::<f32>() < 0.3).collect()
        } else {
            Vec::new()
        };
        let lead = |i: u32| {
            let s = &src[i as usize];
            (0..3).max_by(|&a, &b| s[a].1.total_cmp(&s[b].1)).map_or(s[0].0, |k| s[k].0)
        };
        let topo = Topo::build(src.len(), tris, |i| t.chart[lead(i) as usize], |i, chart| t.chart_uv(chart, tpl[i as usize]));
        // Loose cloth spans hollows instead of following them.
        let loose = if has_tube(kind) { 40.0 } else { 10.0 };
        let smooth = (2.0 + d.fit.max(0.0) * loose).round().clamp(1.0, 60.0) as u32;
        let covers_crotch = fv[t.an.crotch_vertex as usize] > 0.0;
        Cut { src, ease: cut_ease, extra: cut_extra, head_front, weld, topo, hides, flat, covers_crotch, smooth }
    }
}

/// Mix of two weighted points (`tt` towards the second); at most three distinct vertices.
fn mix(a: &[(u32, f32); 3], b: &[(u32, f32); 3], tt: f32) -> [(u32, f32); 3] {
    let mut out: Vec<(u32, f32)> = Vec::with_capacity(4);
    for (s, k) in [(a, 1.0 - tt), (b, tt)] {
        for &(v, w) in s {
            if w * k <= 0.0 {
                continue;
            }
            match out.iter_mut().find(|o| o.0 == v) {
                Some(o) => o.1 += w * k,
                None => out.push((v, w * k)),
            }
        }
    }
    let first = out.first().copied().unwrap_or(a[0]);
    std::array::from_fn(|i| out.get(i).copied().unwrap_or((first.0, 0.0)))
}

// ------------------------------------------------------------------ evaluation

struct EvalBody<'a> {
    pos: &'a [V3],
    normal: Vec<V3>,
}

/// Outer and inner surfaces of a cut on a body.
/// `hangs`: base vertices where the cloth is pulled straight over hollows
/// (loose tops over the chest), if this garment does that.
fn place_cut(cut: &Cut, body: &EvalBody, clr: &mut [f32], d: &DesignValues, hangs: Option<&[bool]>) -> (Vec<V3>, Vec<V3>) {
    let n = cut.src.len();
    let thick = (d.thickness_mm * 0.001).max(0.0003);
    let clearance = |clr: &[f32], s: &[(u32, f32); 3]| s.iter().filter(|x| x.1 > 0.0).map(|x| clr[x.0 as usize]).fold(0.0, f32::max);
    let mut base = Vec::with_capacity(n);
    let mut dir = Vec::with_capacity(n);
    let mut min_off = Vec::with_capacity(n);
    let mut outer = Vec::with_capacity(n);
    for (i, s) in cut.src.iter().enumerate() {
        let p = s.iter().fold([0.0; 3], |a, &(v, w)| add(a, mul(body.pos[v as usize], w)));
        let nn = norm(s.iter().fold([0.0; 3], |a, &(v, w)| add(a, mul(body.normal[v as usize], w))));
        let m = clearance(clr, s) + GAP + cut.extra[i];
        base.push(p);
        dir.push(nn);
        min_off.push(m);
        outer.push(add(p, mul(nn, m + cut.ease[i])));
    }
    let topo = &cut.topo;
    let keep_out = |p: V3, i: usize| {
        let off = dot(sub(p, base[i]), dir[i]);
        let want = min_off[i] + cut.ease[i] * 0.35;
        if off < want { add(p, mul(dir[i], want - off)) } else { p }
    };
    // Edges only smooth along themselves.
    let average = |pts: &[V3], i: usize| {
        let nb = topo.neighbours[i].iter().filter(|&&j| !topo.on_boundary[i] || topo.on_boundary[j as usize]);
        let (sum, cnt) = nb.fold(([0f32; 3], 0usize), |(s, c), &j| (add(s, pts[j as usize]), c + 1));
        if cnt > 0 { mul(sum, 1.0 / cnt as f32) } else { pts[i] }
    };
    let mut next = outer.clone();
    for _ in 0..cut.smooth {
        for i in 0..n {
            let step = mul(sub(average(&outer, i), outer[i]), 0.5);
            // Only in or out: sliding along the skin would warp the pattern.
            let step = if topo.on_boundary[i] { step } else { mul(dir[i], dot(step, dir[i])) };
            next[i] = keep_out(add(outer[i], step), i);
        }
        std::mem::swap(&mut outer, &mut next);
    }
    // Even out the edges (alternating steps, so openings don't shrink).
    let edge: Vec<usize> = (0..n).filter(|&i| topo.on_boundary[i]).collect();
    for step in 0..24 {
        let k = if step % 2 == 0 { 0.5 } else { -0.52 };
        let moved: Vec<V3> = edge.iter().map(|&i| lerp(outer[i], average(&outer, i), k)).collect();
        for (&i, p) in edge.iter().zip(moved) {
            outer[i] = p;
        }
    }
    for &i in &edge {
        outer[i] = keep_out(outer[i], i);
    }
    if let Some(hangs) = hangs {
        // Pulled tight like a skin over a drum: points in a hollow move forward
        // to the middle of their neighbours, nothing moves back.
        let k = (d.fit * 5.0).clamp(0.0, 1.0);
        let free: Vec<usize> = (0..n).filter(|&i| !topo.on_boundary[i] && cut.src[i].iter().all(|&(v, w)| w <= 0.0 || hangs[v as usize])).collect();
        let forward: Vec<V3> = free.iter().map(|&i| norm([outer[i][0] * 0.5, 0.0, outer[i][2].max(0.02)])).collect();
        let start = outer.clone();
        for _ in 0..(160.0 * k) as usize {
            for (&i, f) in free.iter().zip(&forward) {
                let step = sub(average(&outer, i), outer[i]);
                let out = dot(step, *f).max(0.0);
                outer[i] = add(outer[i], mul(*f, out));
                // Where it hangs clear of the body it also evens out up and down.
                if dot(sub(outer[i], start[i]), *f) > 0.004 {
                    outer[i][1] += step[1] * 0.5;
                }
            }
        }
    }
    let mut inner = Vec::with_capacity(n);
    for i in 0..n {
        let c = min_off[i] - GAP - cut.extra[i] + 0.0005;
        let p = sub(outer[i], mul(dir[i], thick));
        let off = dot(sub(p, base[i]), dir[i]);
        inner.push(if off < c { add(p, mul(dir[i], c - off)) } else { p });
    }
    for i in 0..n {
        let off = dot(sub(outer[i], base[i]), dir[i]).max(0.0) + thick;
        for &(v, w) in &cut.src[i] {
            if w > 0.0 {
                let c = &mut clr[v as usize];
                *c = c.max(off * w.max(0.5).min(1.0));
            }
        }
    }
    (outer, inner)
}

// ------------------------------------------------------------------ lofts

/// Convex hull (x, z) of points, counter-clockwise.
fn hull(mut pts: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross2 = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut h: Vec<[f32; 2]> = Vec::with_capacity(pts.len() * 2);
    for &p in &pts {
        while h.len() >= 2 && cross2(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
            h.pop();
        }
        h.push(p);
    }
    let lower = h.len() + 1;
    for &p in pts.iter().rev().skip(1) {
        while h.len() >= lower && cross2(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
            h.pop();
        }
        h.push(p);
    }
    h.pop();
    h
}

/// Distance from `c` to the hull boundary along `dir`.
fn ray_hull(h: &[[f32; 2]], c: [f32; 2], dir: [f32; 2]) -> f32 {
    let mut best: f32 = 0.0;
    for i in 0..h.len() {
        let (a, b) = (h[i], h[(i + 1) % h.len()]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let den = dir[0] * e[1] - dir[1] * e[0];
        if den.abs() < 1e-9 {
            continue;
        }
        let ac = [a[0] - c[0], a[1] - c[1]];
        let t = (ac[0] * e[1] - ac[1] * e[0]) / den;
        let s = (ac[0] * dir[1] - ac[1] * dir[0]) / den;
        if t > 0.0 && (-1e-4..=1.0001).contains(&s) {
            best = best.max(t);
        }
    }
    best
}

const TAU: f32 = std::f32::consts::TAU;

/// Direction (x, z) of an angle around the vertical: 0 = front, a quarter turn = the left side.
fn around(phi: f32) -> [f32; 2] {
    [phi.sin(), phi.cos()]
}

fn angle(c: [f32; 2], p: V3) -> f32 {
    (p[0] - c[0]).atan2(p[2] - c[1]).rem_euclid(TAU)
}

/// Value at an angle in a row sampled evenly all round.
fn at_angle(row: &[f32], phi: f32) -> f32 {
    let x = phi.rem_euclid(TAU) / TAU * row.len() as f32;
    let i = x.floor() as usize;
    let f = x - i as f32;
    row[i % row.len()] * (1.0 - f) + row[(i + 1) % row.len()] * f
}

/// 1-2-1 smoothing round a ring.
fn smooth_round(row: &mut [f32]) {
    let c = row.to_vec();
    let n = c.len();
    for k in 0..n {
        row[k] = (c[(k + n - 1) % n] + 2.0 * c[k] + c[(k + 1) % n]) * 0.25;
    }
}

/// 1-2-1 smoothing down the rings; the first and last stay.
fn smooth_down(rows: &mut [Vec<f32>]) {
    let c = rows.to_vec();
    for r in 1..rows.len().saturating_sub(1) {
        for k in 0..rows[r].len() {
            rows[r][k] = (c[r - 1][k] + 2.0 * c[r][k] + c[r + 1][k]) * 0.25;
        }
    }
}

fn hull_center(h: &[[f32; 2]]) -> [f32; 2] {
    let lo = h.iter().fold([f32::INFINITY; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
    let hi = h.iter().fold([f32::NEG_INFINITY; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
    [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5]
}

/// Outlines (x, z) of a surface at each height (highest first): where its
/// edges cross that height, and its points nearer than `half`. A height with
/// too few points takes the one above (or, at the top, below).
fn outlines(points: &[V3], edges: &[[u32; 2]], ys: &[f32], half: impl Fn(usize) -> f32) -> Option<Vec<Vec<[f32; 2]>>> {
    let mut cross: Vec<Vec<[f32; 2]>> = vec![Vec::new(); ys.len()];
    for e in edges {
        let (a, b) = (points[e[0] as usize], points[e[1] as usize]);
        let (a, b) = if a[1] >= b[1] { (a, b) } else { (b, a) };
        let first = ys.partition_point(|&y| y > a[1]);
        for (r, &y) in ys.iter().enumerate().skip(first).take_while(|x| *x.1 >= b[1]) {
            let k = (a[1] - y) / (a[1] - b[1]).max(1e-9);
            cross[r].push([a[0] + (b[0] - a[0]) * k, a[2] + (b[2] - a[2]) * k]);
        }
    }
    let mut sorted: Vec<&V3> = points.iter().collect();
    sorted.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let mut out: Vec<Vec<[f32; 2]>> = Vec::with_capacity(ys.len());
    let mut skipped = 0;
    for (r, &y) in ys.iter().enumerate() {
        let lo = sorted.partition_point(|p| p[1] < y - half(r));
        let hi = sorted.partition_point(|p| p[1] <= y + half(r));
        let mut near = std::mem::take(&mut cross[r]);
        near.extend(sorted[lo..hi].iter().map(|p| [p[0], p[2]]));
        let h = hull(near);
        if h.len() >= 3 {
            for _ in 0..std::mem::take(&mut skipped) {
                out.push(h.clone());
            }
            out.push(h);
        } else if let Some(last) = out.last().cloned() {
            out.push(last);
        } else {
            skipped += 1;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Rings of points from top to bottom, each running from the front round the left side.
struct Loft {
    pts: Vec<Vec<V3>>,
    centers: Vec<[f32; 2]>,
    /// The rings close; otherwise there is an opening at the front.
    closed: bool,
    cap_top: bool,
    cap_bottom: bool,
    /// Where the texture continues from: the radius and height (metres) at the first ring.
    uv_from: Option<(f32, f32)>,
}

struct Piece {
    topo: Topo,
    outer: Vec<V3>,
    inner: Vec<V3>,
    skin: Vec<Influences>,
}

impl Loft {
    /// The mesh; `skip(ring, angle)` leaves out faces (slits).
    fn build(&self, thick: f32, skip: impl Fn(usize, f32) -> bool) -> (Topo, Vec<V3>, Vec<V3>) {
        let (rings, cols) = (self.pts.len(), self.pts[0].len());
        let mut outer: Vec<V3> = self.pts.iter().flatten().copied().collect();
        let mut inner = Vec::with_capacity(outer.len() + 2);
        let mut uv = Vec::with_capacity(outer.len() + 2);
        let mut down = vec![-self.uv_from.map_or(0.0, |f| f.1); cols];
        let mut shift = 0.0;
        for r in 0..rings {
            let c = self.centers[r];
            let rad = |p: &V3| ((p[0] - c[0]).powi(2) + (p[2] - c[1]).powi(2)).sqrt();
            let mean = (self.pts[r].iter().map(rad).sum::<f32>() / cols as f32).max(0.005);
            if let (0, Some((from, _))) = (r, self.uv_from) {
                shift = from - mean;
            }
            let mean = (mean + shift).max(0.005);
            for (k, p) in self.pts[r].iter().enumerate() {
                if r > 0 {
                    down[k] += len(sub(*p, self.pts[r - 1][k]));
                }
                let phi = angle(c, *p);
                let u = if phi > TAU * 0.5 { phi - TAU } else { phi };
                uv.push((u * mean, -down[k], TAU * mean));
                let l = rad(p).max(1e-5);
                let k = ((l - thick) / l).max(0.0);
                // Inside a sole there is nothing to see: keep it flat.
                let y = if self.cap_bottom && p[1] < 0.0 { -0.0004 } else { p[1] };
                inner.push([c[0] + (p[0] - c[0]) * k, y, c[1] + (p[2] - c[1]) * k]);
            }
        }
        let quads = if self.closed { cols } else { cols - 1 };
        let mut tris = Vec::new();
        for r in 0..rings - 1 {
            for k in 0..quads {
                let k2 = (k + 1) % cols;
                if skip(r, angle(self.centers[r], lerp(self.pts[r][k], self.pts[r][k2], 0.5))) {
                    continue;
                }
                let (a, b, c, d) = ((r * cols + k) as u32, (r * cols + k2) as u32, ((r + 1) * cols + k2) as u32, ((r + 1) * cols + k) as u32);
                tris.push([a, c, b]);
                tris.push([a, d, c]);
            }
        }
        for (on, r, up) in [(self.cap_top, 0, true), (self.cap_bottom, rings - 1, false)] {
            if !on {
                continue;
            }
            let mid = mul(self.pts[r].iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / cols as f32);
            let id = outer.len() as u32;
            outer.push(mid);
            inner.push(if up { [mid[0], mid[1] - thick, mid[2]] } else { [mid[0], mid[1].max(-0.0004), mid[2]] });
            uv.push((0.0, uv[r * cols].1 + if up { 0.02 } else { -0.05 }, 0.0));
            for k in 0..quads {
                let (a, b) = ((r * cols + k) as u32, (r * cols + (k + 1) % cols) as u32);
                tris.push(if up { [id, a, b] } else { [id, b, a] });
            }
        }
        let topo = Topo::build(outer.len(), tris, |_| 0, |i, _| uv[i as usize]);
        (topo, outer, inner)
    }
}

/// A finished skirt loft, for layering later ones over it.
struct TubeRecord {
    y: Vec<f32>,
    c: Vec<[f32; 2]>,
    /// Radii all round, evenly spaced from the front.
    rad: Vec<Vec<f32>>,
    thick: f32,
}

impl TubeRecord {
    /// Distance from `c` along an angle to this loft's surface at height `y`.
    fn reach(&self, y: f32, c: [f32; 2], phi: f32) -> Option<f32> {
        if y > self.y[0] + 0.02 || y < *self.y.last()? {
            return None;
        }
        let i = self.y.iter().position(|&yy| yy <= y).unwrap_or(self.y.len() - 1);
        let d = around(phi);
        Some(at_angle(&self.rad[i], phi) + (self.c[i][0] - c[0]) * d[0] + (self.c[i][1] - c[1]) * d[1])
    }
}

/// The edge a skirt loft is welded to: points round the hips, by angle.
struct Hem {
    c: [f32; 2],
    y: f32,
    /// (angle, piece vertex, height, radius), by angle.
    ring: Vec<(f32, u32, f32, f32)>,
}

impl Hem {
    /// Neighbouring ring points at an angle, and how far between them.
    fn find(&self, phi: f32) -> (usize, usize, f32) {
        let n = self.ring.len();
        let j = self.ring.partition_point(|x| x.0 <= phi);
        let (a, b) = ((j + n - 1) % n, j % n);
        let span = (self.ring[b].0 - self.ring[a].0).rem_euclid(TAU).max(1e-6);
        (a, b, ((phi - self.ring[a].0).rem_euclid(TAU) / span).clamp(0.0, 1.0))
    }

    fn y_r(&self, phi: f32) -> (f32, f32) {
        let (a, b, f) = self.find(phi);
        let (p, q) = (self.ring[a], self.ring[b]);
        (p.2 + (q.2 - p.2) * f, p.3 + (q.3 - p.3) * f)
    }
}

/// Eases the lower part of a surface piece out to the outline of the hips,
/// so the skirt loft can carry on from it.
fn drape_hem(t: &Template, cut: &Cut, outer: &mut [V3], inner: &mut [V3], thick: f32, scale: f32) -> Option<Hem> {
    let on: Vec<usize> = (0..cut.weld.len()).filter(|&i| cut.weld[i]).collect();
    if on.len() < 8 {
        return None;
    }
    let y = on.iter().map(|&i| outer[i][1]).sum::<f32>() / on.len() as f32;
    let span = 0.1 * scale;
    let near: Vec<usize> = (0..outer.len())
        .filter(|&i| outer[i][1] < y + span * 1.2 && t.w[cut.src[i][0].0 as usize].arm.iter().sum::<f32>() < 0.3)
        .collect();
    let pts: Vec<V3> = near.iter().map(|&i| outer[i]).collect();
    let levels: Vec<f32> = (0..10).rev().map(|l| y + span * l as f32 / 9.0).collect();
    let hulls = outlines(&pts, &[], &levels, |_| span * 0.12)?;
    let c = hull_center(hulls.last()?);
    for &i in &near {
        let h = outer[i][1] - y;
        let w = if cut.weld[i] { 1.0 } else { 1.0 - smoothstep(h, 0.0, span) };
        if w <= 0.0 {
            continue;
        }
        let x = (9.0 - (h / span).clamp(0.0, 1.0) * 9.0).clamp(0.0, 9.0);
        let (l, f) = ((x.floor() as usize).min(8), x - x.floor().min(8.0));
        let rad = [outer[i][0] - c[0], outer[i][2] - c[1]];
        let r = (rad[0] * rad[0] + rad[1] * rad[1]).sqrt().max(1e-4);
        let dir = [rad[0] / r, rad[1] / r];
        let rh = ray_hull(&hulls[l], c, dir) * (1.0 - f) + ray_hull(&hulls[l + 1], c, dir) * f;
        let push = (rh - r).max(0.0) * w;
        outer[i][0] += dir[0] * push;
        outer[i][2] += dir[1] * push;
        inner[i] = if cut.weld[i] {
            [outer[i][0] - dir[0] * thick, outer[i][1], outer[i][2] - dir[1] * thick]
        } else {
            [inner[i][0] + dir[0] * push, inner[i][1], inner[i][2] + dir[1] * push]
        };
    }
    let mut ring: Vec<(f32, u32, f32, f32)> = on
        .iter()
        .map(|&i| {
            let p = outer[i];
            (angle(c, p), i as u32, p[1], ((p[0] - c[0]).powi(2) + (p[2] - c[1]).powi(2)).sqrt())
        })
        .collect();
    ring.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(Hem { c, y, ring })
}

/// Maps template heights onto a body through skeleton landmarks.
struct Landmarks {
    pairs: Vec<(f32, f32)>,
    /// Size of this body next to the template.
    scale: f32,
    /// Where each foot points (x, z).
    foot_dir: [[f32; 2]; 2],
}

impl Landmarks {
    fn new(model: &MorphModel, t: &Template, body: &[V3]) -> Landmarks {
        let pack = model.pack();
        let sk_t = ue_skeleton(pack, &t.pos);
        let sk_b = ue_skeleton(pack, body);
        let y = |sk: &crate::rig::Skeleton, names: &[&str]| -> Option<f32> {
            let v: Vec<f32> = names.iter().filter_map(|n| sk.index(n).map(|i| sk.bones[i].head[1])).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
        };
        let mut pairs = Vec::new();
        for names in [&["foot_l", "foot_r"][..], &["calf_l", "calf_r"], &["thigh_l", "thigh_r"], &["spine_03"], &["spine_05"], &["neck_01"], &["eye_l", "eye_r"]] {
            if let (Some(a), Some(b)) = (y(&sk_t, names), y(&sk_b, names)) {
                pairs.push((a, b));
            }
        }
        for v in [t.an.crotch_vertex as usize, t.an.top_vertex as usize] {
            pairs.push((t.pos[v][1], body[v][1]));
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        pairs.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-4);
        let foot_dir = std::array::from_fn(|s| {
            let n = ["l", "r"][s];
            match (sk_b.index(&format!("foot_{n}")), sk_b.index(&format!("ball_{n}"))) {
                (Some(a), Some(b)) => {
                    let d = norm([sk_b.bones[b].tail[0] - sk_b.bones[a].head[0], 0.0, sk_b.bones[b].tail[2] - sk_b.bones[a].head[2]]);
                    [d[0], d[2]]
                }
                _ => [0.0, 1.0],
            }
        });
        let scale = (body[t.an.top_vertex as usize][1] / 1.666).clamp(0.05, 20.0);
        Landmarks { pairs, scale, foot_dir }
    }

    fn map(&self, y: f32) -> f32 {
        let p = &self.pairs;
        if p.len() < 2 {
            return y;
        }
        let seg = if y <= p[0].0 { 0 } else if y >= p[p.len() - 1].0 { p.len() - 2 } else { p.windows(2).position(|w| y <= w[1].0).unwrap_or(0) };
        let (a, b) = (p[seg], p[seg + 1]);
        a.1 + (y - a.0) * (b.1 - a.1) / (b.0 - a.0).max(1e-6)
    }
}

/// The hanging part of a skirt, dress or coat, from the hem of the surface piece down.
#[allow(clippy::too_many_arguments)]
fn skirt(t: &Template, body: &EvalBody, clr: &[f32], lm: &Landmarks, d: &DesignValues, prev: &[TubeRecord], hem: &Hem, hem_skin: &[Influences]) -> Option<(Piece, TubeRecord)> {
    let y0 = hem.y;
    let y1 = lm.map(t.hem_y(d.length)).max(0.01);
    if y0 - y1 < 0.01 * lm.scale {
        return None;
    }
    let rings = ((y0 - y1) / (0.015 * lm.scale)).ceil().clamp(2.0, 120.0) as usize + 1;
    let thick = (d.thickness_mm * 0.001).max(0.0003);
    let cand: Vec<V3> = t
        .tube_candidates
        .iter()
        .map(|&v| add(body.pos[v as usize], mul(body.normal[v as usize], clr[v as usize] + GAP)))
        .collect();
    let ys: Vec<f32> = (0..rings).map(|r| y0 + (y1 - y0) * r as f32 / (rings - 1) as f32).collect();
    let slab = ((y0 - y1) / (rings - 1) as f32 * 0.8).max(0.012 * lm.scale);
    let hulls = outlines(&cand, &t.tube_edges, &ys, |_| slab)?;
    let blend_len = 0.1 * lm.scale;
    let drop = |r: usize| smoothstep(y0 - ys[r], 0.0, blend_len);
    let mut centers: Vec<[f32; 2]> = hulls.iter().map(|h| hull_center(h)).collect();
    for _ in 0..4 {
        let c = centers.clone();
        for r in 0..rings {
            let (a, b) = (c[r.saturating_sub(1)], c[(r + 1).min(rings - 1)]);
            centers[r] = [(a[0] + 2.0 * c[r][0] + b[0]) * 0.25, (a[1] + 2.0 * c[r][1] + b[1]) * 0.25];
        }
    }
    for (r, c) in centers.iter_mut().enumerate() {
        let k = drop(r);
        *c = [hem.c[0] + (c[0] - hem.c[0]) * k, hem.c[1] + (c[1] - hem.c[1]) * k];
    }
    let phi_of = |k: usize| TAU * k as f32 / SEGMENTS as f32;
    let hang = (d.fit.max(0.0) * 1.6).clamp(0.0, 1.0);
    let clear = GAP + thick;
    let ease = d.fit.max(0.0) * 0.02 * lm.scale + clear;
    let raw: Vec<Vec<f32>> = (0..rings).map(|r| (0..SEGMENTS).map(|k| ray_hull(&hulls[r], centers[r], around(phi_of(k)))).collect()).collect();
    let mut widest = vec![0f32; SEGMENTS];
    let mut rad: Vec<Vec<f32>> = Vec::with_capacity(rings);
    for r in 0..rings {
        let fall = y0 - ys[r];
        rad.push(
            (0..SEGMENTS)
                .map(|k| {
                    widest[k] = widest[k].max(raw[r][k]);
                    raw[r][k] + (widest[k] - raw[r][k]) * hang + ease + d.flare.max(0.0) * 0.4 * fall * smoothstep(fall, 0.0, 0.15 * lm.scale)
                })
                .collect(),
        );
    }
    for _ in 0..8 {
        smooth_down(&mut rad);
    }
    let start: Vec<f32> = (0..SEGMENTS).map(|k| hem.y_r(phi_of(k)).1).collect();
    let floor = |rad: &mut Vec<Vec<f32>>| {
        for r in 1..rings {
            for k in 0..SEGMENTS {
                let mut low = raw[r][k] + clear;
                for p in prev {
                    if let Some(reach) = p.reach(ys[r], centers[r], phi_of(k)) {
                        low = low.max(reach + p.thick + clear);
                    }
                }
                rad[r][k] = rad[r][k].max(low);
            }
        }
    };
    for (r, row) in rad.iter_mut().enumerate() {
        smooth_round(row);
        let k0 = drop(r);
        for (v, s) in row.iter_mut().zip(&start) {
            *v = s + (*v - s) * k0;
        }
    }
    floor(&mut rad);
    for _ in 0..3 {
        smooth_down(&mut rad);
    }
    floor(&mut rad);

    // An open front keeps the width it has at the hips.
    let gap = if d.open_front > 0.005 { hem.ring[0].0.min(TAU - hem.ring[hem.ring.len() - 1].0) } else { 0.0 };
    let closed = gap <= 0.0;
    let half_gap = gap.sin() * hem.ring[0].3;
    let cols = if closed { SEGMENTS } else { SEGMENTS + 1 };
    let pts: Vec<Vec<V3>> = (0..rings)
        .map(|r| {
            let from = if closed { 0.0 } else { (half_gap / rad[r][0].max(1e-3)).clamp(0.0, 0.95).asin() };
            let settle = 1.0 - r as f32 / (rings - 1) as f32;
            (0..cols)
                .map(|k| {
                    let phi = from + (TAU - 2.0 * from) * k as f32 / SEGMENTS as f32;
                    let (hy, hr) = hem.y_r(phi);
                    let rr = if r == 0 { hr } else { at_angle(&rad[r], phi) };
                    let dir = around(phi);
                    [centers[r][0] + dir[0] * rr, ys[r] + (hy - y0) * settle, centers[r][1] + dir[1] * rr]
                })
                .collect()
        })
        .collect();
    let mut skin = Vec::new();
    if !hem_skin.is_empty() {
        let b = &t.bones;
        let knee_y = lm.map(t.an.knee);
        for (r, ring) in pts.iter().enumerate() {
            let s = smoothstep((y0 - ys[r]) / (y0 - knee_y).max(0.05), 0.0, 1.0);
            let k = drop(r);
            for p in ring {
                let (ha, hb, f) = hem.find(angle(centers[r], *p));
                let a = (0.5 + (p[0] - centers[r][0]) / (0.25 * lm.scale)).clamp(0.0, 1.0);
                let mut acc: Vec<(u16, f32)> = Vec::new();
                let mut put = |b: u16, w: f32| match acc.iter_mut().find(|x| x.0 == b) {
                    Some(x) => x.1 += w,
                    None => acc.push((b, w)),
                };
                for (i, w) in [(ha, 1.0 - f), (hb, f)] {
                    for &(b, bw) in &hem_skin[hem.ring[i].1 as usize] {
                        put(b, bw * w * (1.0 - k));
                    }
                }
                put(b.pelvis, (1.0 - s) * k);
                put(b.thigh[0], s * a * k);
                put(b.thigh[1], s * (1.0 - a) * k);
                skin.push(top4(&mut acc));
            }
        }
    }
    let slit_y = y1 + d.slit.clamp(0.0, 1.0) * (y0 - y1);
    let loft = Loft { pts, centers: centers.clone(), closed, cap_top: false, cap_bottom: false, uv_from: Some((t.radii[TORSO as usize][0], t.an.split - 0.012)) };
    let (topo, outer, inner) = loft.build(thick, |r, phi| {
        d.slit > 0.0 && (ys[r] + ys[r + 1]) * 0.5 < slit_y && (phi - TAU * 0.25).abs() < TAU / SEGMENTS as f32 * 0.6
    });
    Some((Piece { topo, outer, inner, skin }, TubeRecord { y: ys, c: centers, rad, thick }))
}

/// A sock, shoe or boot: outlines of the foot and leg from the shaft down, closed underneath.
#[allow(clippy::too_many_arguments)]
fn footwear(t: &Template, body: &EvalBody, clr: &[f32], infl: &[Influences], lm: &Landmarks, kind: GarmentKind, d: &DesignValues, side: usize) -> Option<Piece> {
    let a = &t.an;
    let ankle_t = a.knee - (a.ankle_d - a.knee_d);
    let top_t = match kind {
        GarmentKind::Shoes => ankle_t + 0.004 + d.length.clamp(0.0, 1.0) * 0.06,
        _ => ankle_t + d.length.clamp(0.0, 2.5) * (a.ankle_d - a.knee_d),
    };
    let ankle = lm.map(ankle_t).max(0.01);
    let top = lm.map(top_t.min(a.crotch - 0.03));
    let thick = (d.thickness_mm * 0.001).max(0.0003);
    let shoe = kind.is_footwear();
    let off = GAP + thick + d.fit.max(0.0) * 0.012 * lm.scale + if shoe { 0.0025 } else { 0.0005 };
    let all: Vec<(u32, V3)> = t.leg_candidates[side]
        .iter()
        .map(|&v| {
            let (p, n) = (body.pos[v as usize], body.normal[v as usize]);
            let o = clr[v as usize] + off;
            (v, [p[0] + n[0] * o, p[1] + (n[1] * o).max(0.0), p[2] + n[2] * o])
        })
        .collect();
    let cand: Vec<(u32, V3)> = all.iter().filter(|x| x.1[1] < top + 0.05 * lm.scale).copied().collect();
    let knuckle = ankle * 1.15;
    let mut ys = Vec::new();
    if top > knuckle {
        let steps = ((top - knuckle) / (0.012 * lm.scale)).ceil().clamp(1.0, 90.0) as usize;
        ys.extend((0..steps).map(|i| top + (knuckle - top) * i as f32 / steps as f32));
    }
    let start = top.min(knuckle);
    const FOOT_RINGS: usize = 14;
    ys.extend((0..=FOOT_RINGS).map(|i| start * (1.0 - i as f32 / FOOT_RINGS as f32)));
    let half: Vec<f32> = (0..ys.len())
        .map(|r| {
            let up = if r > 0 { ys[r - 1] - ys[r] } else { 0.0 };
            let down = ys.get(r + 1).map_or(0.0, |y| ys[r] - y);
            up.max(down) * 0.8
        })
        .collect();
    let points: Vec<V3> = all.iter().map(|x| x.1).collect();
    let mut hulls = outlines(&points, &t.leg_edges[side], &ys, |r| half[r])?;
    if shoe {
        // Below the widest part of the foot the upper runs down to the sole
        // instead of curving in under it.
        for r in 1..hulls.len() {
            if ys[r] < ankle * 0.55 {
                let c = hull_center(&hulls[r - 1]);
                let above: Vec<[f32; 2]> = hulls[r - 1].iter().map(|p| [c[0] + (p[0] - c[0]) * 0.995, c[1] + (p[1] - c[1]) * 0.995]).collect();
                hulls[r] = hull(hulls[r].iter().copied().chain(above).collect());
            }
        }
    }
    let mut centers: Vec<[f32; 2]> = hulls.iter().map(|h| hull_center(h)).collect();
    let phi_of = |k: usize| TAU * k as f32 / SEGMENTS as f32;
    let mut pts: Vec<Vec<V3>> = hulls
        .iter()
        .zip(&centers)
        .zip(&ys)
        .map(|((h, &c), &y)| {
            let mut row: Vec<f32> = (0..SEGMENTS).map(|k| ray_hull(h, c, around(phi_of(k)))).collect();
            smooth_round(&mut row);
            (0..SEGMENTS).map(|k| [c[0] + around(phi_of(k))[0] * row[k], y, c[1] + around(phi_of(k))[1] * row[k]]).collect()
        })
        .collect();
    for _ in 0..2 {
        let c = pts.clone();
        for r in 1..pts.len() - 1 {
            for k in 0..SEGMENTS {
                for x in [0, 2] {
                    pts[r][k][x] = (c[r - 1][k][x] + 2.0 * c[r][k][x] + c[r + 1][k][x]) * 0.25;
                }
            }
        }
    }
    if shoe {
        // A little room in front of the toes.
        let f = lm.foot_dir[side];
        let reach = pts.iter().flatten().map(|p| p[0] * f[0] + p[2] * f[1]).fold(f32::NEG_INFINITY, f32::max);
        for (p, y) in pts.iter_mut().zip(&ys).flat_map(|(r, y)| r.iter_mut().map(move |p| (p, *y))) {
            if y < ankle {
                let k = smoothstep(p[0] * f[0] + p[2] * f[1], reach - 0.09 * lm.scale, reach) * 0.01 * lm.scale;
                p[0] += f[0] * k;
                p[2] += f[1] * k;
            }
        }
    }
    // Underneath: a sole with a small welt, or just the sock.
    let last = pts.last()?.clone();
    let c = *centers.last()?;
    let ring = |y: f32, grow: f32| -> Vec<V3> {
        last.iter()
            .map(|p| {
                let l = ((p[0] - c[0]).powi(2) + (p[2] - c[1]).powi(2)).sqrt().max(1e-4);
                let k = (l + grow) / l;
                [c[0] + (p[0] - c[0]) * k, y, c[1] + (p[2] - c[1]) * k]
            })
            .collect()
    };
    let sole = if shoe { d.sole_cm.max(0.0) * 0.01 } else { 0.0 };
    let extra: Vec<(f32, f32)> = if sole > 0.001 {
        let w = 0.003 * lm.scale;
        vec![(-0.0003, w), (-0.0008, w), (0.0012 - sole, w), (-sole, w - 0.0012)]
    } else {
        vec![(-(thick + GAP) * 0.6, -0.001), (-(thick + GAP), -0.004)]
    };
    for (y, grow) in extra {
        pts.push(ring(y, grow));
        centers.push(c);
    }
    let skin = if infl.is_empty() {
        Vec::new()
    } else {
        let mut skin: Vec<Influences> = pts
            .iter()
            .flatten()
            .map(|p| {
                let near = cand.iter().map(|(v, q)| (*v, dot(sub(*p, *q), sub(*p, *q)))).min_by(|a, b| a.1.total_cmp(&b.1));
                near.map_or([(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)], |n| infl[n.0 as usize])
            })
            .collect();
        let mid = skin[skin.len() - SEGMENTS];
        skin.push(mid);
        skin
    };
    let loft = Loft { pts, centers, closed: true, cap_top: false, cap_bottom: true, uv_from: None };
    let (topo, outer, inner) = loft.build(thick, |_, _| false);
    Some(Piece { topo, outer, inner, skin })
}

/// A hood round the head, open at the face.
fn hood(t: &Template, body: &EvalBody, clr: &[f32], lm: &Landmarks, d: &DesignValues, rigged: bool) -> Option<Piece> {
    let thick = (d.thickness_mm * 0.001).max(0.0003);
    let off = GAP + thick + (0.014 + 0.012 * d.fit.max(0.0)) * lm.scale;
    let points: Vec<V3> = t.head_candidates.iter().map(|&v| add(body.pos[v as usize], mul(body.normal[v as usize], clr[v as usize] + off))).collect();
    let top = points.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
    let bottom = lm.map(t.an.neck_y - 0.02);
    if !(top - bottom > 0.02) {
        return None;
    }
    const RINGS: usize = 30;
    let ys: Vec<f32> = (0..RINGS).map(|i| top - (top - bottom) * (1.0 - ((i as f32 + 0.35) / (RINGS as f32 - 0.65) * TAU * 0.25).cos())).collect();
    let step = |r: usize| if r == 0 { top - ys[0] } else { ys[r - 1] - ys[r] };
    let hulls = outlines(&points, &t.head_edges, &ys, |r| (step(r) * 0.9).max(0.004 * lm.scale))?;
    let c = hull_center(&hulls[RINGS / 2]);
    let phi_of = |k: usize| TAU * k as f32 / SEGMENTS as f32;
    // Hangs from the widest part of the head rather than hugging the neck.
    let mut widest = vec![0f32; SEGMENTS];
    let mut rad: Vec<Vec<f32>> = hulls
        .iter()
        .map(|h| {
            (0..SEGMENTS)
                .map(|k| {
                    let r = ray_hull(h, c, around(phi_of(k)));
                    widest[k] = widest[k].max(r);
                    r + (widest[k] - r) * 0.45
                })
                .collect()
        })
        .collect();
    for _ in 0..3 {
        smooth_down(&mut rad);
        rad.iter_mut().for_each(|r| smooth_round(r));
    }
    // The opening: an oval round the face.
    let (lo, hi) = (lm.map(t.an.chin - 0.015), lm.map(t.an.brow + 0.05));
    let pts: Vec<Vec<V3>> = ys
        .iter()
        .zip(&rad)
        .map(|(&y, row)| {
            let u = ((y - (lo + hi) * 0.5) / ((hi - lo) * 0.5).max(0.01)).abs();
            let half = 0.078 * lm.scale * (1.0 - u.powf(2.6)).max(0.0).powf(1.0 / 2.6);
            let mut from = 0.0;
            while from < 1.3 && at_angle(row, from) * from.sin() < half {
                from += 0.01;
            }
            (0..=SEGMENTS)
                .map(|k| {
                    let phi = from + (TAU - 2.0 * from) * k as f32 / SEGMENTS as f32;
                    let r = at_angle(row, phi);
                    [c[0] + around(phi)[0] * r, y, c[1] + around(phi)[1] * r]
                })
                .collect()
        })
        .collect();
    let mut skin = Vec::new();
    if rigged {
        let (low, high) = (lm.map(t.an.neck_y), lm.map(t.an.chin));
        let mut at = |y: f32| {
            let k = smoothstep(y, low, high);
            skin.push([(t.bones.head, k), (t.bones.neck, 1.0 - k), (0, 0.0), (0, 0.0)]);
        };
        pts.iter().flatten().for_each(|p| at(p[1]));
        at(top);
    }
    let loft = Loft { pts, centers: vec![c; RINGS], closed: false, cap_top: true, cap_bottom: false, uv_from: None };
    let (topo, outer, inner) = loft.build(thick, |_, _| false);
    Some(Piece { topo, outer, inner, skin })
}

/// A cap's brim: a thin peak out from the front of the cap's edge.
fn brim(cut: &Cut, outer: &[V3], head_bone: u16, rigged: bool) -> Option<(Topo, Vec<V3>, Vec<V3>, Vec<Influences>)> {
    let front: Vec<[u32; 2]> = cut.topo.boundary.iter().copied().filter(|e| cut.head_front[e[0] as usize] > 0.4 && cut.head_front[e[1] as usize] > 0.4).collect();
    if front.is_empty() {
        return None;
    }
    let centroid = {
        let s = outer.iter().fold([0f32; 3], |a, p| add(a, *p));
        mul(s, 1.0 / outer.len().max(1) as f32)
    };
    let mut idx: HashMap<u32, (u32, u32)> = HashMap::new();
    let mut pts = Vec::new();
    for e in &front {
        for &v in e {
            idx.entry(v).or_insert_with(|| {
                let b = outer[v as usize];
                let out = norm([b[0] - centroid[0], 0.0, b[2] - centroid[2]]);
                let dir = norm(add(add(out, [0.0, 0.0, 0.7]), [0.0, -0.25, 0.0]));
                let wdt = 0.07 * smoothstep(cut.head_front[v as usize], 0.4, 0.8);
                pts.push(b);
                pts.push(add(b, mul(dir, wdt.max(0.004))));
                ((pts.len() - 2) as u32, (pts.len() - 1) as u32)
            });
        }
    }
    let mut tris = Vec::new();
    for e in &front {
        // The cap edge runs one way round; keep the brim's top facing up.
        let (bi, oi) = idx[&e[0]];
        let (bj, oj) = idx[&e[1]];
        for t in [[bi, oi, oj], [bi, oj, bj]] {
            let [a, b, c] = t.map(|x| pts[x as usize]);
            if cross(sub(b, a), sub(c, a))[1] >= 0.0 {
                tris.push(t);
            } else {
                tris.push([t[0], t[2], t[1]]);
            }
        }
    }
    let inner: Vec<V3> = pts.iter().map(|p| sub(*p, [0.0, 0.004, 0.0])).collect();
    let n = pts.len();
    let uv: Vec<(f32, f32, f32)> = pts.iter().map(|p| (p[0], -p[2], 0.0)).collect();
    let topo = Topo::build(n, tris, |_| 0, |i, _| uv[i as usize]);
    let skin = if rigged { vec![[(head_bone, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]; n] } else { Vec::new() };
    Some((topo, pts, inner, skin))
}

fn look_for(g: &Garment, tile_key: bool) -> (GarmentLook, f32) {
    let f = g.fabric.resolve(g.kind);
    let tile = crate::fabric::tile_m(&f);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{:?}{:?}{}{}{:?}{}", f.material, f.color, f.pattern_scale_cm, f.roughness, f.pattern, f.pattern_color.to_hex()).hash(&mut h);
        f.picture.hash(&mut h);
        format!("fabric:{:016x}", h.finish())
    };
    let look = GarmentLook { key, tint: [1.0; 3], roughness: f.roughness, sheen: f.sheen, metalness: f.metalness, cutout: false, double_sided: false, maps: if tile_key { MapSource::Fabric(f) } else { MapSource::Plain } };
    (look, tile)
}

fn rgb01(c: crate::color::Rgb) -> [f32; 3] {
    c.0.map(|x| x as f32 / 255.0)
}

/// Fitted (modelled) garment: positions pushed outside earlier layers.
fn push_fitted(points: &mut [V3], anchors: &[[(u32, f32); 3]], body: &EvalBody, neighbours: &[Vec<u32>], clr: &mut [f32], thick: f32) {
    // Its own clearance only counts once the whole garment is placed.
    let mut own: Vec<(u32, f32)> = Vec::new();
    for (p, a) in points.iter_mut().zip(anchors) {
        let mut b = [0f32; 3];
        let mut nn = [0f32; 3];
        let mut need: f32 = 0.0;
        for &(v, w) in a {
            if w == 0.0 {
                continue;
            }
            b = add(b, mul(body.pos[v as usize], w));
            nn = add(nn, mul(body.normal[v as usize], w));
            need = need.max(clr[v as usize]);
        }
        let nn = norm(nn);
        let off = dot(sub(*p, b), nn);
        if need > 0.0 && off < need + GAP {
            *p = add(*p, mul(nn, need + GAP - off));
        }
        let off = dot(sub(*p, b), nn).max(0.0) + thick;
        for &(v, w) in a {
            if w > 0.2 {
                own.push((v, off));
            }
        }
    }
    let mut off_at: HashMap<u32, f32> = HashMap::new();
    for (v, off) in own {
        let o = off_at.entry(v).or_insert(off);
        *o = o.max(off);
    }
    // Its mesh is usually coarser than the body's: fill in the skin between.
    for _ in 0..3 {
        let mut fill: Vec<(u32, f32)> = Vec::new();
        for &v in off_at.keys() {
            for &u in &neighbours[v as usize] {
                if !off_at.contains_key(&u) {
                    let near: Vec<f32> = neighbours[u as usize].iter().filter_map(|x| off_at.get(x).copied()).collect();
                    if near.len() >= 2 {
                        fill.push((u, near.iter().copied().fold(0.0, f32::max)));
                    }
                }
            }
        }
        off_at.extend(fill);
    }
    for (v, off) in off_at {
        clr[v as usize] = clr[v as usize].max(off);
    }
}

/// How far a garment raises the character: soles all the way, anything else
/// (sock soles, long hems) by at most 1 cm.
fn lift_for(points: &[V3], footwear: bool) -> f32 {
    let low = points.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    (-low).clamp(0.0, if footwear { 0.5 } else { 0.01 })
}

fn fit_anchors(part: &PartAsset) -> Vec<[(u32, f32); 3]> {
    part.fit
        .iter()
        .map(|f| match *f {
            Fit::Vertex(v) => [(v, 1.0), (v, 0.0), (v, 0.0)],
            Fit::Triangle { v, w, .. } => [(v[0], w[0]), (v[1], w[1]), (v[2], w[2])],
        })
        .collect()
}

/// Builds every garment a character wears on `body` (every base-mesh vertex
/// of the evaluated body, before any lift). `custom` finds imported garments
/// by id (the part after `user:`).
pub fn dress(model: &MorphModel, spec: &CharacterSpec, body: &[V3], custom: &dyn Fn(&str) -> Option<Arc<GarmentFile>>) -> Dressed {
    if spec.clothing.garments.is_empty() {
        return Dressed::default();
    }
    // Cloth thickness and looseness are real sizes. Giants and tiny characters
    // are dressed at a human size and scaled back, or their skin would show
    // through (or their clothes would be all cloth).
    let (lo, hi) = body.iter().zip(model.body_mask()).filter(|(_, &m)| m).fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), (p, _)| (l.min(p[1]), h.max(p[1])));
    let height = (hi - lo).max(0.01);
    let k = height / height.clamp(1.0, 2.3);
    if (k - 1.0).abs() < 1e-3 {
        return dress_human(model, spec, body, custom);
    }
    let sized: Vec<V3> = body.iter().map(|p| mul(*p, 1.0 / k)).collect();
    let mut out = dress_human(model, spec, &sized, custom);
    out.lift *= k;
    out.garments.iter_mut().flat_map(|g| &mut g.positions).for_each(|p| *p = mul(*p, k));
    if let Some(c) = &mut out.head_cover {
        c.center = mul(c.center, k);
        c.reach.iter_mut().for_each(|r| *r *= k);
    }
    out
}

fn dress_human(model: &MorphModel, spec: &CharacterSpec, body: &[V3], custom: &dyn Fn(&str) -> Option<Arc<GarmentFile>>) -> Dressed {
    let clothing = &spec.clothing;
    let t = model.clothing_template();
    let pack = model.pack();
    let infl = model.influences();
    let rigged = infl.len() == body.len();
    // Cloth lies on a body without small chest detail.
    let relax = |values: &mut [V3]| {
        for _ in 0..250 {
            for &v in &t.chest_detail {
                let nb = &t.neighbours[v as usize];
                let sum = nb.iter().fold([0f32; 3], |a, &u| add(a, values[u as usize]));
                values[v as usize] = mul(sum, 1.0 / nb.len().max(1) as f32);
            }
        }
    };
    let mut under_cloth = body.to_vec();
    relax(&mut under_cloth);
    let mut normal = vertex_normals(&under_cloth, &t.tris);
    relax(&mut normal);
    for &v in &t.chest_detail {
        normal[v as usize] = norm(normal[v as usize]);
    }
    let ebody = EvalBody { pos: &under_cloth, normal };
    let mut clr = vec![0f32; body.len()];
    let mut hidden = vec![false; body.len()];
    let mut out = Dressed::default();
    let mut tubes: Vec<TubeRecord> = Vec::new();
    let mut lm: Option<Landmarks> = None;
    // Shoes go under trouser legs: they only make room for socks.
    let mut under: Vec<f32> = clr.clone();
    let mut order: Vec<usize> = (0..clothing.garments.len()).collect();
    order.sort_by_key(|&i| clothing.garments[i].layer());
    // A dress hangs over leggings and trousers of its layer, never tucked into them.
    for at in (0..order.len()).rev() {
        let g = &clothing.garments[order[at]];
        let legs = |i: usize| matches!(clothing.garments[i].kind, GarmentKind::Trousers | GarmentKind::Shorts | GarmentKind::Leggings) && clothing.garments[i].layer() == g.layer();
        if g.kind == GarmentKind::Dress {
            if let Some(last) = order.iter().rposition(|&i| legs(i)).filter(|&l| l > at) {
                order[at..=last].rotate_left(1);
            }
        }
    }
    let mut lift: f32 = 0.0;
    let mut crotch_covered = false;

    // A top under trousers is tucked in: it ends at the hips.
    let tucks = |g: &Garment| match g.kind {
        GarmentKind::Trousers | GarmentKind::Shorts | GarmentKind::Leggings => true,
        GarmentKind::Asset => match g.asset.as_deref().and_then(|a| a.split_once(':')) {
            Some(("builtin", id)) => pack.part(PartKind::Clothing, id).is_some_and(|p| p.hides.binary_search(&t.an.crotch_vertex).is_ok()),
            Some((_, id)) => custom(id).is_some_and(|f| f.hides.contains(&t.an.crotch_vertex)),
            None => false,
        },
        _ => false,
    };
    let last_tuck = order.iter().rposition(|&i| tucks(&clothing.garments[i]));

    for (place, gi) in order.into_iter().enumerate() {
        let g = &clothing.garments[gi];
        let tucked = !matches!(g.kind, GarmentKind::Skirt | GarmentKind::Dress) && last_tuck.is_some_and(|l| place < l);
        let layer = g.layer();
        let name_of = |default: &str| if g.name.trim().is_empty() { default.to_string() } else { g.name.trim().to_string() };
        if g.kind == GarmentKind::Asset {
            let Some(id) = g.asset.as_deref() else { continue };
            let f = g.fabric.resolve(GarmentKind::Asset);
            let tint = rgb01(g.fabric.color.unwrap_or(crate::color::Rgb::new(255, 255, 255)));
            if let Some(pid) = id.strip_prefix("builtin:") {
                let Some(part) = pack.part(PartKind::Clothing, pid) else {
                    out.missing.push(id.to_string());
                    continue;
                };
                let mut fitted = crate::parts::fit_part(part, body);
                let anchors = fit_anchors(part);
                push_fitted(&mut fitted, &anchors, &ebody, &t.neighbours, &mut clr, 0.002);
                let pr = &part.render;
                let mut normals = vec![0f32; pr.source_vertex.len() * 3];
                crate::parts::render_normals(part, &fitted, &mut normals);
                lift = lift.max(lift_for(&fitted, part.tags.iter().any(|t| t == "shoes")));
                if g.hide_body {
                    crotch_covered |= part.hides.binary_search(&t.an.crotch_vertex).is_ok();
                    for &v in &part.hides {
                        if let Some(h) = hidden.get_mut(v as usize) {
                            *h = true;
                        }
                    }
                }
                let skin = if rigged { pr.source_vertex.iter().map(|&v| blend(infl, &anchors[v as usize])).collect() } else { Vec::new() };
                let (roughness, sheen, metalness) = match g.fabric.material {
                    Some(_) => (f.roughness, f.sheen, f.metalness),
                    None => (g.fabric.roughness.unwrap_or(part.material.roughness), g.fabric.sheen.unwrap_or(0.3), 0.0),
                };
                out.garments.push(GarmentMesh {
                    name: name_of(&part.name),
                    layer,
                    positions: pr.source_vertex.iter().map(|&v| fitted[v as usize]).collect(),
                    normals: (0..pr.source_vertex.len()).map(|i| [normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]]).collect(),
                    uvs: pr.uvs.clone(),
                    indices: pr.indices.clone(),
                    skin,
                    sources: pr.source_vertex.iter().map(|&v| anchors[v as usize]).collect(),
                    look: GarmentLook {
                        key: format!("pack:{}", part.id),
                        maps: MapSource::Pack { color: part.material.texture.clone(), normal: part.material.normal_texture.clone() },
                        tint,
                        roughness,
                        sheen,
                        metalness,
                        cutout: part.material.alpha != crate::assets::AlphaMode::Opaque,
                        double_sided: true,
                    },
                });
            } else if let Some(uid) = id.strip_prefix("user:") {
                let Some(file) = custom(uid) else {
                    out.missing.push(id.to_string());
                    continue;
                };
                if file.check(body.len()).is_err() {
                    out.missing.push(id.to_string());
                    continue;
                }
                let mut pts: Vec<V3> = file.bind.iter().map(|b| garment::place(b, body, &ebody.normal)).collect();
                let anchors: Vec<[(u32, f32); 3]> = file.bind.iter().map(|b| [(b.v[0], b.w[0]), (b.v[1], b.w[1]), (b.v[2], b.w[2])]).collect();
                push_fitted(&mut pts, &anchors, &ebody, &t.neighbours, &mut clr, 0.002);
                let tris: Vec<[u32; 3]> = file.indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
                let normals = vertex_normals(&pts, &tris);
                lift = lift.max(lift_for(&pts, file.footwear));
                if g.hide_body {
                    crotch_covered |= file.hides.contains(&t.an.crotch_vertex);
                    for &v in &file.hides {
                        if let Some(h) = hidden.get_mut(v as usize) {
                            *h = true;
                        }
                    }
                }
                let skin = if rigged { anchors.iter().map(|a| blend(infl, a)).collect() } else { Vec::new() };
                let (look, _) = look_for(g, false);
                let maps = match &file.texture {
                    Some(tex) => MapSource::Picture(tex.clone()),
                    None if g.fabric.pattern == Pattern::Picture => g.fabric.picture.clone().map(MapSource::Picture).unwrap_or(MapSource::Plain),
                    None => MapSource::Plain,
                };
                let tint = if file.texture.is_some() { tint } else { rgb01(f.color) };
                out.garments.push(GarmentMesh {
                    name: name_of(&file.name),
                    layer,
                    positions: pts,
                    normals,
                    uvs: file.uvs.clone(),
                    indices: file.indices.clone(),
                    skin,
                    sources: anchors,
                    look: GarmentLook { key: format!("user:{uid}:{}", look.key), maps, tint, cutout: file.texture.is_some(), double_sided: true, ..look },
                });
            }
            continue;
        }

        // Designed garment.
        let d = g.design.resolve(g.kind);
        let ckey = format!("{:?}|{:?}", g.kind, d);
        let cut = {
            let mut cache = t.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() > 64 {
                cache.clear();
            }
            cache.entry(ckey).or_insert_with(|| Arc::new(Cut::new(t, g.kind, &d))).clone()
        };
        let (look, tile) = look_for(g, true);
        let mut pieces: Vec<Assembled> = Vec::new();
        let lm = lm.get_or_insert_with(|| Landmarks::new(model, t, body));
        let thick = (d.thickness_mm * 0.001).max(0.0003);
        let none = |_: u32| false;
        if g.hide_body && !cut.topo.tris.is_empty() {
            for &v in &cut.hides {
                hidden[v as usize] = true;
            }
        }
        // Always hidden when covered: the cloth is flatter than this skin.
        for &v in &cut.flat {
            hidden[v as usize] = true;
        }
        crotch_covered |= cut.covers_crotch;
        if matches!(g.kind, GarmentKind::Socks | GarmentKind::Shoes | GarmentKind::Boots) {
            let room = if g.kind == GarmentKind::Shoes { &under } else { &clr };
            for side in 0..2 {
                let Some(p) = footwear(t, &ebody, room, if rigged { infl } else { &[] }, lm, g.kind, &d, side) else { continue };
                lift = lift.max(lift_for(&p.outer, g.kind.is_footwear()));
                pieces.push(assemble(&p.topo, &p.outer, &p.inner, &vertex_normals(&p.outer, &p.topo.tris), &none, &p.skin, &[], tile));
            }
            for s in &cut.src {
                if s[0].1 >= 1.0 {
                    clr[s[0].0 as usize] += thick + GAP;
                }
            }
        } else if !cut.topo.tris.is_empty() {
            let before = if cut.weld.is_empty() { Vec::new() } else { clr.clone() };
            let (mut outer, mut inner) = place_cut(&cut, &ebody, &mut clr, &d, is_top(g.kind).then_some(&t.chest_front));
            let hem = drape_hem(t, &cut, &mut outer, &mut inner, thick, lm.scale);
            lift = lift.max(lift_for(&outer, false));
            let skin: Vec<Influences> = if rigged { cut.src.iter().map(|s| blend(infl, s)).collect() } else { Vec::new() };
            let mut normals = vertex_normals(&outer, &cut.topo.tris);
            let hanging = hem.as_ref().filter(|_| !tucked).and_then(|h| skirt(t, &ebody, &before, lm, &d, &tubes, h, &skin).map(|p| (h, p)));
            let mut welded = false;
            if let Some((hem, (p, record))) = hanging {
                // One smooth surface across the weld.
                let mut pn = vertex_normals(&p.outer, &p.topo.tris);
                let cols = p.outer.len() / record.y.len();
                let ring: Vec<(f32, V3)> = (0..cols).map(|k| (angle(hem.c, p.outer[k]), pn[k])).collect();
                let upper = normals.clone();
                for k in 0..cols {
                    let (a, b, f) = hem.find(ring[k].0);
                    let n = lerp(upper[hem.ring[a].1 as usize], upper[hem.ring[b].1 as usize], f);
                    pn[k] = norm(add(pn[k], n));
                }
                for h in &hem.ring {
                    let j = ring.partition_point(|x| x.0 <= h.0);
                    let (a, b) = (ring[(j + cols - 1) % cols], ring[j % cols]);
                    let f = ((h.0 - a.0).rem_euclid(TAU) / (b.0 - a.0).rem_euclid(TAU).max(1e-6)).clamp(0.0, 1.0);
                    normals[h.1 as usize] = norm(add(normals[h.1 as usize], lerp(a.1, b.1, f)));
                }
                pieces.push(assemble(&p.topo, &p.outer, &p.inner, &pn, &|v| (v as usize) < cols, &p.skin, &[], tile));
                tubes.push(record);
                welded = true;
            }
            if g.kind == GarmentKind::Cap {
                if let Some((bt, bo, bi, bs)) = brim(&cut, &outer, t.bones.head, rigged) {
                    pieces.push(assemble(&bt, &bo, &bi, &vertex_normals(&bo, &bt.tris), &none, &bs, &[], tile));
                }
            }
            if d.hood && matches!(g.kind, GarmentKind::Hoodie | GarmentKind::Jacket | GarmentKind::Coat | GarmentKind::Robe) {
                if let Some(p) = hood(t, &ebody, &vec![0.0; body.len()], lm, &d, rigged) {
                    pieces.push(assemble(&p.topo, &p.outer, &p.inner, &vertex_normals(&p.outer, &p.topo.tris), &none, &p.skin, &[], tile));
                }
            }
            pieces.push(assemble(&cut.topo, &outer, &inner, &normals, &|v| welded && cut.weld[v as usize], &skin, &cut.src, tile));
        }
        if layer == Layer::Underwear {
            under.clone_from(&clr);
        }
        if pieces.is_empty() {
            continue;
        }
        // One mesh per garment.
        let mut m = GarmentMesh { name: name_of(g.kind.label()), layer, positions: vec![], normals: vec![], uvs: vec![], indices: vec![], skin: vec![], sources: vec![], look: look.clone() };
        let any_sources = pieces.iter().any(|p| !p.5.is_empty());
        for (pos, nrm, uvs, idx, skin, src) in pieces {
            let base = m.positions.len() as u32;
            let count = pos.len();
            m.positions.extend(pos);
            m.normals.extend(nrm);
            m.uvs.extend(uvs);
            m.indices.extend(idx.into_iter().map(|i| i + base));
            if rigged {
                m.skin.extend(skin);
            }
            if any_sources {
                if src.is_empty() {
                    m.sources.extend(std::iter::repeat([(0, 0.0), (0, 0.0), (0, 0.0)]).take(count));
                } else {
                    m.sources.extend(src);
                }
            }
        }
        out.garments.push(m);
    }

    out.lift = lift.clamp(0.0, 0.5);
    if out.lift > 0.0 {
        for g in &mut out.garments {
            for p in &mut g.positions {
                p[1] += out.lift;
            }
        }
    }
    let head = t.head_candidates.iter().map(|&v| body[v as usize]);
    let (lo, hi) = head.fold(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), |(l, h), p| (std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k]))));
    if lo[0] < hi[0] {
        let lm = lm.get_or_insert_with(|| Landmarks::new(model, t, body));
        let (chin, brow) = (lm.map(t.an.chin) + out.lift, lm.map(t.an.brow) + out.lift);
        let mid = add(mul(add(lo, hi), 0.5), [0.0, out.lift, 0.0]);
        out.head_cover = HeadCover::new(&out.garments, [mid[0], (chin + hi[1] + out.lift) * 0.5, mid[2]], chin, brow);
    }
    if crotch_covered {
        for &v in &t.privates {
            hidden[v as usize] = true;
        }
    }
    if hidden.iter().any(|&h| h) {
        out.hidden = hidden;
    }
    out
}

/// Bind data for importing a garment around `body` (see [`garment::bind`]).
pub fn bind_body<'a>(model: &'a MorphModel, body: &'a [V3], normals: &'a [V3]) -> garment::BindBody<'a> {
    let t = model.clothing_template();
    let mask = model.body_mask();
    let ys = body.iter().zip(mask).filter(|(_, &m)| m).map(|(p, _)| p[1]);
    let (lo, hi) = ys.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), y| (l.min(y), h.max(y)));
    garment::BindBody { positions: body, normals, tris: &t.tris, neighbours: &t.neighbours, height: (hi - lo).max(0.001) }
}

/// Smooth base-vertex normals of a body (body triangles only).
pub fn body_normals(model: &MorphModel, body: &[V3]) -> Vec<V3> {
    vertex_normals(body, &model.clothing_template().tris)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_and_rays() {
        let h = hull(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.5, 0.5]]);
        assert_eq!(h.len(), 4);
        let r = ray_hull(&h, [0.5, 0.5], [1.0, 0.0]);
        assert!((r - 0.5).abs() < 1e-5);
    }

    #[test]
    fn topo_finds_boundaries_and_wraps_uvs() {
        // A ring of 4 quads around, open at top and bottom.
        let n = 4;
        let mut tris = Vec::new();
        for k in 0..n {
            let k2 = (k + 1) % n;
            let (a, b, c, d) = (k as u32, k2 as u32, (n + k2) as u32, (n + k) as u32);
            tris.push([a, c, b]);
            tris.push([a, d, c]);
        }
        let theta = |i: u32| -std::f32::consts::PI + std::f32::consts::TAU * (i as usize % n) as f32 / n as f32;
        let topo = Topo::build(2 * n, tris, |_| 0, |i, _| (theta(i), (i / n as u32) as f32, std::f32::consts::TAU));
        assert_eq!(topo.boundary.len(), 8);
        // The seam vertices are duplicated with u shifted by one period.
        assert!(topo.render_src.len() > 2 * n);
        let us: Vec<f32> = topo.render_uv.iter().map(|u| u[0]).collect();
        assert!(us.iter().any(|&u| u > 3.0));
    }
}
