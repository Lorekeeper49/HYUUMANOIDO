//! The procedural generator: segment volumes around the skeleton.
//!
//! The body is built from its skeleton: every segment (head, neck, chest,
//! waist, hips, upper arm, forearm, hand, thigh, shin, foot) is a volume
//! around its bone with its own length and thickness. Each vertex of the
//! base template is expressed in the coordinates of the segments it belongs
//! to (along the bone, and out from it) and rebuilt around the new
//! segments, blended by the rig's weights. Because the template is reshaped
//! rather than replaced, procedural bodies keep the same topology, UVs, rig
//! weights and blendshapes as morph bodies, so everything downstream (parts,
//! skin, exports) works unchanged, while lengths and thicknesses go far past
//! what the MakeHuman targets reach.
//!
//! Values are offsets: 0 keeps the segment as the morph body has it, +1
//! makes it 1.6 times as long or thick, -1 makes it 1/1.6. The exact height
//! is applied afterwards, as for every generator.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::rig::{Skeleton, M3, V3};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct ProceduralShape {
    /// Head, face and everything on them, in proportion.
    pub head_size: f32,
    pub neck_length: f32,
    pub neck_thickness: f32,
    pub torso_length: f32,
    pub chest_size: f32,
    pub waist_size: f32,
    pub hip_size: f32,
    pub upper_arm_length: f32,
    pub upper_arm_thickness: f32,
    pub forearm_length: f32,
    pub forearm_thickness: f32,
    /// Hands and fingers, in proportion.
    pub hand_size: f32,
    pub thigh_length: f32,
    pub thigh_thickness: f32,
    pub shin_length: f32,
    pub shin_thickness: f32,
    /// Feet and toes, in proportion.
    pub foot_size: f32,
}

impl ProceduralShape {
    /// Every value with its name, in the order the editor shows them.
    pub fn values(&self) -> [(&'static str, f32); 17] {
        [
            ("head_size", self.head_size),
            ("neck_length", self.neck_length),
            ("neck_thickness", self.neck_thickness),
            ("torso_length", self.torso_length),
            ("chest_size", self.chest_size),
            ("waist_size", self.waist_size),
            ("hip_size", self.hip_size),
            ("upper_arm_length", self.upper_arm_length),
            ("upper_arm_thickness", self.upper_arm_thickness),
            ("forearm_length", self.forearm_length),
            ("forearm_thickness", self.forearm_thickness),
            ("hand_size", self.hand_size),
            ("thigh_length", self.thigh_length),
            ("thigh_thickness", self.thigh_thickness),
            ("shin_length", self.shin_length),
            ("shin_thickness", self.shin_thickness),
            ("foot_size", self.foot_size),
        ]
    }

    pub fn is_neutral(&self) -> bool {
        self.values().iter().all(|(_, v)| *v == 0.0)
    }
}

/// Offset -> scale factor (0 -> 1, +1 -> 1.6, -1 -> 1/1.6), kept to a sane range.
pub fn factor(v: f32) -> f32 {
    1.6f32.powf(v).clamp(0.02, 50.0)
}

/// Length and thickness factors of one bone.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    length: f32,
    thickness: f32,
}

const SAME: Segment = Segment { length: 1.0, thickness: 1.0 };

/// The segment each bone belongs to (left and right alike).
fn segment(shape: &ProceduralShape, name: &str) -> Segment {
    let base = name.strip_suffix("_l").or_else(|| name.strip_suffix("_r")).unwrap_or(name);
    let uniform = |v: f32| Segment { length: factor(v), thickness: factor(v) };
    let lt = |l: f32, t: f32| Segment { length: factor(l), thickness: factor(t) };
    match base {
        "head" | "jaw" | "eye" => uniform(shape.head_size),
        "neck_01" | "neck_02" => lt(shape.neck_length, shape.neck_thickness),
        "pelvis" => lt(0.0, shape.hip_size),
        "spine_01" | "spine_02" => lt(shape.torso_length, shape.waist_size),
        "spine_03" | "spine_04" | "spine_05" => lt(shape.torso_length, shape.chest_size),
        "upperarm" => lt(shape.upper_arm_length, shape.upper_arm_thickness),
        "lowerarm" => lt(shape.forearm_length, shape.forearm_thickness),
        "thigh" => lt(shape.thigh_length, shape.thigh_thickness),
        "calf" => lt(shape.shin_length, shape.shin_thickness),
        "foot" | "ball" => uniform(shape.foot_size),
        b if b == "hand" || b.starts_with("thumb") || b.starts_with("index") || b.starts_with("middle") || b.starts_with("ring") || b.starts_with("pinky") => uniform(shape.hand_size),
        _ => SAME,
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mat_vec(m: M3, v: V3) -> V3 {
    std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

fn mat_t_vec(m: M3, v: V3) -> V3 {
    std::array::from_fn(|c| m[0][c] * v[0] + m[1][c] * v[1] + m[2][c] * v[2])
}

/// One bone's map: rest point -> reshaped point.
struct BoneMap {
    head: V3,
    new_head: V3,
    rotation: M3,
    seg: Segment,
}

impl BoneMap {
    fn apply(&self, p: V3) -> V3 {
        // Bone-local: x and z across the bone, y along it.
        let q = mat_t_vec(self.rotation, sub(p, self.head));
        let q = [q[0] * self.seg.thickness, q[1] * self.seg.length, q[2] * self.seg.thickness];
        let w = mat_vec(self.rotation, q);
        [self.new_head[0] + w[0], self.new_head[1] + w[1], self.new_head[2] + w[2]]
    }
}

/// Reshapes `positions` (every base-mesh vertex) around `skeleton` (built
/// from the same positions). `influences` are the skeleton's weights per
/// base vertex; vertices without weights stay where they are.
pub fn reshape(positions: &mut [V3], skeleton: &Skeleton, influences: &[[(u16, f32); 4]], shape: &ProceduralShape) {
    if shape.is_neutral() || influences.len() != positions.len() {
        return;
    }
    let mut maps: Vec<BoneMap> = Vec::with_capacity(skeleton.bones.len());
    for b in &skeleton.bones {
        let seg = segment(shape, &b.name);
        // The head moves with the parent segment, so the chain stays joined.
        let new_head = match b.parent {
            Some(p) => maps[p].apply(b.head),
            None => b.head,
        };
        maps.push(BoneMap { head: b.head, new_head, rotation: b.rotation, seg });
    }
    for (p, inf) in positions.iter_mut().zip(influences) {
        let total: f32 = inf.iter().map(|x| x.1.max(0.0)).sum();
        if total <= 0.0 {
            continue;
        }
        let mut out = [0.0f32; 3];
        for &(b, w) in inf {
            if w <= 0.0 {
                continue;
            }
            let q = maps[b as usize].apply(*p);
            for k in 0..3 {
                out[k] += q[k] * w / total;
            }
        }
        *p = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Bone;

    const ID: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn chain() -> Skeleton {
        // Two bones along +Y: thigh (0..1) then calf (1..2), both unrotated.
        Skeleton {
            bones: vec![
                Bone { name: "thigh_l".into(), parent: None, head: [0.0; 3], tail: [0.0, 1.0, 0.0], rotation: ID },
                Bone { name: "calf_l".into(), parent: Some(0), head: [0.0, 1.0, 0.0], tail: [0.0, 2.0, 0.0], rotation: ID },
            ],
        }
    }

    #[test]
    fn segments_stretch_and_stay_joined() {
        let sk = chain();
        let mut pts = vec![[0.1, 0.5, 0.0], [0.1, 1.5, 0.0]];
        let inf = vec![[(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)], [(1, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]];
        let shape = ProceduralShape { thigh_length: 1.0, shin_thickness: -1.0, ..Default::default() };
        reshape(&mut pts, &sk, &inf, &shape);
        let k = 1.6;
        assert!((pts[0][1] - 0.5 * k).abs() < 1e-5, "{:?}", pts[0]);
        assert!((pts[0][0] - 0.1).abs() < 1e-5);
        // The calf starts where the longer thigh ends and is thinner.
        assert!((pts[1][1] - (k + 0.5)).abs() < 1e-5, "{:?}", pts[1]);
        assert!((pts[1][0] - 0.1 / k).abs() < 1e-5);
    }

    #[test]
    fn neutral_changes_nothing() {
        let sk = chain();
        let mut pts = vec![[0.1, 0.5, 0.0]];
        let inf = vec![[(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]];
        reshape(&mut pts, &sk, &inf, &ProceduralShape::default());
        assert_eq!(pts[0], [0.1, 0.5, 0.0]);
    }
}
