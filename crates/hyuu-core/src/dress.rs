//! Builds the garments a character wears on its evaluated body.
//!
//! **Designed garments** are cut from the body's own surface: every body
//! vertex gets a coverage value from the garment's settings (sleeve length,
//! neckline, hem...), worked out once on the neutral template body from
//! landmarks and skin weights (smooth across joints, so edges come out
//! clean). Triangles are clipped where the value crosses zero, and the piece
//! is offset outward, smoothed for looser fits and given thickness. Because
//! the cut is made in the mesh's topology, it fits every body. Below the
//! hips, skirts and long hems become a tube built from the body's outline at
//! each height (a convex hull, like real cloth hanging over both legs).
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
/// Tube resolution around.
const TUBE_SEGMENTS: usize = 64;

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
}

impl Dressed {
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
    head_top: f32,
    knee: f32,
    /// Skirt tubes start here (just below the hip joints).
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
    an: Anchors,
    bones: Bones,
    /// Template heights of the landmarks used to map heights onto a body,
    /// and how to find them on a skeleton.
    tube_candidates: Vec<u32>,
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
        let head_top = body.iter().map(|&v| pos[v][1]).fold(f32::NEG_INFINITY, f32::max);
        let hip = (joint("thigh_l")[1] + joint("thigh_r")[1]) * 0.5;
        let crotch_d = std::array::from_fn(|s| polyline_param([lines_leg[s][0][0], crotch, lines_leg[s][0][2]], &lines_leg[s]));
        let an = Anchors {
            crotch,
            crotch_vertex: crotch_vertex as u32,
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
            head_top,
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
        let bones = Bones { pelvis: bone("pelvis"), thigh: [bone("thigh_l"), bone("thigh_r")], head: bone("head") };
        let tube_candidates = body
            .iter()
            .copied()
            .filter(|&v| w[v].arm[0] + w[v].arm[1] < 0.25 && w[v].head + w[v].neck < 0.3 && pos[v][1] < an.apex)
            .map(|v| v as u32)
            .collect();

        Template { pos, normal, tris, neighbours, w, arm_d, leg_d, chart, axes, an, bones, tube_candidates, cache: Mutex::new(HashMap::new()) }
    }

    /// Body triangles in base-mesh vertex ids.
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.tris
    }

    pub fn neighbours(&self) -> &[Vec<u32>] {
        &self.neighbours
    }

    /// (u, v, period) of a template point in a chart, metres.
    fn chart_uv(&self, chart: u8, p: V3) -> (f32, f32, f32) {
        let ax = &self.axes[chart as usize];
        if chart == TORSO || chart == HEAD {
            let (dx, dz) = (p[0] - ax.a[0], p[2] - ax.a[2]);
            let r = (dx * dx + dz * dz).sqrt().max(0.02);
            (dx.atan2(dz) * r, p[1], std::f32::consts::TAU * r)
        } else {
            let q = sub(p, ax.a);
            let rad = perp(q, ax.k);
            let r = len(rad).max(0.01);
            (dot(rad, ax.e1).atan2(dot(rad, ax.e0)) * r, -dot(q, ax.k), std::f32::consts::TAU * r)
        }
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

/// Turns a piece (outer and inner surfaces on its topology) into a closed,
/// render-ready mesh: outer shell, inner shell and rims along open edges.
fn assemble(topo: &Topo, outer: &[V3], inner: &[V3], skin: &[Influences], sources: &[[(u32, f32); 3]], tile: f32) -> (Vec<V3>, Vec<V3>, Vec<[f32; 2]>, Vec<u32>, Vec<Influences>, Vec<[(u32, f32); 3]>) {
    let shell_n = vertex_normals(outer, &topo.tris);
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
    for e in &topo.boundary {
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
    for e in &topo.boundary {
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
    /// Each piece vertex: point `lerp(a, b, t)` of base vertices.
    src: Vec<(u32, u32, f32)>,
    /// Extra looseness at `fit` (metres) and fixed extra offset (soles, flares, hood).
    ease: Vec<f32>,
    extra: Vec<f32>,
    /// Template frontness of the head (for cap brims).
    head_front: Vec<f32>,
    topo: Topo,
    hides: Vec<u32>,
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

fn field(t: &Template, kind: GarmentKind, d: &DesignValues, v: usize) -> Field {
    use GarmentKind::*;
    let p = t.pos[v];
    let w = t.w[v];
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
    let hem_surface = if tube { a.split - 0.012 } else { hem };
    let open = || {
        let g = d.open_front.clamp(0.0, 0.8) * 0.2;
        if g > 0.001 && p[2] > a.torso_cz { p[0].abs() - g * 0.5 } else { 1.0 }
    };
    let hood = || {
        let hn = w.head + w.neck;
        let behind = (a.head_z + 0.04) - p[2];
        let above = p[1] - (a.brow + 0.045);
        ((hn - 0.35) * K).min(behind.max(above))
    };
    let waist_y = a.hip + 0.03 + (a.apex - 0.09 - a.hip - 0.03) * d.waist.clamp(-0.5, 1.5);
    let waist_f = waist_y - p[1];
    let underwear = matches!(kind, Briefs | Swimsuit);
    let leg_end = |s: usize| -> f32 {
        let l = a.crotch_d[s] + d.length.clamp(-0.3, 1.0) * (a.ankle_d - a.crotch_d[s]) - if underwear { 0.05 } else { 0.0 };
        l - t.leg_d[s][v]
    };
    let leg = |s: usize| (not(w.leg[s]) + if underwear { 0.004 } else { 0.0 }).max(leg_end(s)).min(not(w.foot[s]) + 0.01);
    let head_front = smoothstep((p[2] - a.head_z) / hypot(p[0], p[2] - a.head_z), -0.2, 0.7);

    let mut f = match kind {
        TShirt | Shirt | TankTop | Sweater | Hoodie | Jacket | Coat | Robe | Dress => {
            let mut f = sleeve(0).min(sleeve(1)).min(neck_f()).min(p[1] - hem_surface).min(open());
            if d.hood && matches!(kind, Hoodie | Jacket | Coat | Robe) {
                f = f.max(hood().min(open()));
            }
            f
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
            let straps = if d.straps {
                (0.011 - (p[0].abs() - a.apex_x - 0.012).abs()).min(p[1] - (a.apex - 0.03)).min(not_arms).min((0.45 - w.neck - w.head) * K)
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
        if d.hood && matches!(kind, Hoodie | Jacket | Coat | Robe) {
            let up = smoothstep(p[1], a.brow, a.head_top);
            extra += hn * (0.028 + 0.02 * up);
            ease += hn * fit * 0.02;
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
                let f = field(t, kind, d, v);
                fv[v] = if f.f.abs() < 1e-7 { 1e-7 } else { f.f };
                ease[v] = f.ease;
                extra[v] = f.extra;
            }
        }
        let hides: Vec<u32> = (0..n)
            .filter(|&v| used[v] && fv[v] > HIDE_MARGIN && t.w[v].head + t.w[v].neck < 0.3)
            .map(|v| v as u32)
            .collect();

        // Clip the body triangles at f = 0.
        let mut src: Vec<(u32, u32, f32)> = Vec::new();
        let mut of_vertex = vec![u32::MAX; n];
        let mut of_edge: HashMap<(u32, u32), u32> = HashMap::new();
        let mut tris = Vec::new();
        let mut vid = |v: u32, src: &mut Vec<(u32, u32, f32)>| -> u32 {
            if of_vertex[v as usize] == u32::MAX {
                of_vertex[v as usize] = src.len() as u32;
                src.push((v, v, 0.0));
            }
            of_vertex[v as usize]
        };
        let mut eid = |inside: u32, outside: u32, src: &mut Vec<(u32, u32, f32)>| -> u32 {
            let key = (inside.min(outside), inside.max(outside));
            *of_edge.entry(key).or_insert_with(|| {
                let (fa, fb) = (fv[inside as usize], fv[outside as usize]);
                let tt = (fa / (fa - fb)).clamp(0.0, 1.0);
                src.push((inside, outside, tt));
                (src.len() - 1) as u32
            })
        };
        for tri in &t.tris {
            let inside = tri.map(|v| fv[v as usize] > 0.0);
            let count = inside.iter().filter(|&&x| x).count();
            match count {
                3 => {
                    let ids = tri.map(|v| vid(v, &mut src));
                    tris.push(ids);
                }
                0 => {}
                1 => {
                    let k = inside.iter().position(|&x| x).unwrap();
                    let (a, b, c) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
                    let ia = vid(a, &mut src);
                    let ab = eid(a, b, &mut src);
                    let ac = eid(a, c, &mut src);
                    tris.push([ia, ab, ac]);
                }
                _ => {
                    let k = inside.iter().position(|&x| !x).unwrap();
                    let (c, a, b) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
                    let ia = vid(a, &mut src);
                    let ib = vid(b, &mut src);
                    let bc = eid(b, c, &mut src);
                    let ca = eid(a, c, &mut src);
                    tris.push([ia, ib, bc]);
                    tris.push([ia, bc, ca]);
                }
            }
        }
        let tpl = |i: u32| -> V3 {
            let (a, b, tt) = src[i as usize];
            lerp(t.pos[a as usize], t.pos[b as usize], tt)
        };
        let lerp1 = |arr: &[f32], i: usize| {
            let (a, b, tt) = src[i];
            arr[a as usize] + (arr[b as usize] - arr[a as usize]) * tt
        };
        let cut_ease: Vec<f32> = (0..src.len()).map(|i| lerp1(&ease, i)).collect();
        let cut_extra: Vec<f32> = (0..src.len()).map(|i| lerp1(&extra, i)).collect();
        let head_front: Vec<f32> = (0..src.len())
            .map(|i| {
                let p = tpl(i as u32);
                let dz = p[2] - t.an.head_z;
                dz / (p[0] * p[0] + dz * dz).sqrt().max(1e-4)
            })
            .collect();
        let topo = Topo::build(src.len(), tris, |i| t.chart[src[i as usize].0 as usize], |i, chart| t.chart_uv(chart, tpl(i)));
        let smooth = (2.0 + d.fit.max(0.0) * 10.0).round().clamp(1.0, 30.0) as u32;
        Cut { src, ease: cut_ease, extra: cut_extra, head_front, topo, hides, smooth }
    }
}

// ------------------------------------------------------------------ evaluation

struct EvalBody<'a> {
    pos: &'a [V3],
    normal: Vec<V3>,
}

/// Outer and inner surfaces of a cut on a body.
fn place_cut(cut: &Cut, body: &EvalBody, clr: &mut [f32], d: &DesignValues) -> (Vec<V3>, Vec<V3>) {
    let n = cut.src.len();
    let thick = (d.thickness_mm * 0.001).max(0.0003);
    let fit = d.fit.max(0.0);
    let mut base = Vec::with_capacity(n);
    let mut dir = Vec::with_capacity(n);
    let mut min_off = Vec::with_capacity(n);
    let mut outer = Vec::with_capacity(n);
    for (i, &(a, b, tt)) in cut.src.iter().enumerate() {
        let p = lerp(body.pos[a as usize], body.pos[b as usize], tt);
        let nn = norm(lerp(body.normal[a as usize], body.normal[b as usize], tt));
        let c = clr[a as usize].max(clr[b as usize]);
        let m = c + GAP + cut.extra[i];
        base.push(p);
        dir.push(nn);
        min_off.push(m);
        outer.push(add(p, mul(nn, m + cut.ease[i] * if fit > 0.0 { 1.0 } else { 0.0 })));
    }
    let topo = &cut.topo;
    let mut next = outer.clone();
    for _ in 0..cut.smooth {
        for i in 0..n {
            let nb = &topo.neighbours[i];
            let (sum, cnt) = nb.iter().filter(|&&j| !topo.on_boundary[i] || topo.on_boundary[j as usize]).fold(([0f32; 3], 0usize), |(s, c), &j| (add(s, outer[j as usize]), c + 1));
            next[i] = if cnt > 0 { lerp(outer[i], mul(sum, 1.0 / cnt as f32), 0.5) } else { outer[i] };
            let off = dot(sub(next[i], base[i]), dir[i]);
            let want = min_off[i] + cut.ease[i] * 0.35;
            if off < want {
                next[i] = add(next[i], mul(dir[i], want - off));
            }
        }
        std::mem::swap(&mut outer, &mut next);
    }
    let mut inner = Vec::with_capacity(n);
    for i in 0..n {
        let off = dot(sub(outer[i], base[i]), dir[i]).max(min_off[i]);
        let (a, b, _) = cut.src[i];
        let c = clr[a as usize].max(clr[b as usize]);
        inner.push(add(base[i], mul(dir[i], (off - thick).max(c + 0.0005))));
    }
    for i in 0..n {
        let off = dot(sub(outer[i], base[i]), dir[i]).max(0.0) + thick;
        let (a, b, tt) = cut.src[i];
        if tt < 0.5 {
            clr[a as usize] = clr[a as usize].max(off);
        }
        if tt > 0.0 {
            clr[b as usize] = clr[b as usize].max(off * tt);
        }
    }
    (outer, inner)
}

/// A finished skirt tube, for layering later tubes over it.
struct TubeRecord {
    y: Vec<f32>,
    c: Vec<[f32; 2]>,
    rad: Vec<Vec<f32>>,
    thick: f32,
}

impl TubeRecord {
    /// Distance from `c` along direction `dir` (x, z) to this tube's surface at height `y`.
    fn reach(&self, y: f32, c: [f32; 2], dir: [f32; 2], k: usize) -> Option<f32> {
        let top = self.y[0];
        let bottom = *self.y.last()?;
        if y > top || y < bottom {
            return None;
        }
        let i = self.y.iter().position(|&yy| yy <= y).unwrap_or(self.y.len() - 1);
        let p = [self.c[i][0] + dir[0] * self.rad[i][k], self.c[i][1] + dir[1] * self.rad[i][k]];
        Some((p[0] - c[0]) * dir[0] + (p[1] - c[1]) * dir[1])
    }
}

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

/// Maps template heights onto a body through skeleton landmarks.
struct HeightMap {
    pairs: Vec<(f32, f32)>,
}

impl HeightMap {
    fn new(model: &MorphModel, t: &Template, body: &[V3]) -> HeightMap {
        let pack = model.pack();
        let sk_t = ue_skeleton(pack, &t.pos);
        let sk_b = ue_skeleton(pack, body);
        let y = |sk: &crate::rig::Skeleton, names: &[&str]| -> Option<f32> {
            let v: Vec<f32> = names.iter().filter_map(|n| sk.index(n).map(|i| sk.bones[i].head[1])).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
        };
        let mut pairs = Vec::new();
        for names in [&["foot_l", "foot_r"][..], &["calf_l", "calf_r"], &["thigh_l", "thigh_r"], &["spine_03"], &["spine_05"], &["neck_01"]] {
            if let (Some(a), Some(b)) = (y(&sk_t, names), y(&sk_b, names)) {
                pairs.push((a, b));
            }
        }
        let cv = t.an.crotch_vertex as usize;
        if cv < body.len() {
            pairs.push((t.pos[cv][1], body[cv][1]));
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        pairs.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-4);
        HeightMap { pairs }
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

struct Tube {
    topo: Topo,
    outer: Vec<V3>,
    inner: Vec<V3>,
    skin: Vec<Influences>,
    record: TubeRecord,
}

#[allow(clippy::too_many_arguments)]
fn build_tube(t: &Template, body: &EvalBody, clr: &[f32], hm: &HeightMap, kind: GarmentKind, d: &DesignValues, prev: &[TubeRecord], rigged: bool) -> Option<Tube> {
    let y0 = hm.map(t.an.split);
    let y1 = hm.map(t.hem_y(d.length)).max(0.01);
    if y0 - y1 < 0.02 {
        return None;
    }
    let rings = (((y0 - y1) / 0.015).ceil() as usize).max(2) + 1;
    let n = TUBE_SEGMENTS;
    let thick = (d.thickness_mm * 0.001).max(0.0003);
    // Candidate points sorted by height on this body.
    let mut cand: Vec<(f32, [f32; 2])> = t
        .tube_candidates
        .iter()
        .map(|&v| {
            let v = v as usize;
            let p = add(body.pos[v], mul(body.normal[v], clr[v] + GAP));
            (p[1], [p[0], p[2]])
        })
        .collect();
    cand.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ys: Vec<f32> = (0..rings).map(|r| y0 + (y1 - y0) * r as f32 / (rings - 1) as f32).collect();
    let slab = ((y0 - y1) / (rings - 1) as f32 * 0.6).max(0.012);
    let mut hulls: Vec<Vec<[f32; 2]>> = Vec::with_capacity(rings);
    for &y in &ys {
        let lo = cand.partition_point(|c| c.0 < y - slab);
        let hi = cand.partition_point(|c| c.0 <= y + slab);
        let h = hull(cand[lo..hi].iter().map(|c| c.1).collect());
        if h.len() >= 3 {
            hulls.push(h);
        } else if let Some(last) = hulls.last().cloned() {
            hulls.push(last);
        } else {
            return None;
        }
    }
    let mut centers: Vec<[f32; 2]> = hulls.iter().map(|h| {
        let s = h.iter().fold([0f32; 2], |a, p| [a[0] + p[0], a[1] + p[1]]);
        [s[0] / h.len() as f32, s[1] / h.len() as f32]
    }).collect();
    for _ in 0..3 {
        let c = centers.clone();
        for r in 0..rings {
            let (a, b) = (c[r.saturating_sub(1)], c[(r + 1).min(rings - 1)]);
            centers[r] = [(a[0] + 2.0 * c[r][0] + b[0]) * 0.25, (a[1] + 2.0 * c[r][1] + b[1]) * 0.25];
        }
    }
    let theta = |k: usize| -std::f32::consts::PI + std::f32::consts::TAU * k as f32 / n as f32;
    let dirs: Vec<[f32; 2]> = (0..n).map(|k| [theta(k).sin(), theta(k).cos()]).collect();
    let hang = (d.fit.max(0.0) * 1.6).clamp(0.0, 1.0);
    let ease = d.fit.max(0.0) * 0.02 + GAP + thick;
    let mut maxr = vec![0f32; n];
    let mut rad: Vec<Vec<f32>> = Vec::with_capacity(rings);
    for r in 0..rings {
        let s = r as f32 / (rings - 1) as f32;
        let mut row = Vec::with_capacity(n);
        for k in 0..n {
            let rh = ray_hull(&hulls[r], centers[r], dirs[k]);
            maxr[k] = maxr[k].max(rh);
            let mut v = rh + (maxr[k] - rh) * hang + ease + d.flare.max(0.0) * 0.45 * (y0 - ys[r]) * s;
            for p in prev {
                if let Some(reach) = p.reach(ys[r], centers[r], dirs[k], k) {
                    v = v.max(reach + p.thick + GAP + thick);
                }
            }
            row.push(v);
        }
        // Smooth around the ring a little.
        let c = row.clone();
        for k in 0..n {
            row[k] = (c[(k + n - 1) % n] + 2.0 * c[k] + c[(k + 1) % n]) * 0.25;
            row[k] = row[k].max(c[k] * 0.98);
        }
        rad.push(row);
    }
    let mut outer = Vec::with_capacity(rings * n);
    let mut inner = Vec::with_capacity(rings * n);
    let mut uv = Vec::with_capacity(rings * n);
    let mut skin = Vec::new();
    let b = &t.bones;
    let knee_y = hm.map(t.an.knee);
    for r in 0..rings {
        let mean = rad[r].iter().sum::<f32>() / n as f32;
        for k in 0..n {
            let (dx, dz) = (dirs[k][0], dirs[k][1]);
            let c = centers[r];
            let ro = rad[r][k];
            outer.push([c[0] + dx * ro, ys[r], c[1] + dz * ro]);
            inner.push([c[0] + dx * (ro - thick), ys[r], c[1] + dz * (ro - thick)]);
            uv.push((theta(k) * mean, ys[r], std::f32::consts::TAU * mean));
            if rigged {
                let s = smoothstep((y0 - ys[r]) / (y0 - knee_y).max(0.05), 0.0, 1.0);
                let a = (0.5 + dx * ro / 0.25).clamp(0.0, 1.0);
                let mut acc = vec![(b.pelvis, 1.0 - s), (b.thigh[0], s * a), (b.thigh[1], s * (1.0 - a))];
                skin.push(top4(&mut acc));
            }
        }
    }
    // Quads, leaving out a side slit and an open front.
    let slit_y = y1 + d.slit.clamp(0.0, 1.0) * (y0 - y1);
    let open = d.open_front.clamp(0.0, 0.8) * 0.2;
    let mut tris = Vec::new();
    for r in 0..rings - 1 {
        let ymid = (ys[r] + ys[r + 1]) * 0.5;
        for k in 0..n {
            let k2 = (k + 1) % n;
            let th = theta(k) + std::f32::consts::PI / n as f32;
            if d.slit > 0.0 && ymid < slit_y && (th - std::f32::consts::FRAC_PI_2).abs() < std::f32::consts::TAU / n as f32 {
                continue;
            }
            if open > 0.001 && matches!(kind, GarmentKind::Coat | GarmentKind::Robe | GarmentKind::Jacket) {
                let x = th.sin() * rad[r][k];
                if th.abs() < std::f32::consts::FRAC_PI_2 && x.abs() < open * 0.5 {
                    continue;
                }
            }
            let (a, bb, c, dd) = ((r * n + k) as u32, (r * n + k2) as u32, ((r + 1) * n + k2) as u32, ((r + 1) * n + k) as u32);
            tris.push([a, c, bb]);
            tris.push([a, dd, c]);
        }
    }
    let topo = Topo::build(rings * n, tris, |_| 0, |i, _| uv[i as usize]);
    let record = TubeRecord { y: ys, c: centers, rad, thick };
    Some(Tube { topo, outer, inner, skin, record })
}

/// A cap's brim: a thin peak out from the front of the cap's edge.
fn brim(cut: &Cut, outer: &[V3], head_bone: u16, rigged: bool) -> Option<(Topo, Vec<V3>, Vec<V3>, Vec<Influences>)> {
    let front: Vec<[u32; 2]> = cut.topo.boundary.iter().copied().filter(|e| cut.head_front[e[0] as usize] > 0.15 && cut.head_front[e[1] as usize] > 0.15).collect();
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
                let wdt = 0.07 * smoothstep(cut.head_front[v as usize], 0.15, 0.6);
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
    let look = GarmentLook { key, tint: [1.0; 3], roughness: f.roughness, sheen: f.sheen, metalness: f.metalness, maps: if tile_key { MapSource::Fabric(f) } else { MapSource::Plain } };
    (look, tile)
}

fn rgb01(c: crate::color::Rgb) -> [f32; 3] {
    c.0.map(|x| x as f32 / 255.0)
}

/// Fitted (modelled) garment: positions pushed outside earlier layers.
fn push_fitted(points: &mut [V3], anchors: &[[(u32, f32); 3]], body: &EvalBody, clr: &mut [f32], thick: f32) {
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
                clr[v as usize] = clr[v as usize].max(off);
            }
        }
    }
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
    let clothing = &spec.clothing;
    if clothing.garments.is_empty() {
        return Dressed::default();
    }
    let t = model.clothing_template();
    let pack = model.pack();
    let infl = model.influences();
    let rigged = infl.len() == body.len();
    let ebody = EvalBody { pos: body, normal: vertex_normals(body, &t.tris) };
    let mut clr = vec![0f32; body.len()];
    let mut hidden = vec![false; body.len()];
    let mut out = Dressed::default();
    let mut tubes: Vec<TubeRecord> = Vec::new();
    let mut hm: Option<HeightMap> = None;
    let mut order: Vec<usize> = (0..clothing.garments.len()).collect();
    order.sort_by_key(|&i| clothing.garments[i].layer());
    let mut lift: f32 = 0.0;

    for gi in order {
        let g = &clothing.garments[gi];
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
                push_fitted(&mut fitted, &anchors, &ebody, &mut clr, 0.002);
                let pr = &part.render;
                let mut normals = vec![0f32; pr.source_vertex.len() * 3];
                crate::parts::render_normals(part, &fitted, &mut normals);
                let footwear = part.tags.iter().any(|t| t == "shoes");
                if footwear {
                    let min_y = fitted.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                    lift = lift.max(-min_y);
                }
                if g.hide_body {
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
                push_fitted(&mut pts, &anchors, &ebody, &mut clr, 0.002);
                let tris: Vec<[u32; 3]> = file.indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
                let normals = vertex_normals(&pts, &tris);
                if file.footwear {
                    let min_y = pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                    lift = lift.max(-min_y);
                }
                if g.hide_body {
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
                    look: GarmentLook { key: format!("user:{uid}:{}", look.key), maps, tint, ..look },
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
        let mut pieces: Vec<(Vec<V3>, Vec<V3>, Vec<[f32; 2]>, Vec<u32>, Vec<Influences>, Vec<[(u32, f32); 3]>)> = Vec::new();
        let mut min_y = f32::INFINITY;
        if !cut.topo.tris.is_empty() {
            let (outer, inner) = place_cut(&cut, &ebody, &mut clr, &d);
            min_y = min_y.min(outer.iter().chain(&inner).map(|p| p[1]).fold(f32::INFINITY, f32::min));
            let skin: Vec<Influences> = if rigged {
                cut.src.iter().map(|&(a, b, tt)| blend(infl, &[(a, 1.0 - tt), (b, tt)])).collect()
            } else {
                Vec::new()
            };
            let sources: Vec<[(u32, f32); 3]> = cut.src.iter().map(|&(a, b, tt)| [(a, 1.0 - tt), (b, tt), (a, 0.0)]).collect();
            if g.kind == GarmentKind::Cap {
                if let Some((bt, bo, bi, bs)) = brim(&cut, &outer, t.bones.head, rigged) {
                    pieces.push(assemble(&bt, &bo, &bi, &bs, &[], tile));
                }
            }
            pieces.push(assemble(&cut.topo, &outer, &inner, &skin, &sources, tile));
            if g.hide_body {
                for &v in &cut.hides {
                    hidden[v as usize] = true;
                }
            }
        }
        if has_tube(g.kind) && t.hem_y(d.length) < t.an.split {
            let map = hm.get_or_insert_with(|| HeightMap::new(model, t, body));
            if let Some(tube) = build_tube(t, &ebody, &clr, map, g.kind, &d, &tubes, rigged) {
                pieces.push(assemble(&tube.topo, &tube.outer, &tube.inner, &tube.skin, &[], tile));
                tubes.push(tube.record);
            }
        }
        if g.kind.is_footwear() && min_y.is_finite() {
            lift = lift.max(-min_y);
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
    garment::BindBody { positions: body, normals, tris: &t.tris, neighbours: &t.neighbours, height: (hi - lo).max(0.1) }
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
