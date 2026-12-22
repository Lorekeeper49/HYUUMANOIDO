//! Fitting: the character is posed to the joints found in the picture, its
//! silhouette is drawn, and its values are adjusted until both line up. No
//! learning is involved, so it works just as well from joints and an outline
//! set by hand.
//!
//! The search is a small evolution strategy (it needs no derivatives) around
//! what was read, and it pays for moving away from that.

use hyuu_core::morph::MorphModel;
use hyuu_core::random::Rng;
use hyuu_core::rig::V3;
use hyuu_core::{CharacterSpec, ValidatedSpec};
use hyuu_export::pose::posed_skeleton;
use hyuu_export::scene::GarmentLookup;
use serde::{Deserialize, Serialize};

use crate::labels::{keypoint, set_design, worn, Number, Part, Slot, NUMBERS};
use crate::picture::{joints, Camera, Figure};
use crate::posing::Pose;
use crate::reading::{Estimate, Reading};

/// Side of the grid silhouettes are compared on.
const GRID: usize = 96;

/// Where the character stands in one picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    /// Frames the square of the reading's mask.
    pub camera: Camera,
    pub pose: Pose,
    /// How much of the figure and the model overlap, 0..1.
    pub overlap: f32,
}

/// A value the fit may change.
#[derive(Debug, Clone, PartialEq)]
pub struct Knob {
    pub what: What,
    /// What it starts from and how far off that may be, in the option's units.
    pub start: Estimate,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    /// One of [`NUMBERS`].
    Number(usize),
    /// A value of the procedural generator.
    Procedural(&'static str),
}

/// Values worth fitting: the ones a silhouette shows.
pub const BODY: &[&str] = &[
    "global.body_fat",
    "global.muscle",
    "proportions.head_size",
    "proportions.torso_length",
    "proportions.arm_length",
    "proportions.leg_length",
    "frame.neck_length",
    "frame.shoulder_width",
    "frame.hip_width",
    "region.torso.width",
    "region.abdomen.belly",
    "cloth.top.length",
    "cloth.top.fit",
    "cloth.over.length",
    "cloth.bottom.length",
    "cloth.bottom.fit",
    "cloth.one_piece.length",
    "cloth.one_piece.flare",
];

/// Procedural values that reach past what the morphs can do.
pub const PROCEDURAL: &[&str] = &["head_size", "neck_length", "torso_length", "chest_size", "waist_size", "hip_size", "upper_arm_length", "forearm_length", "upper_arm_thickness", "thigh_length", "shin_length", "thigh_thickness", "shin_thickness", "hand_size", "foot_size"];

impl What {
    pub fn set(self, s: &mut CharacterSpec, v: f32) {
        match self {
            What::Number(i) => {
                let n: &Number = &NUMBERS[i];
                let v = if n.lo < 0.0 { v.clamp(-2.5, 2.5) } else { v.clamp(0.0, n.hi * 1.2) };
                if let Some((slot, key)) = n.key.strip_prefix("cloth.").and_then(|r| r.split_once('.')) {
                    let slot = Slot::ALL.into_iter().find(|s| s.key() == slot);
                    let kind = slot.and_then(|slot| worn(s, slot)).map(|g| g.kind);
                    if let Some(g) = kind.and_then(|k| s.clothing.garments.iter_mut().rev().find(|g| g.kind == k)) {
                        set_design(&mut g.design, key, v.clamp(0.0, 1.0));
                    }
                } else {
                    n.set(s, (v * 100.0).round() / 100.0);
                }
            }
            What::Procedural(name) => {
                let p = &mut s.procedural;
                let v = (v.clamp(-2.5, 2.5) * 100.0).round() / 100.0;
                *match name {
                    "head_size" => &mut p.head_size,
                    "neck_length" => &mut p.neck_length,
                    "torso_length" => &mut p.torso_length,
                    "chest_size" => &mut p.chest_size,
                    "waist_size" => &mut p.waist_size,
                    "hip_size" => &mut p.hip_size,
                    "upper_arm_length" => &mut p.upper_arm_length,
                    "forearm_length" => &mut p.forearm_length,
                    "upper_arm_thickness" => &mut p.upper_arm_thickness,
                    "thigh_length" => &mut p.thigh_length,
                    "shin_length" => &mut p.shin_length,
                    "thigh_thickness" => &mut p.thigh_thickness,
                    "shin_thickness" => &mut p.shin_thickness,
                    "hand_size" => &mut p.hand_size,
                    "foot_size" => &mut p.foot_size,
                    _ => return,
                } = v;
            }
        }
    }
}

// ------------------------------------------------------------------ placing

fn sub2(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn length(v: &[f32]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt()
}

/// A camera's axes turned back into the character's.
fn unturn(cam: &Camera, v: V3) -> V3 {
    // The turn is a rotation, so its rows are its inverse's columns.
    let rows = [cam.turn([1.0, 0.0, 0.0]), cam.turn([0.0, 1.0, 0.0]), cam.turn([0.0, 0.0, 1.0])];
    std::array::from_fn(|k| (0..3).map(|i| rows[k][i] * v[i]).sum())
}

/// Poses the figure's skeleton to the joints of a reading, seen from `yaw`
/// and `pitch`, and finds the camera that puts it there.
pub fn place(figure: &Figure, r: &Reading, yaw: f32, pitch: f32) -> (Camera, Pose) {
    let sk = figure.skeleton();
    let rest = joints(sk);
    let at = |n: &str| keypoint(n);
    let tall = rest[at("head_top")][1].max(0.2);
    let tan_half = 0.12;
    let mut cam = Camera { yaw, pitch, roll: 0.0, target: [0.0, tall * 0.5, 0.0], distance: tall * 0.55 / tan_half, tan_half, center: [0.0; 2], zoom: 1.0 };
    let a = r.mask.area;
    // Joints in the units of `Camera::project`, and how much each one counts.
    let want: Vec<[f32; 2]> = r.points.iter().map(|p| [(p.x - a.x) / a.w * 2.0 - 1.0, 1.0 - (p.y - a.y) / a.h * 2.0]).collect();
    let trust: Vec<f32> = r.points.iter().map(|p| if p.seen < 0.35 { 0.0 } else { p.seen / ((p.spread / a.w).powi(2) + 1e-4) }).collect();
    let seen = |n: &str| trust[at(n)] > 0.0;
    // Metres per unit of the picture before zooming, near the target.
    let per = cam.distance * cam.tan_half;

    let mut pose = Pose::default();
    let viewer = unturn(&cam, [0.0, 0.0, 1.0]);
    // Turns within the picture so that the direction between two joints fits.
    let twist = |now: &[V3], cam: &Camera, from: &str, to: &str| -> f32 {
        if !seen(from) || !seen(to) {
            return 0.0;
        }
        let (p, q) = (cam.turn(now[at(from)]), cam.turn(now[at(to)]));
        let (w, h) = (sub2(want[at(to)], want[at(from)]), [q[0] - p[0], q[1] - p[1]]);
        if length(&w) < 0.02 || length(&h) < 0.02 * tall {
            return 0.0;
        }
        (w[1].atan2(w[0]) - h[1].atan2(h[0]) + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
    };
    let now = |pose: &Pose| joints(&posed_skeleton(sk, &pose.transforms(sk)));
    let lean = twist(&rest, &cam, "pelvis", "neck");
    pose.turn.push(("pelvis".into(), viewer, lean));
    let tilt = twist(&now(&pose), &cam, "neck", "head_top").clamp(-0.9, 0.9);
    pose.turn.push(("neck_01".into(), viewer, tilt));

    const TRUNK: [&str; 9] = ["pelvis", "chest", "neck", "head_top", "chin", "shoulder_l", "shoulder_r", "hip_l", "hip_r"];
    let frame = |cam: &mut Camera, now: &[V3], only: &dyn Fn(usize) -> bool| {
        let base = Camera { center: [0.0; 2], zoom: 1.0, ..*cam };
        let pts: Vec<([f32; 2], [f32; 2], f32)> = (0..now.len())
            .filter(|i| trust[*i] > 0.0 && only(*i))
            .map(|i| {
                let q = base.project(now[i]);
                ([q[0], q[1]], want[i], trust[i])
            })
            .collect();
        let total: f32 = pts.iter().map(|p| p.2).sum();
        if pts.len() < 2 || total <= 0.0 {
            return false;
        }
        let mean = |f: &dyn Fn(&([f32; 2], [f32; 2], f32)) -> [f32; 2]| -> [f32; 2] { std::array::from_fn(|k| pts.iter().map(|p| f(p)[k] * p.2).sum::<f32>() / total) };
        let (mq, mw) = (mean(&|p| p.0), mean(&|p| p.1));
        let (mut top, mut below) = (0.0, 1e-9);
        for (q, w, k) in &pts {
            let (a, b) = (sub2(*q, mq), sub2(*w, mw));
            top += k * (a[0] * b[0] + a[1] * b[1]);
            below += k * (a[0] * a[0] + a[1] * a[1]);
        }
        cam.zoom = (top / below).clamp(0.02, 200.0);
        cam.center = std::array::from_fn(|k| mq[k] - mw[k] / cam.zoom);
        true
    };
    let trunk: Vec<usize> = TRUNK.iter().map(|n| at(n)).collect();
    if !frame(&mut cam, &now(&pose), &|i| trunk.contains(&i)) {
        frame(&mut cam, &now(&pose), &|_| true);
    }

    // The eyes sit in front of the head's axis: how far to the side of it they
    // are in the picture tells where the head looks.
    if ["neck", "head_top", "eye_l", "eye_r"].iter().all(|n| seen(n)) && yaw.abs() < 70.0 {
        let p = now(&pose);
        let (n, t) = (p[at("neck")], p[at("head_top")]);
        let eyes: V3 = std::array::from_fn(|k| (p[at("eye_l")][k] + p[at("eye_r")][k]) / 2.0);
        let axis: V3 = std::array::from_fn(|k| t[k] - n[k]);
        let along = (0..3).map(|k| (eyes[k] - n[k]) * axis[k]).sum::<f32>() / length(&axis).powi(2).max(1e-9);
        let out = length(&std::array::from_fn::<f32, 3, _>(|k| eyes[k] - n[k] - axis[k] * along));
        let (wn, wt) = (want[at("neck")], want[at("head_top")]);
        let we = [(want[at("eye_l")][0] + want[at("eye_r")][0]) / 2.0, (want[at("eye_l")][1] + want[at("eye_r")][1]) / 2.0];
        let (d, e) = (sub2(wt, wn), sub2(we, wn));
        // To the right of the way up.
        let aside = (e[0] * d[1] - e[1] * d[0]) / length(&d).max(1e-6) / cam.zoom * per;
        if out > 0.01 * tall {
            let look = ((aside / out).clamp(-0.98, 0.98).asin() + yaw.to_radians()).clamp(-1.3, 1.3);
            let l = length(&axis).max(1e-6);
            pose.turn.push(("head".into(), axis.map(|v| v / l), look));
        }
    }

    let front = if cam.turn([0.0, 0.0, 1.0])[2] < 0.0 { -1.0 } else { 1.0 };
    let bone = |n: &str| sk.index(n).map(|i| &sk.bones[i]);
    for round in 0..3 {
        pose.aim.clear();
        let base = now(&pose);
        for s in ["l", "r"] {
            // Limb: where it starts, then each bone, the joint it leads to,
            // and whether it bends forwards (elbows, hips) or backwards (knees).
            for (start, chain) in [
                (format!("shoulder_{s}"), [("upperarm", "elbow", 1.0), ("lowerarm", "wrist", 1.0), ("hand", "knuckles", 1.0)]),
                (format!("hip_{s}"), [("thigh", "knee", 1.0), ("calf", "ankle", -1.0), ("foot", "toes", 1.0)]),
            ] {
                let mut p = cam.turn(std::array::from_fn(|k| base[at(&start)][k] - cam.target[k]));
                for (name, to, bends) in chain {
                    let goal = format!("{to}_{s}");
                    let Some(b) = bone(&format!("{name}_{s}")) else { break };
                    if !seen(&goal) {
                        break;
                    }
                    // The bone's length up to that joint.
                    let l = length(&std::array::from_fn::<f32, 3, _>(|k| rest[at(&goal)][k] - b.head[k])).max(1e-3);
                    let g = want[at(&goal)];
                    let v = [(g[0] / cam.zoom + cam.center[0]) * per - p[0], (g[1] / cam.zoom + cam.center[1]) * per - p[1]];
                    let flat = length(&v);
                    // A little shorter than the bone still counts as flat to the picture.
                    let depth = ((0.965 * l).powi(2) - flat * flat).max(0.0).sqrt() * bends * front;
                    let d = [v[0], v[1], depth];
                    let k = l / length(&d).max(1e-6);
                    pose.aim.push((format!("{name}_{s}"), unturn(&cam, d)));
                    p = std::array::from_fn(|i| p[i] + d[i] * k);
                }
            }
        }
        if round < 2 {
            frame(&mut cam, &now(&pose), &|_| true);
        }
    }
    (cam, pose)
}

// ------------------------------------------------------------------ comparing

/// 0 background, 1 skin, 2 hair, 3 clothes, 4 fantasy parts.
fn class(p: u8) -> u8 {
    const SKIN: u8 = Part::Skin as u8;
    const HAIR: u8 = Part::Hair as u8;
    const BEARD: u8 = Part::Beard as u8;
    const EYES: u8 = Part::Eyes as u8;
    const FANTASY: u8 = Part::Fantasy as u8;
    match p {
        0 => 0,
        SKIN | EYES => 1,
        HAIR | BEARD => 2,
        FANTASY => 4,
        _ => 3,
    }
}

/// What each cell of the mask's square shows, drawn coarsely.
fn silhouette(figure: &Figure, cam: &Camera) -> Vec<u8> {
    let mut out = vec![0u8; GRID * GRID];
    let mut depth = vec![f32::MAX; GRID * GRID];
    let half = GRID as f32 / 2.0;
    for (part, m) in figure.meshes() {
        let c = class(part as u8);
        let p: Vec<V3> = m.positions.iter().map(|p| cam.project(*p)).map(|q| [half + q[0] * half, half - q[1] * half, q[2]]).collect();
        for t in m.indices.chunks_exact(3) {
            let [a, b, c3] = [p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]];
            let area = (b[0] - a[0]) * (c3[1] - a[1]) - (b[1] - a[1]) * (c3[0] - a[0]);
            if area.abs() < 1e-9 {
                continue;
            }
            let lo = |k: usize| ((a[k].min(b[k]).min(c3[k]) - 0.5).ceil().max(0.0)) as usize;
            let hi = |k: usize| ((a[k].max(b[k]).max(c3[k]) - 0.5).floor().min(GRID as f32 - 1.0) + 1.0).max(0.0) as usize;
            for y in lo(1)..hi(1) {
                for x in lo(0)..hi(0) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let e = |u: V3, v: V3| ((v[0] - u[0]) * (py - u[1]) - (v[1] - u[1]) * (px - u[0])) / area;
                    let w = [e(b, c3), e(c3, a), e(a, b)];
                    if w.iter().any(|v| *v < 0.0) {
                        continue;
                    }
                    let d = w[0] * a[2] + w[1] * b[2] + w[2] * c3[2];
                    let i = y * GRID + x;
                    if d < depth[i] {
                        depth[i] = d;
                        out[i] = c;
                    }
                }
            }
        }
    }
    out
}

/// The reading's mask on the same cells.
fn wanted(r: &Reading) -> Vec<u8> {
    let a = r.mask.area;
    (0..GRID * GRID)
        .map(|i| class(r.mask.at(a.x + ((i % GRID) as f32 + 0.5) / GRID as f32 * a.w, a.y + ((i / GRID) as f32 + 0.5) / GRID as f32 * a.h)))
        .collect()
}

/// Overlap of the outlines, and the share of the common area that shows the
/// same kind of thing.
fn compare(a: &[u8], b: &[u8]) -> (f32, f32) {
    let (mut both, mut any, mut same) = (0u32, 0u32, 0u32);
    for (x, y) in a.iter().zip(b) {
        any += (*x > 0 || *y > 0) as u32;
        if *x > 0 && *y > 0 {
            both += 1;
            same += (x == y) as u32;
        }
    }
    (both as f32 / any.max(1) as f32, same as f32 / both.max(1) as f32)
}

struct Score {
    cost: f32,
    placed: Vec<Placed>,
}

fn score(figure: &mut Figure, views: &[(&Reading, Vec<u8>)], angles: &[[f32; 2]]) -> Score {
    let mut cost = 0.0;
    let mut placed = Vec::new();
    for ((r, target), [yaw, pitch]) in views.iter().zip(angles) {
        let (camera, pose) = place(figure, r, *yaw, *pitch);
        figure.pose(&pose);
        let (overlap, same) = compare(&silhouette(figure, &camera), target);
        // How far the joints still are from where they were found.
        let (mut far, mut n) = (0.0, 0.0);
        for (p, j) in r.points.iter().zip(&figure.joints) {
            if p.seen < 0.35 {
                continue;
            }
            let q = camera.place(*j);
            let d = length(&[q[0] - (p.x - r.mask.area.x) / r.mask.area.w, q[1] - (p.y - r.mask.area.y) / r.mask.area.h]);
            far += (d / (p.spread / r.mask.area.w).max(0.008)).powi(2).min(9.0) * p.seen;
            n += p.seen;
        }
        // Without a reader the outline says nothing about what is where.
        let kinds = if r.choices.is_empty() { 0.0 } else { 1.0 - same };
        cost += 6.0 * (1.0 - overlap) + kinds + 0.35 * far / f32::max(n, 1.0);
        placed.push(Placed { camera, pose, overlap });
    }
    Score { cost: cost / views.len().max(1) as f32, placed }
}

// ------------------------------------------------------------------ searching

pub struct Fitted {
    pub spec: ValidatedSpec,
    pub placed: Vec<Placed>,
    /// Final value of every knob, in order.
    pub values: Vec<f32>,
}

/// Only poses the character to the pictures.
pub fn pose_only(model: &MorphModel, spec: &ValidatedSpec, readings: &[Reading], garments: &GarmentLookup) -> Result<Vec<Placed>, String> {
    let mut figure = Figure::new(model, spec, 0, garments)?;
    let views: Vec<(&Reading, Vec<u8>)> = readings.iter().map(|r| (r, wanted(r))).collect();
    let angles: Vec<[f32; 2]> = readings.iter().map(|r| [r.yaw.value, 2.0]).collect();
    Ok(score(&mut figure, &views, &angles).placed)
}

/// Adjusts `knobs` on `spec` until it lines up with the readings. `rounds` of
/// about a dozen tries each; `progress` gets 0..1 and stops the search by
/// returning false.
pub fn fit(
    model: &MorphModel,
    spec: &ValidatedSpec,
    readings: &[Reading],
    knobs: &[Knob],
    rounds: usize,
    garments: &(dyn Fn(&str) -> Option<std::sync::Arc<hyuu_core::garment::GarmentFile>> + Sync),
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<Fitted, String> {
    let views: Vec<(&Reading, Vec<u8>)> = readings.iter().map(|r| (r, wanted(r))).collect();
    let n = knobs.len() + 2 * views.len();
    // Everything is searched in units of its own uncertainty.
    let build = |x: &[f32]| -> (CharacterSpec, Vec<[f32; 2]>, Vec<f32>) {
        let mut s = spec.spec().clone();
        let values: Vec<f32> = knobs.iter().zip(x).map(|(k, v)| k.start.value + k.start.spread * v).collect();
        knobs.iter().zip(&values).for_each(|(k, v)| k.what.set(&mut s, *v));
        let angles = readings.iter().enumerate().map(|(i, r)| [r.yaw.value + r.yaw.spread * 0.7 * x[knobs.len() + 2 * i], 2.0 + 5.0 * x[knobs.len() + 2 * i + 1]]).collect();
        (s, angles, values)
    };
    let try_one = |x: &[f32]| -> Option<(f32, Vec<Placed>)> {
        let (s, angles, _) = build(x);
        let v = s.validate().ok()?.0;
        let mut figure = Figure::new(model, &v, 0, &|id| garments(id)).ok()?;
        let s = score(&mut figure, &views, &angles);
        // Moving away from what was read has to pay off.
        let prior = 0.03 * x.iter().map(|v| v * v).sum::<f32>();
        Some((s.cost + prior, s.placed))
    };
    let mut best = (vec![0.0f32; n], try_one(&vec![0.0; n]).ok_or("the character can't be fitted")?);
    let lambda = 4 + (3.0 * (n as f32).ln()) as usize;
    let mu = lambda / 2;
    let raw: Vec<f32> = (0..mu).map(|i| ((mu as f32 + 0.5).ln() - (i as f32 + 1.0).ln()).max(0.0)).collect();
    let sum: f32 = raw.iter().sum();
    let weights: Vec<f32> = raw.iter().map(|w| w / sum).collect();
    let mueff = 1.0 / weights.iter().map(|w| w * w).sum::<f32>();
    let nf = n as f32;
    let cs = (mueff + 2.0) / (nf + mueff + 5.0);
    let ds = 1.0 + cs + 2.0 * (((mueff - 1.0) / (nf + 1.0)).sqrt() - 1.0).max(0.0);
    let cc = 4.0 / (nf + 4.0);
    // Separate scales per value learn faster than a full covariance.
    let c1 = (2.0 / ((nf + 1.3).powi(2) + mueff) * (nf + 2.0) / 3.0).min(0.5);
    let cm = (2.0 * (mueff - 2.0 + 1.0 / mueff) / ((nf + 2.0).powi(2) + mueff) * (nf + 2.0) / 3.0).clamp(0.0, 0.5);
    let chi = nf.sqrt() * (1.0 - 1.0 / (4.0 * nf) + 1.0 / (21.0 * nf * nf));
    let (mut mean, mut sigma, mut var) = (vec![0.0f32; n], 0.5f32, vec![1.0f32; n]);
    let (mut ps, mut pc) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut rng = Rng::new(20_26);
    // Leave room for the rest of the computer.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() * 6 / 10).clamp(1, lambda);
    for round in 0..rounds {
        if !progress(round as f32 / rounds as f32) {
            return Err("stopped".into());
        }
        let tries: Vec<Vec<f32>> = (0..lambda).map(|_| (0..n).map(|i| mean[i] + sigma * var[i].sqrt() * rng.normal(1.0)).collect()).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let mut done: Vec<(usize, f32, Vec<Placed>)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    scope.spawn(|| {
                        let mut mine = Vec::new();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(x) = tries.get(i) else { break mine };
                            let (cost, placed) = try_one(x).unwrap_or((f32::MAX, Vec::new()));
                            mine.push((i, if cost.is_finite() { cost } else { f32::MAX }, placed));
                        }
                    })
                })
                .collect();
            workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
        });
        done.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        if done.len() < mu {
            return Err("the character can't be fitted".into());
        }
        if done[0].1 < best.1 .0 {
            best = (tries[done[0].0].clone(), (done[0].1, std::mem::take(&mut done[0].2)));
        }
        let old = mean.clone();
        for i in 0..n {
            mean[i] = (0..mu).map(|k| weights[k] * tries[done[k].0][i]).sum();
        }
        for i in 0..n {
            let step = (mean[i] - old[i]) / sigma;
            ps[i] = (1.0 - cs) * ps[i] + (cs * (2.0 - cs) * mueff).sqrt() * step / var[i].sqrt();
            pc[i] = (1.0 - cc) * pc[i] + (cc * (2.0 - cc) * mueff).sqrt() * step;
            let spread: f32 = (0..mu).map(|k| weights[k] * ((tries[done[k].0][i] - old[i]) / sigma).powi(2)).sum();
            var[i] = ((1.0 - c1 - cm) * var[i] + c1 * pc[i] * pc[i] + cm * spread).clamp(1e-4, 100.0);
        }
        sigma = (sigma * ((cs / ds) * (length(&ps) / chi - 1.0)).exp()).clamp(0.02, 2.0);
    }
    progress(1.0);
    // The middle of the search is usually better than any single try.
    if let Some(m) = try_one(&mean) {
        if m.0 < best.1 .0 {
            best = (mean, m);
        }
    }
    let (s, _, values) = build(&best.0);
    Ok(Fitted { spec: s.validate().map_err(|e| e.to_string())?.0, placed: best.1 .1, values })
}
