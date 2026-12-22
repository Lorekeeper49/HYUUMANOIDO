//! Posing the export scene with its rig: every mesh, blendshape and bone follows.

use hyuu_core::rig::{Skeleton, M3, V3};

use crate::scene::{Scene, SceneMesh};

pub const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn normalize(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    a.map(|v| v / l)
}
pub fn mat_vec(m: M3, v: V3) -> V3 {
    std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}
pub fn mat_mul(a: M3, b: M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

/// The shortest rotation taking direction `from` onto direction `to`.
pub fn rotation_between(from: V3, to: V3) -> M3 {
    let (f, t) = (normalize(from), normalize(to));
    let c = dot(f, t);
    let v = cross(f, t);
    if c < -0.9999 {
        // Opposite: half a turn about any perpendicular axis.
        let axis = normalize(if f[0].abs() < 0.9 { cross(f, [1.0, 0.0, 0.0]) } else { cross(f, [0.0, 1.0, 0.0]) });
        return std::array::from_fn(|r| std::array::from_fn(|col| 2.0 * axis[r] * axis[col] - if r == col { 1.0 } else { 0.0 }));
    }
    let k = 1.0 / (1.0 + c);
    let vx: M3 = [[0.0, -v[2], v[1]], [v[2], 0.0, -v[0]], [-v[1], v[0], 0.0]];
    let vx2 = mat_mul(vx, vx);
    std::array::from_fn(|r| std::array::from_fn(|col| IDENTITY[r][col] + vx[r][col] + vx2[r][col] * k))
}

/// A rigid transform: `p' = r·p + t`.
#[derive(Clone, Copy)]
pub struct Xf {
    pub r: M3,
    pub t: V3,
}

impl Xf {
    pub const ID: Xf = Xf { r: IDENTITY, t: [0.0; 3] };
    pub fn apply(&self, p: V3) -> V3 {
        add(mat_vec(self.r, p), self.t)
    }
}

/// Turn by `angle` radians about the unit vector `k`.
pub fn turn_about(k: V3, angle: f32) -> M3 {
    let (s, c) = angle.sin_cos();
    let q = 1.0 - c;
    [
        [c + k[0] * k[0] * q, k[0] * k[1] * q - k[2] * s, k[0] * k[2] * q + k[1] * s],
        [k[1] * k[0] * q + k[2] * s, c + k[1] * k[1] * q, k[1] * k[2] * q - k[0] * s],
        [k[2] * k[0] * q - k[1] * s, k[2] * k[1] * q + k[0] * s, c + k[2] * k[2] * q],
    ]
}

/// Where a bone points: a hand at its middle finger, others at their tails.
fn aim_point(sk: &Skeleton, i: usize) -> V3 {
    let b = &sk.bones[i];
    match b.name.strip_prefix("hand_") {
        Some(side) => sk.index(&format!("middle_01_{side}")).map(|m| sk.bones[m].head).unwrap_or(b.tail),
        None => b.tail,
    }
}

/// How each bone moves: `turn` gets a bone's name and the direction it points
/// in once its parents have moved, and returns the extra turn it makes (in
/// world axes), if any.
pub fn transforms(sk: &Skeleton, turn: impl Fn(&str, V3) -> Option<M3>) -> Vec<Xf> {
    let mut xf = vec![Xf::ID; sk.bones.len()];
    for i in 0..sk.bones.len() {
        let b = &sk.bones[i];
        let parent = b.parent.map(|p| xf[p]).unwrap_or(Xf::ID);
        let dir = mat_vec(parent.r, sub(aim_point(sk, i), b.head));
        xf[i] = match turn(&b.name, dir) {
            Some(d) => {
                let joint = parent.apply(b.head);
                Xf { r: mat_mul(d, parent.r), t: add(mat_vec(d, sub(parent.t, joint)), joint) }
            }
            None => parent,
        };
    }
    xf
}

/// Moves a skinned mesh with the bones (positions, normals and blendshapes).
pub fn apply_to_mesh(mesh: &mut SceneMesh, xf: &[Xf]) {
    if mesh.skin.is_empty() {
        return;
    }
    let blend_r = |inf: &[(u16, f32); 4], v: V3| -> V3 {
        let mut out = [0.0; 3];
        for &(b, w) in inf {
            if w > 0.0 {
                let p = mat_vec(xf[b as usize].r, v);
                out = add(out, p.map(|x| x * w));
            }
        }
        out
    };
    for (i, inf) in mesh.skin.iter().enumerate() {
        let mut p = [0.0; 3];
        for &(b, w) in inf {
            if w > 0.0 {
                p = add(p, xf[b as usize].apply(mesh.positions[i]).map(|x| x * w));
            }
        }
        mesh.positions[i] = p;
        mesh.normals[i] = normalize(blend_r(inf, mesh.normals[i]));
    }
    for morph in &mut mesh.morphs {
        for (v, d) in &mut morph.deltas {
            *d = blend_r(&mesh.skin[*v as usize], *d);
        }
    }
}

/// The skeleton after `xf`.
pub fn posed_skeleton(sk: &Skeleton, xf: &[Xf]) -> Skeleton {
    let mut posed = Skeleton { bones: sk.bones.clone() };
    for (i, b) in posed.bones.iter_mut().enumerate() {
        let parent = b.parent.map(|p| xf[p]).unwrap_or(Xf::ID);
        b.head = parent.apply(b.head);
        b.tail = xf[i].apply(b.tail);
        b.rotation = mat_mul(xf[i].r, b.rotation);
    }
    // The IK helpers sit on the hands and feet.
    for (helper, bone) in [("ik_hand_gun", "hand_r"), ("ik_hand_r", "hand_r"), ("ik_hand_l", "hand_l"), ("ik_foot_l", "foot_l"), ("ik_foot_r", "foot_r")] {
        if let (Some(h), Some(src)) = (posed.index(helper), posed.index(bone)) {
            posed.bones[h].head = posed.bones[src].head;
            posed.bones[h].tail = posed.bones[src].tail;
        }
    }
    posed
}

/// Poses the whole scene (see [`transforms`]). Returns false without a rig.
pub fn pose(scene: &mut Scene, turn: impl Fn(&str, V3) -> Option<M3>) -> bool {
    let Some(sk) = scene.skeleton.take() else { return false };
    let xf = transforms(&sk, turn);
    for mesh in &mut scene.meshes {
        apply_to_mesh(mesh, &xf);
    }
    scene.skeleton = Some(posed_skeleton(&sk, &xf));
    true
}
