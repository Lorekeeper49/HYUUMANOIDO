//! The morph generator: base mesh + weighted morph targets, then exact-height fit.
//!
//! The macro system (sex, age, ancestry, muscle, weight, height, bust) follows
//! the layout of MakeHuman's macro target files: each file is a corner of a
//! grid (for example `female-young-maxmuscle-minweight`), and a body between
//! corners is a weighted blend of the surrounding files. This is our own
//! implementation, written from the data layout; no MakeHuman code is used.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::assets::{decode_target, AssetError, AssetPack, SparseTarget};
use crate::catalog;
use crate::constraints::ValidatedSpec;
use crate::measure::{self, BustMeasure};
use crate::mesh;
use crate::spec::CharacterSpec;

/// Weights below this are skipped.
const MIN_WEIGHT: f32 = 1e-4;

const GENDERS: [&str; 2] = ["female", "male"];
const AGES: [&str; 4] = ["baby", "child", "young", "old"];
const MUSCLES: [&str; 3] = ["minmuscle", "averagemuscle", "maxmuscle"];
const BODY_WEIGHTS: [&str; 3] = ["minweight", "averageweight", "maxweight"];
/// MakeHuman file prefix for each of our ancestry keys.
const RACES: [(&str, &str); 3] = [("african", "african"), ("asian", "asian"), ("european", "caucasian")];

/// Maps age in years to the 0..1 macro scale (1 y = 0, 11 y = 0.1875, 25 y = 0.5, 90 y = 1).
pub fn age_to_macro(years: f32) -> f32 {
    let y = years.clamp(1.0, 90.0);
    if y < 11.0 {
        (y - 1.0) / 10.0 * 0.1875
    } else if y < 25.0 {
        0.1875 + (y - 11.0) / 14.0 * 0.3125
    } else {
        0.5 + (y - 25.0) / 65.0 * 0.5
    }
}

/// Weights of the baby / child / young / old corners for a macro age value.
pub fn age_weights(a: f32) -> [f32; 4] {
    let a = a.clamp(0.0, 1.0);
    if a < 0.1875 {
        let t = a / 0.1875;
        [1.0 - t, t, 0.0, 0.0]
    } else if a < 0.5 {
        let t = (a - 0.1875) / 0.3125;
        [0.0, 1.0 - t, t, 0.0]
    } else {
        let t = (a - 0.5) / 0.5;
        [0.0, 0.0, 1.0 - t, t]
    }
}

/// Weights of the min / average / max corners for a 0..1 value with 0.5 = average.
/// Values past 0 or 1 (typed in) carry on past the end targets.
pub fn three_weights(v: f32) -> [f32; 3] {
    if v < 0.5 {
        [1.0 - 2.0 * v, 2.0 * v, 0.0]
    } else {
        [0.0, 2.0 - 2.0 * v, 2.0 * v - 1.0]
    }
}

/// Typical standing height for an age and sex blend, used to decide how
/// "tall for their age" a body is. That changes proportions (long legs, a
/// smaller head ratio); the final size always comes from `height_cm`.
pub fn typical_height_cm(age_years: f32, sex: f32) -> f32 {
    let adult = 162.0 + 14.0 * sex.clamp(0.0, 1.0);
    // (age, fraction of adult height)
    const CURVE: [(f32, f32); 10] =
        [(1.0, 0.44), (2.0, 0.51), (5.0, 0.64), (10.0, 0.81), (13.0, 0.91), (15.0, 0.96), (18.0, 1.0), (60.0, 1.0), (75.0, 0.985), (90.0, 0.97)];
    let y = age_years.clamp(CURVE[0].0, CURVE[CURVE.len() - 1].0);
    let i = CURVE.windows(2).position(|w| y <= w[1].0).unwrap_or(CURVE.len() - 2);
    let (a, b) = (CURVE[i], CURVE[i + 1]);
    adult * (a.1 + (b.1 - a.1) * (y - a.0) / (b.0 - a.0))
}

/// How developed adult features are: 0 before 10 years, 1 from 18.
pub fn maturity(age_years: f32) -> f32 {
    ((age_years - 10.0) / 8.0).clamp(0.0, 1.0)
}

fn push(out: &mut Vec<(String, f32)>, name: String, w: f32) {
    if w.abs() >= MIN_WEIGHT {
        out.push((name, w));
    }
}

/// A -1..1 offset on an `incr`/`decr` target pair.
fn pair(out: &mut Vec<(String, f32)>, base: &str, v: f32) {
    if v > 0.0 {
        push(out, format!("{base}-incr"), v);
    } else if v < 0.0 {
        push(out, format!("{base}-decr"), -v);
    }
}

/// Ancestry weights for MakeHuman's three groups, normalised. Keys the base
/// mesh has no targets for are ignored here (fantasy presets handle them).
fn race_weights(spec: &CharacterSpec) -> [f32; 3] {
    let mut w = RACES.map(|(key, _)| spec.global.ancestry.get(key).copied().unwrap_or(0.0).max(0.0));
    let sum: f32 = w.iter().sum();
    if sum <= f32::EPSILON {
        return [1.0 / 3.0; 3];
    }
    w.iter_mut().for_each(|x| *x /= sum);
    w
}

/// Every morph target weight for a character, except asymmetry (which needs
/// the pack's list of asymmetry targets; see [`MorphModel::weights`]).
pub fn macro_and_shape_weights(spec: &CharacterSpec) -> Vec<(String, f32)> {
    // The art style's shape offsets are added to the character's own values first.
    let styled = crate::style::styled(spec);
    let spec: &CharacterSpec = &styled;
    let g = &spec.global;
    let mut out = Vec::new();

    let gender = [1.0 - g.sex, g.sex];
    let age = age_weights(age_to_macro(g.age_years));
    let muscle = three_weights(g.muscle);
    let weight = three_weights(g.body_fat);
    let race = race_weights(spec);

    let ratio = g.height_cm as f32 / typical_height_cm(g.age_years, g.sex);
    let height_macro = (0.5 + 0.5 * (ratio - 1.0) / 0.15).clamp(0.0, 1.0);
    let height = [(1.0 - 2.0 * height_macro).max(0.0), (2.0 * height_macro - 1.0).max(0.0)]; // min, max

    let mature = maturity(g.age_years);
    let bust = three_weights(0.5 + (g.bust_size - 0.5) * mature);

    for (gi, gname) in GENDERS.iter().enumerate() {
        for (ai, aname) in AGES.iter().enumerate() {
            let ga = gender[gi] * age[ai];
            if ga.abs() < MIN_WEIGHT {
                continue;
            }
            for (ri, (_, rname)) in RACES.iter().enumerate() {
                push(&mut out, format!("macrodetails/{rname}-{gname}-{aname}"), ga * race[ri]);
            }
            for (mi, mname) in MUSCLES.iter().enumerate() {
                for (wi, wname) in BODY_WEIGHTS.iter().enumerate() {
                    let gamw = ga * muscle[mi] * weight[wi];
                    if gamw.abs() < MIN_WEIGHT {
                        continue;
                    }
                    push(&mut out, format!("macrodetails/universal-{gname}-{aname}-{mname}-{wname}"), gamw);
                    push(&mut out, format!("macrodetails/height/{gname}-{aname}-{mname}-{wname}-minheight"), gamw * height[0]);
                    push(&mut out, format!("macrodetails/height/{gname}-{aname}-{mname}-{wname}-maxheight"), gamw * height[1]);
                    // Breast shape targets exist for female bodies (child to old).
                    if *gname == "female" && *aname != "baby" {
                        push(&mut out, format!("breast/female-{aname}-{mname}-{wname}-mincup-averagefirmness"), gamw * bust[0]);
                        push(&mut out, format!("breast/female-{aname}-{mname}-{wname}-maxcup-averagefirmness"), gamw * bust[2]);
                    }
                }
            }
        }
    }
    // Male bodies: bust size works on chest circumference instead.
    pair(&mut out, "measure/measure-bust-circ", (g.bust_size - 0.5) * 2.0 * g.sex * mature);

    // Proportions (-1..1). The exact height is applied afterwards, so these change shape only.
    let p = &g.proportions;
    for axis in ["vert", "horiz", "depth"] {
        pair(&mut out, &format!("head/head-scale-{axis}"), p.head_size);
    }
    pair(&mut out, "measure/measure-napetowaist-dist", p.torso_length);
    pair(&mut out, "measure/measure-upperarm-length", p.arm_length);
    pair(&mut out, "measure/measure-lowerarm-length", p.arm_length);
    pair(&mut out, "measure/measure-upperleg-height", p.leg_length);
    pair(&mut out, "measure/measure-lowerleg-height", p.leg_length);

    // Skeletal frame. Posture is a pose of the spine and is applied by the rig (phase 5).
    let f = &spec.frame;
    pair(&mut out, "measure/measure-neck-height", f.neck_length);
    pair(&mut out, "measure/measure-neck-circ", f.neck_thickness);
    pair(&mut out, "measure/measure-shoulder-dist", f.shoulder_width);
    pair(&mut out, "hip/hip-scale-horiz", f.hip_width);
    pair(&mut out, "buttocks/buttocks-volume", f.glutes);

    // Body-part controls from the region catalog.
    for (part, settings) in spec.regions.parts() {
        let Some(region) = catalog::region_for_part(part) else { continue };
        let side = if region.sidedness == catalog::Sidedness::LeftRight { part.rsplit('_').next() } else { None };
        let scale = if region.matures { mature } else { 1.0 };
        for (key, value) in &settings.values {
            if let Some(control) = region.control(key) {
                for (name, w) in catalog::control_targets(region, control, value * scale, side) {
                    push(&mut out, name, w);
                }
            }
        }
    }
    // Privates: only when enabled, and (again, on top of the constraint) only on adult bodies.
    if spec.privates.enabled && crate::constraints::is_adult(g) {
        for (key, value) in &spec.privates.values {
            if let Some(control) = catalog::PRIVATES.control(key) {
                for (name, w) in catalog::control_targets(&catalog::PRIVATES, control, *value, None) {
                    push(&mut out, name, w);
                }
            }
        }
    }

    out
}

/// A small deterministic hash giving a value in -1..1 for (seed, i).
fn signed_noise(seed: u32, i: u32) -> f32 {
    let mut x = (seed as u64) << 32 | i as u64;
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

/// What a typed bust size asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BustTarget {
    /// Bust minus underbust, as a cup size gives it.
    DifferenceCm(f32),
    /// Bust circumference.
    BustCm(f32),
}

/// A loaded base mesh with its targets, ready to evaluate characters.
pub struct MorphModel {
    pack: AssetPack,
    by_name: HashMap<String, usize>,
    decoded: Vec<OnceLock<SparseTarget>>,
    body_mask: Vec<bool>,
    /// Asymmetry target names without the `-l` / `-r` suffix, sorted.
    asym_pairs: Vec<String>,
    /// Exported-skeleton weights per base vertex (they don't depend on the shape).
    influences: OnceLock<Vec<[(u16, f32); 4]>>,
    clothing: OnceLock<crate::dress::Template>,
}

/// The result of evaluating a character.
pub struct Evaluated {
    /// Every base-mesh vertex (body and helpers), metres, soles on y = 0.
    pub positions: Vec<[f32; 3]>,
    /// The uniform scale used to reach the exact height.
    pub height_scale: f64,
    /// Number of targets applied.
    pub targets_applied: usize,
    /// Weighted targets the pack doesn't have (expected for "average" corners).
    pub missing: Vec<String>,
}

impl MorphModel {
    pub fn from_bytes(bytes: &[u8]) -> Result<MorphModel, AssetError> {
        MorphModel::new(AssetPack::from_bytes(bytes)?)
    }

    pub fn new(pack: AssetPack) -> Result<MorphModel, AssetError> {
        let body = pack.vertex_group("body").ok_or_else(|| AssetError::Corrupt("no \"body\" group".into()))?;
        let mut body_mask = vec![false; pack.positions.len()];
        for &v in &body.vertices {
            body_mask[v as usize] = true;
        }
        let by_name = pack.targets.iter().enumerate().map(|(i, t)| (t.name.clone(), i)).collect();
        let mut asym_pairs: Vec<String> = pack
            .targets
            .iter()
            .filter_map(|t| t.name.strip_prefix("asym/").and_then(|n| n.strip_suffix("-l")).map(str::to_string))
            .collect();
        asym_pairs.sort();
        let decoded = (0..pack.targets.len()).map(|_| OnceLock::new()).collect();
        Ok(MorphModel { pack, by_name, decoded, body_mask, asym_pairs, influences: OnceLock::new(), clothing: OnceLock::new() })
    }

    pub fn pack(&self) -> &AssetPack {
        &self.pack
    }

    /// Vertices that count toward body height (the `body` group).
    pub fn body_mask(&self) -> &[bool] {
        &self.body_mask
    }

    /// Weights of every base vertex on the exported (UE) skeleton's bones,
    /// up to four, heaviest first. Empty if the pack has no rig.
    pub fn influences(&self) -> &[[(u16, f32); 4]] {
        self.influences.get_or_init(|| {
            let sk = crate::rig::ue_skeleton(&self.pack, &self.pack.positions);
            if sk.bones.is_empty() || self.pack.rig.weights.len() != self.pack.positions.len() {
                return Vec::new();
            }
            crate::rig::ue_weights(&self.pack, &sk)
        })
    }

    /// What the clothing builder needs to know about the template body (built on first use).
    pub fn clothing_template(&self) -> &crate::dress::Template {
        self.clothing.get_or_init(|| crate::dress::Template::new(self))
    }

    pub fn has_target(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    fn target(&self, i: usize) -> &SparseTarget {
        // Packs are validated on load; a target that fails to decode is treated as empty.
        self.decoded[i].get_or_init(|| decode_target(&self.pack.targets[i].data).unwrap_or_default())
    }

    /// Every target weight for a character.
    pub fn weights(&self, spec: &CharacterSpec) -> Vec<(String, f32)> {
        let mut out = macro_and_shape_weights(spec);
        let amount = spec.global.asymmetry;
        if amount > 0.0 {
            for (i, base) in self.asym_pairs.iter().enumerate() {
                let r = signed_noise(spec.seed, i as u32);
                let side = if r < 0.0 { "l" } else { "r" };
                push(&mut out, format!("asym/{base}-{side}"), amount * r.abs());
            }
        }
        out
    }

    /// Builds the body for a character and fits it to the exact height.
    pub fn evaluate(&self, spec: &ValidatedSpec) -> Evaluated {
        self.evaluate_filtered(spec, |_| true)
    }

    /// [`Self::evaluate`] using only the targets `keep` accepts.
    fn evaluate_filtered(&self, spec: &ValidatedSpec, keep: impl Fn(&str) -> bool) -> Evaluated {
        let spec = spec.spec();
        let mut positions = self.pack.positions.clone();
        let mut applied = 0;
        let mut missing = Vec::new();
        for (name, w) in self.weights(spec).into_iter().filter(|(n, _)| keep(n)) {
            let Some(&i) = self.by_name.get(&name) else {
                missing.push(name);
                continue;
            };
            let t = self.target(i);
            for (&v, d) in t.indices.iter().zip(&t.deltas) {
                let p = &mut positions[v as usize];
                p[0] += w * d[0];
                p[1] += w * d[1];
                p[2] += w * d[2];
            }
            applied += 1;
        }
        if spec.generator == crate::spec::Generator::Procedural && !spec.procedural.is_neutral() {
            let skeleton = crate::rig::ue_skeleton(&self.pack, &positions);
            crate::procedural::reshape(&mut positions, &skeleton, self.influences(), &spec.procedural);
        }
        let posture = crate::style::styled(spec).frame.posture;
        if posture != 0.0 {
            let skeleton = crate::rig::ue_skeleton(&self.pack, &positions);
            crate::posture::bend(&mut positions, &skeleton, self.influences(), posture);
        }
        let height_scale = mesh::fit_to_height(&mut positions, Some(&self.body_mask), spec.global.height_cm, &mut []).unwrap_or(1.0);
        Evaluated { positions, height_scale, targets_applied: applied, missing }
    }

    /// Tape measurements of the bust. `positions` is the body from
    /// [`Self::evaluate`] for the same spec.
    pub fn measure_bust(&self, spec: &ValidatedSpec, positions: &[[f32; 3]]) -> Option<BustMeasure> {
        let reference = self.evaluate_filtered(spec, |n| !n.starts_with("breast/"));
        measure::bust(&self.pack, positions, &reference.positions)
    }

    /// The bust size value giving a body this measurement, anywhere in the
    /// allowed range (past the slider too), nearest the spec's current value. `None` if this body can't
    /// get within half an inch of it (for example a cup on a male chest).
    pub fn bust_size_for(&self, spec: &ValidatedSpec, target: BustTarget) -> Option<f32> {
        let error = |v: f32| -> Option<f32> {
            let mut s = spec.spec().clone();
            s.global.bust_size = v;
            let s = s.validate().ok()?.0;
            let body = self.evaluate(&s);
            let m = self.measure_bust(&s, &body.positions)?;
            Some(match target {
                BustTarget::DifferenceCm(d) => m.difference_cm() - d,
                BustTarget::BustCm(b) => m.bust_cm - b,
            })
        };
        // Sample the whole allowed range (finely near the slider, coarser
        // further out), then narrow down the crossing nearest the current value.
        let current = spec.spec().global.bust_size;
        let lim = crate::spec::VALUE_LIMIT;
        let mut grid: Vec<f32> = (0..=28).map(|i| -1.0 + i as f32 * 0.25).collect();
        let mut step = 0.5;
        while grid[grid.len() - 1] < lim {
            let v = (grid[grid.len() - 1] + step).min(lim);
            grid.push(v);
            step *= 1.5;
        }
        let mut step = 0.5;
        while grid[0] > -lim {
            let v = (grid[0] - step).max(-lim);
            grid.insert(0, v);
            step *= 1.5;
        }
        let samples: Vec<(f32, f32)> = grid.iter().filter_map(|&v| error(v).map(|e| (v, e))).collect();
        let mut best: Option<(f32, f32)> = None;
        for w in samples.windows(2) {
            let ((a, ea), (b, eb)) = (w[0], w[1]);
            // Only where a bigger value gives a bigger bust: far out the shape
            // can fold over itself and measure anything.
            if ea <= 0.0 && eb >= 0.0 {
                let (mut lo, mut hi, mut elo) = (a, b, ea);
                for _ in 0..14 {
                    let mid = 0.5 * (lo + hi);
                    let em = error(mid)?;
                    if em.signum() == elo.signum() {
                        (lo, elo) = (mid, em);
                    } else {
                        hi = mid;
                    }
                }
                let v = 0.5 * (lo + hi);
                if best.map_or(true, |(bv, _)| (v - current).abs() < (bv - current).abs()) {
                    best = Some((v, 0.0));
                }
            }
        }
        if best.is_none() {
            // No crossing: the closest the body gets, if close enough.
            best = samples.iter().copied().map(|(v, e)| (v, e.abs())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, e)| *e <= 1.27);
        }
        best.map(|(v, _)| (v * 1000.0).round() / 1000.0)
    }

    /// Writes render-vertex positions (x, y, z per render vertex) into `out`.
    pub fn render_positions(&self, positions: &[[f32; 3]], out: &mut [f32]) {
        for (r, &src) in self.pack.render.source_vertex.iter().enumerate() {
            out[r * 3..r * 3 + 3].copy_from_slice(&positions[src as usize]);
        }
    }

    /// Smooth normals per base vertex (so UV seams don't show), written per render vertex.
    pub fn render_normals(&self, positions: &[[f32; 3]], out: &mut [f32]) {
        let r = &self.pack.render;
        let mut acc = vec![[0f32; 3]; positions.len()];
        for tri in r.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| r.source_vertex[i as usize] as usize);
            let (pa, pb, pc) = (positions[a], positions[b], positions[c]);
            let e1 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let e2 = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
            let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            for v in [a, b, c] {
                for k in 0..3 {
                    acc[v][k] += n[k];
                }
            }
        }
        for (ri, &src) in r.source_vertex.iter().enumerate() {
            let n = acc[src as usize];
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
            out[ri * 3..ri * 3 + 3].copy_from_slice(&[n[0] / len, n[1] / len, n[2] / len]);
        }
    }

    /// Triangle indices (render vertices) of one face group, for example `body`.
    pub fn group_indices(&self, group: &str) -> Option<&[u32]> {
        let g = self.pack.face_group(group)?;
        Some(&self.pack.render.indices[g.start as usize..(g.start + g.count) as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_mapping_hits_the_anchor_points() {
        for (years, v) in [(1.0, 0.0), (11.0, 0.1875), (25.0, 0.5), (90.0, 1.0), (120.0, 1.0)] {
            assert!((age_to_macro(years) - v).abs() < 1e-6, "{years}");
        }
        assert_eq!(age_weights(0.5), [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(age_weights(0.0), [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn corner_weights_sum_to_one() {
        for i in 0..=100 {
            let v = i as f32 / 100.0;
            assert!((age_weights(v).iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert!((three_weights(v).iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
        assert_eq!(three_weights(0.5), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn universal_weights_sum_to_one() {
        let mut spec = CharacterSpec::default();
        for (sex, age, fat, muscle) in [(0.3, 33.0, 0.2, 0.9), (1.0, 7.0, 0.5, 0.5), (0.0, 80.0, 1.0, 0.0)] {
            spec.global.sex = sex;
            spec.global.age_years = age;
            spec.global.body_fat = fat;
            spec.global.muscle = muscle;
            let w = macro_and_shape_weights(&spec);
            let universal: f32 = w.iter().filter(|(n, _)| n.starts_with("macrodetails/universal-")).map(|(_, w)| w).sum();
            let race: f32 = w.iter().filter(|(n, _)| n.starts_with("macrodetails/") && !n.contains("universal") && !n.contains("height/")).map(|(_, w)| w).sum();
            assert!((universal - 1.0).abs() < 1e-3, "{universal}");
            assert!((race - 1.0).abs() < 1e-3, "{race}");
        }
    }

    #[test]
    fn bust_has_no_effect_before_puberty() {
        let mut spec = CharacterSpec::default();
        spec.global.age_years = 8.0;
        spec.global.bust_size = 1.0;
        let w = macro_and_shape_weights(&spec);
        assert!(!w.iter().any(|(n, _)| n.contains("cup") || n.contains("bust")), "{w:?}");
    }

    #[test]
    fn region_values_become_target_weights() {
        let mut spec = CharacterSpec::default();
        spec.regions.mirror.hands = false;
        spec.regions.nose.values.insert("bridge_hump".into(), 0.5);
        spec.regions.hand_r.values.insert("size".into(), -0.4);
        spec.regions.ears.values.insert("point".into(), 1.0);
        let w = macro_and_shape_weights(&spec.validate().unwrap().0.into_inner());
        let get = |n: &str| w.iter().find(|(name, _)| name == n).map(|(_, w)| *w);
        assert_eq!(get("nose/nose-hump-incr"), Some(0.5));
        assert_eq!(get("armslegs/r-hand-scale-decr"), Some(0.4));
        assert_eq!(get("armslegs/l-hand-scale-decr"), None);
        assert_eq!(get("ears/l-ear-shape-pointed"), Some(1.0));
        assert_eq!(get("ears/r-ear-shape-pointed"), Some(1.0));
    }

    #[test]
    fn chest_and_privates_respect_age() {
        let mut child = CharacterSpec::default();
        child.global.age_years = 9.0;
        child.regions.chest.values.insert("point".into(), 1.0);
        let w = macro_and_shape_weights(&child);
        assert!(!w.iter().any(|(n, _)| n.starts_with("breast/")), "{w:?}");

        // Even if a spec somehow skipped the constraints, privates targets stay off for minors.
        let mut unchecked = CharacterSpec::default();
        unchecked.global.age_years = 12.0;
        unchecked.privates.enabled = true;
        unchecked.privates.values.insert("length".into(), 1.0);
        assert!(!macro_and_shape_weights(&unchecked).iter().any(|(n, _)| n.starts_with("genitals/")));

        unchecked.global.age_years = 30.0;
        assert!(macro_and_shape_weights(&unchecked).iter().any(|(n, _)| n.starts_with("genitals/")));
    }

    #[test]
    fn typical_height_is_sane() {
        assert!((typical_height_cm(30.0, 0.0) - 162.0).abs() < 0.01);
        assert!((typical_height_cm(30.0, 1.0) - 176.0).abs() < 0.01);
        assert!(typical_height_cm(5.0, 0.5) < 120.0);
    }

    #[test]
    fn noise_is_deterministic_and_in_range() {
        for i in 0..1000 {
            let n = signed_noise(42, i);
            assert!((-1.0..=1.0).contains(&n));
            assert_eq!(n, signed_noise(42, i));
        }
        assert_ne!(signed_noise(1, 0), signed_noise(2, 0));
    }
}
