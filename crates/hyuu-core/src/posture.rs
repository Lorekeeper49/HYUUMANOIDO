//! Posture: bends the spine of the finished shape (`frame.posture`).
//!
//! Positive values hunch the upper back and push the head forward, negative
//! values pull the shoulders back with a hollow back. The face keeps looking
//! ahead and the arms keep hanging the same way. The exact height is applied
//! afterwards, so it is the height the character really stands at.

use crate::rig::{Skeleton, V3};

/// Forward lean of a bone in degrees at posture +1 / -1 (over the whole
/// body, not relative to its parent). `None` = follows its parent.
fn lean(name: &str, posture: f32) -> Option<f32> {
    let base = name.strip_suffix("_l").or_else(|| name.strip_suffix("_r")).unwrap_or(name);
    let (hunched, upright) = match base {
        "pelvis" => (-2.0, 4.0),
        "spine_01" => (0.0, 0.0),
        "spine_02" => (6.0, -4.0),
        "spine_03" => (15.0, -7.0),
        "spine_04" => (25.0, -9.0),
        "spine_05" => (34.0, -9.0),
        "neck_01" => (38.0, -5.0),
        "neck_02" => (26.0, -2.0),
        "head" => (4.0, 0.0),
        "upperarm" => (8.0, -3.0),
        "thigh" => (0.0, 0.0),
        _ => return None,
    };
    Some(if posture >= 0.0 { hunched * posture } else { -upright * posture })
}

/// Bends `positions` (every base-mesh vertex) around `skeleton` (built from
/// the same positions). `influences` are the skeleton's weights per vertex.
pub fn bend(positions: &mut [V3], skeleton: &Skeleton, influences: &[[(u16, f32); 4]], posture: f32) {
    if posture == 0.0 || influences.len() != positions.len() {
        return;
    }
    // Typed values may be far past the slider; more than this folds the body.
    let posture = posture.clamp(-3.0, 2.5);
    struct Map {
        head: V3,
        new_head: V3,
        sin: f32,
        cos: f32,
        degrees: f32,
    }
    impl Map {
        fn apply(&self, p: V3) -> V3 {
            let (y, z) = (p[1] - self.head[1], p[2] - self.head[2]);
            [p[0] - self.head[0] + self.new_head[0], self.new_head[1] + y * self.cos - z * self.sin, self.new_head[2] + y * self.sin + z * self.cos]
        }
    }
    let mut maps: Vec<Map> = Vec::with_capacity(skeleton.bones.len());
    for b in &skeleton.bones {
        let (new_head, inherited) = match b.parent {
            Some(p) => (maps[p].apply(b.head), maps[p].degrees),
            None => (b.head, 0.0),
        };
        let degrees = lean(&b.name, posture).unwrap_or(inherited);
        let (sin, cos) = degrees.to_radians().sin_cos();
        maps.push(Map { head: b.head, new_head, sin, cos, degrees });
    }
    for (p, inf) in positions.iter_mut().zip(influences) {
        let total: f32 = inf.iter().map(|x| x.1.max(0.0)).sum();
        if total <= 0.0 {
            continue;
        }
        let mut out = [0.0f32; 3];
        for &(b, w) in inf.iter().filter(|x| x.1 > 0.0) {
            let q = maps[b as usize].apply(*p);
            for k in 0..3 {
                out[k] += q[k] * w / total;
            }
        }
        *p = out;
    }
}
