//! Skeletons and face shapes.
//!
//! Two skeletons come from MakeHuman's default rig (stored in the asset pack):
//! - the full rig (163 bones with face bones), used only to bake face
//!   expressions into blendshapes;
//! - the exported skeleton, named and arranged like Unreal Engine 5's
//!   mannequin (`root`, `pelvis`, `spine_01`..`spine_05`, `upperarm_l`...),
//!   plus `jaw` and `eye_l`/`eye_r`. Its weights are MakeHuman's, with each
//!   MakeHuman bone merged into the exported bone it belongs to.
//!
//! Joints are means of base-mesh vertices, so both skeletons follow every
//! morph and the exact height.

use crate::assets::{AssetPack, RigAssets};

pub type V3 = [f32; 3];
/// Row-major 3×3 matrix, `m[row][col]`.
pub type M3 = [[f32; 3]; 3];

const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f32) -> V3 {
    a.map(|v| v * k)
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
fn normalize(a: V3) -> Option<V3> {
    let l = len(a);
    (l > 1e-9).then(|| scale(a, 1.0 / l))
}
fn mat_mul(a: M3, b: M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}
fn mat_vec(m: M3, v: V3) -> V3 {
    std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}
pub fn transpose(m: M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}

/// Rotation matrix of a unit quaternion (x, y, z, w).
pub fn quat_to_mat(q: [f32; 4]) -> M3 {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Unit quaternion (x, y, z, w) of a rotation matrix.
pub fn mat_to_quat(m: M3) -> [f32; 4] {
    let tr = m[0][0] + m[1][1] + m[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    };
    let n = (q.iter().map(|v| v * v).sum::<f32>()).sqrt().max(1e-12);
    let q = q.map(|v| v / n);
    if q[3] < 0.0 { q.map(|v| -v) } else { q }
}

/// `q` raised to the power `t` (a fraction of the rotation, same axis).
fn quat_pow(q: [f32; 4], t: f32) -> [f32; 4] {
    let w = q[3].clamp(-1.0, 1.0);
    let half = w.acos();
    let s = half.sin();
    if s.abs() < 1e-7 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let axis = [q[0] / s, q[1] / s, q[2] / s];
    let (s2, c2) = (half * t).sin_cos();
    [axis[0] * s2, axis[1] * s2, axis[2] * s2, c2]
}

/// Every joint of the rig for a body (each joint is the mean of its vertices).
pub fn joint_positions(rig: &RigAssets, positions: &[V3]) -> Vec<V3> {
    rig.joints
        .iter()
        .map(|vs| {
            let s = vs.iter().fold([0.0; 3], |acc, &v| add(acc, positions[v as usize]));
            scale(s, 1.0 / vs.len() as f32)
        })
        .collect()
}

// ------------------------------------------------------------ exported skeleton

/// One bone of the exported skeleton.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub head: V3,
    pub tail: V3,
    /// World rotation of the bone's frame; columns are its X, Y (from head to
    /// tail) and Z axes.
    pub rotation: M3,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Skeleton {
    /// Parents come before their children.
    pub bones: Vec<Bone>,
}

impl Skeleton {
    pub fn index(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    /// Translation and rotation (x, y, z, w) relative to the parent bone.
    pub fn local(&self, i: usize) -> (V3, [f32; 4]) {
        let b = &self.bones[i];
        match b.parent {
            None => (b.head, mat_to_quat(b.rotation)),
            Some(p) => {
                let pb = &self.bones[p];
                let inv = transpose(pb.rotation);
                (mat_vec(inv, sub(b.head, pb.head)), mat_to_quat(mat_mul(inv, b.rotation)))
            }
        }
    }

    /// The inverse of the bone's rest transform, column-major 4×4 (glTF order).
    pub fn inverse_bind(&self, i: usize) -> [f32; 16] {
        let b = &self.bones[i];
        let r = transpose(b.rotation);
        let t = mat_vec(r, b.head).map(|v| -v);
        [r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2], r[2][2], 0.0, t[0], t[1], t[2], 1.0]
    }

    /// The bone's rest transform, row-major 4×4 with the translation in the
    /// last row (USD order).
    pub fn world_row_major(&self, i: usize) -> [[f64; 4]; 4] {
        let b = &self.bones[i];
        let m = b.rotation;
        let c = |r: usize, c: usize| m[r][c] as f64;
        [
            [c(0, 0), c(1, 0), c(2, 0), 0.0],
            [c(0, 1), c(1, 1), c(2, 1), 0.0],
            [c(0, 2), c(1, 2), c(2, 2), 0.0],
            [b.head[0] as f64, b.head[1] as f64, b.head[2] as f64, 1.0],
        ]
    }
}

#[derive(Clone, Copy)]
enum Anchor {
    Origin,
    Joint,
}

struct Def {
    name: String,
    parent: Option<String>,
    head: (Anchor, String),
    tail: Option<(Anchor, String)>,
    /// MakeHuman bone whose weights (and descendants') land here, and whose plane sets the roll.
    mh: Option<String>,
}

/// The exported skeleton's layout. Side-specific names use `{s}` for the
/// MakeHuman side (`L`/`R`) and `{u}` for the UE side (`l`/`r`).
fn layout() -> Vec<Def> {
    let mut defs = Vec::new();
    let mut add = |name: String, parent: Option<String>, head: (&'static str, String), tail: Option<(&'static str, String)>, mh: Option<String>| {
        let anchor = |(kind, joint): (&'static str, String)| match kind {
            "origin" => (Anchor::Origin, joint),
            _ => (Anchor::Joint, joint),
        };
        defs.push(Def { name, parent, head: anchor(head), tail: tail.map(anchor), mh });
    };
    let s = |x: &str| Some(x.to_string());
    let j = |b: &str, end: &str| ("j", format!("{b}____{end}"));
    let o = || ("origin", String::new());

    add("root".into(), None, o(), None, None);
    add("pelvis".into(), s("root"), j("root", "head"), Some(j("spine05", "head")), s("root"));
    for k in 1..=5 {
        let mh = format!("spine0{}", 6 - k);
        let parent = if k == 1 { "pelvis".to_string() } else { format!("spine_0{}", k - 1) };
        add(format!("spine_0{k}"), Some(parent), j(&mh, "head"), Some(j(&mh, "tail")), Some(mh));
    }
    add("neck_01".into(), s("spine_05"), j("neck01", "head"), Some(j("neck01", "tail")), s("neck01"));
    add("neck_02".into(), s("neck_01"), j("neck02", "head"), Some(j("neck03", "tail")), s("neck02"));
    add("head".into(), s("neck_02"), j("head", "head"), Some(j("head", "tail")), s("head"));
    add("jaw".into(), s("head"), j("jaw", "head"), Some(j("jaw", "tail")), s("jaw"));
    for (side, ue) in [("L", "l"), ("R", "r")] {
        let n = |base: &str| format!("{base}_{ue}");
        let m = |base: &str| format!("{base}.{side}");
        add(n("eye"), s("head"), j(&m("eye"), "head"), Some(j(&m("eye"), "tail")), Some(m("eye")));
        add(n("clavicle"), s("spine_05"), j(&m("clavicle"), "head"), Some(j(&m("clavicle"), "tail")), Some(m("clavicle")));
        add(n("upperarm"), Some(n("clavicle")), j(&m("upperarm01"), "head"), Some(j(&m("upperarm02"), "tail")), Some(m("upperarm01")));
        add(n("lowerarm"), Some(n("upperarm")), j(&m("lowerarm01"), "head"), Some(j(&m("lowerarm02"), "tail")), Some(m("lowerarm01")));
        add(n("hand"), Some(n("lowerarm")), j(&m("wrist"), "head"), Some(j(&m("wrist"), "tail")), Some(m("wrist")));
        for k in 1..=3 {
            let parent = if k == 1 { n("hand") } else { n(&format!("thumb_0{}", k - 1)) };
            let mh = m(&format!("finger1-{k}"));
            add(n(&format!("thumb_0{k}")), Some(parent), j(&mh, "head"), Some(j(&mh, "tail")), Some(mh));
        }
        for (f, finger) in ["index", "middle", "ring", "pinky"].into_iter().enumerate() {
            let meta = m(&format!("metacarpal{}", f + 1));
            let meta_ue = n(&format!("{finger}_metacarpal"));
            add(meta_ue.clone(), Some(n("hand")), j(&meta, "head"), Some(j(&meta, "tail")), Some(meta));
            for k in 1..=3 {
                let parent = if k == 1 { meta_ue.clone() } else { n(&format!("{finger}_0{}", k - 1)) };
                let mh = m(&format!("finger{}-{k}", f + 2));
                add(n(&format!("{finger}_0{k}")), Some(parent), j(&mh, "head"), Some(j(&mh, "tail")), Some(mh));
            }
        }
        add(n("thigh"), s("pelvis"), j(&m("upperleg01"), "head"), Some(j(&m("upperleg02"), "tail")), Some(m("upperleg01")));
        add(n("calf"), Some(n("thigh")), j(&m("lowerleg01"), "head"), Some(j(&m("lowerleg02"), "tail")), Some(m("lowerleg01")));
        add(n("foot"), Some(n("calf")), j(&m("foot"), "head"), Some(j(&m("foot"), "tail")), Some(m("foot")));
        // The toes are one bone in the mannequin; their weights are merged by name below.
        add(n("ball"), Some(n("foot")), j(&m("foot"), "tail"), Some(j(&m("toe3-3"), "tail")), None);
    }
    // Unweighted IK helper bones, as in the mannequin.
    add("ik_foot_root".into(), s("root"), o(), None, None);
    add("ik_foot_l".into(), s("ik_foot_root"), j("foot.L", "head"), None, None);
    add("ik_foot_r".into(), s("ik_foot_root"), j("foot.R", "head"), None, None);
    add("ik_hand_root".into(), s("root"), o(), None, None);
    add("ik_hand_gun".into(), s("ik_hand_root"), j("wrist.R", "head"), None, None);
    add("ik_hand_l".into(), s("ik_hand_gun"), j("wrist.L", "head"), None, None);
    add("ik_hand_r".into(), s("ik_hand_gun"), j("wrist.R", "head"), None, None);
    defs
}

/// Joint index by name (`bone____head` / `bone____tail`), via the bones that use it.
fn joint_by_name(rig: &RigAssets, name: &str) -> Option<u32> {
    let (bone, end) = name.split_once("____")?;
    let b = rig.bones.iter().find(|b| b.name == bone)?;
    Some(if end == "head" { b.head } else { b.tail })
}

/// Bone frame: Y from head to tail, X from the roll plane's normal (or world X).
pub fn frame(head: V3, tail: V3, plane_normal: Option<V3>) -> M3 {
    let Some(y) = normalize(sub(tail, head)) else { return IDENTITY };
    let pick = |v: V3| normalize(sub(v, scale(y, dot(v, y))));
    let x = plane_normal.and_then(pick).or_else(|| pick([1.0, 0.0, 0.0])).or_else(|| pick([0.0, 0.0, 1.0])).unwrap_or([1.0, 0.0, 0.0]);
    let z = cross(x, y);
    [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]]
}

/// The exported skeleton for a body (`positions`: every base-mesh vertex of the evaluated body).
pub fn ue_skeleton(pack: &AssetPack, positions: &[V3]) -> Skeleton {
    let rig = &pack.rig;
    let joints = joint_positions(rig, positions);
    let at = |(a, name): &(Anchor, String)| -> Option<V3> {
        match a {
            Anchor::Origin => Some([0.0; 3]),
            Anchor::Joint => joint_by_name(rig, name).map(|j| joints[j as usize]),
        }
    };
    let mut bones: Vec<Bone> = Vec::new();
    for d in layout() {
        let Some(head) = at(&d.head) else { continue };
        let tail = d.tail.as_ref().and_then(at).unwrap_or(add(head, [0.0, 0.1, 0.0]));
        let normal = d.mh.as_ref().and_then(|mh| rig.bones.iter().find(|b| &b.name == mh)).and_then(|b| b.plane).and_then(|p| {
            let [a, b, c] = p.map(|j| joints[j as usize]);
            normalize(cross(sub(b, a), sub(c, b)))
        });
        let rotation = if d.tail.is_none() { IDENTITY } else { frame(head, tail, normal) };
        let parent = d.parent.as_ref().and_then(|p| bones.iter().position(|b| &b.name == p));
        bones.push(Bone { name: d.name, parent, head, tail, rotation });
    }
    Skeleton { bones }
}

/// Up to four (bone, weight) influences per base-mesh vertex for the exported
/// skeleton, weights summing to 1. Unweighted vertices go to `pelvis`.
pub fn ue_weights(pack: &AssetPack, skeleton: &Skeleton) -> Vec<[(u16, f32); 4]> {
    let rig = &pack.rig;
    let defs = layout();
    // MakeHuman bone -> exported bone.
    let mut target: Vec<Option<usize>> = vec![None; rig.bones.len()];
    for (i, b) in rig.bones.iter().enumerate() {
        if let Some(d) = defs.iter().find(|d| d.mh.as_deref() == Some(b.name.as_str())) {
            target[i] = skeleton.index(&d.name);
        } else if let Some(side) = b.name.strip_prefix("toe").and_then(|r| r.rsplit_once('.')).map(|(_, s)| s) {
            target[i] = skeleton.index(&format!("ball_{}", side.to_lowercase()));
        }
    }
    // Everything else follows its nearest mapped ancestor (parents come first).
    for i in 0..rig.bones.len() {
        if target[i].is_none() {
            target[i] = rig.bones[i].parent.and_then(|p| target[p as usize]);
        }
    }
    let pelvis = skeleton.index("pelvis").unwrap_or(0) as u16;
    rig.weights
        .iter()
        .map(|ws| {
            let mut acc: Vec<(u16, f32)> = Vec::new();
            for &(b, w) in ws {
                if let Some(t) = target[b as usize] {
                    match acc.iter_mut().find(|a| a.0 == t as u16) {
                        Some(a) => a.1 += w,
                        None => acc.push((t as u16, w)),
                    }
                }
            }
            acc.sort_by(|a, b| b.1.total_cmp(&a.1));
            acc.truncate(4);
            let total: f32 = acc.iter().map(|a| a.1).sum();
            let mut out = [(0u16, 0f32); 4];
            if total <= 0.0 {
                out[0] = (pelvis, 1.0);
            } else {
                for (k, a) in acc.iter().enumerate() {
                    out[k] = (a.0, a.1 / total);
                }
            }
            out
        })
        .collect()
}

// ------------------------------------------------------------ face shapes

/// Deltas from posing the full MakeHuman rig with `rotations` (each scaled by
/// its weight): one entry per base-mesh vertex.
fn pose_deltas(rig: &RigAssets, joints: &[V3], positions: &[V3], terms: &[(&[(u16, [f32; 4])], f32)]) -> Vec<V3> {
    let n = rig.bones.len();
    let mut local = vec![IDENTITY; n];
    for (rots, w) in terms {
        for &(b, q) in rots.iter() {
            local[b as usize] = mat_mul(local[b as usize], quat_to_mat(quat_pow(q, *w)));
        }
    }
    let heads: Vec<V3> = rig.bones.iter().map(|b| joints[b.head as usize]).collect();
    let mut rot = vec![IDENTITY; n];
    let mut pos = vec![[0.0; 3]; n];
    let mut moved = vec![false; n];
    for (i, b) in rig.bones.iter().enumerate() {
        match b.parent {
            None => {
                rot[i] = local[i];
                pos[i] = heads[i];
                moved[i] = local[i] != IDENTITY;
            }
            Some(p) => {
                let p = p as usize;
                rot[i] = mat_mul(rot[p], local[i]);
                pos[i] = add(mat_vec(rot[p], sub(heads[i], heads[p])), pos[p]);
                moved[i] = moved[p] || local[i] != IDENTITY;
            }
        }
    }
    positions
        .iter()
        .zip(&rig.weights)
        .map(|(&v, ws)| {
            if !ws.iter().any(|&(b, _)| moved[b as usize]) {
                return [0.0; 3];
            }
            let mut out = [0.0; 3];
            for &(b, w) in ws {
                let b = b as usize;
                let p = add(mat_vec(rot[b], sub(v, heads[b])), pos[b]);
                out = add(out, scale(p, w));
            }
            sub(out, v)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Both,
    /// Character's left (+X).
    Left,
    Right,
}

/// ARKit's 52 face blendshapes as mixes of MakeHuman's face pose units.
/// `Left` in both naming schemes is the character's own left.
fn arkit_recipes() -> Vec<(String, Vec<(&'static str, f32, Side)>)> {
    use Side::*;
    let mut out: Vec<(String, Vec<(&'static str, f32, Side)>)> = Vec::new();
    for (ar, mh) in [("Left", "Left"), ("Right", "Right")] {
        // Looking "in" turns the eye toward the nose, which is toward the other side.
        let pick = |a: &'static str, b: &'static str| if mh == "Left" { a } else { b };
        out.push((format!("eyeBlink{ar}"), vec![(pick("LeftUpperLidClosed", "RightUpperLidClosed"), 1.0, Both)]));
        out.push((format!("eyeLookDown{ar}"), vec![(pick("LeftEyeDown", "RightEyeDown"), 1.0, Both)]));
        out.push((format!("eyeLookIn{ar}"), vec![(pick("LeftEyeturnRight", "RightEyeturnLeft"), 1.0, Both)]));
        out.push((format!("eyeLookOut{ar}"), vec![(pick("LeftEyeturnLeft", "RightEyeturnRight"), 1.0, Both)]));
        out.push((format!("eyeLookUp{ar}"), vec![(pick("LeftEyeUp", "RightEyeUp"), 1.0, Both)]));
        out.push((format!("eyeSquint{ar}"), vec![(pick("LeftLowerLidUp", "RightLowerLidUp"), 0.8, Both), (pick("LeftCheekUp", "RightCheekUp"), 0.3, Both)]));
        out.push((format!("eyeWide{ar}"), vec![(pick("LeftUpperLidOpen", "RightUpperLidOpen"), 1.0, Both)]));
    }
    out.push(("jawForward".into(), vec![("ChinForward", 1.0, Both)]));
    out.push(("jawLeft".into(), vec![("ChinLeft", 1.0, Both)]));
    out.push(("jawRight".into(), vec![("ChinRight", 1.0, Both)]));
    out.push(("jawOpen".into(), vec![("JawDrop", 1.0, Both)]));
    out.push(("mouthClose".into(), vec![("lowerLipUp", 0.7, Both), ("lowerLipForward", 0.2, Both)]));
    out.push(("mouthFunnel".into(), vec![("LipsKiss", 0.6, Both), ("JawDrop", 0.12, Both), ("UpperLipForward", 0.3, Both), ("lowerLipForward", 0.3, Both)]));
    out.push(("mouthPucker".into(), vec![("LipsKiss", 1.0, Both)]));
    out.push(("mouthLeft".into(), vec![("MouthMoveLeft", 1.0, Both)]));
    out.push(("mouthRight".into(), vec![("MouthMoveRight", 1.0, Both)]));
    for (ar, mh, side) in [("Left", "Left", Left), ("Right", "Right", Right)] {
        let u = |kind: &str| -> &'static str {
            match (mh, kind) {
                ("Left", "up") => "MouthLeftPullUp",
                ("Left", "down") => "MouthLeftPullDown",
                ("Left", "side") => "MouthLeftPullSide",
                ("Left", "platysma") => "MouthLeftPlatysma",
                (_, "up") => "MouthRightPullUp",
                (_, "down") => "MouthRightPullDown",
                (_, "side") => "MouthRightPullSide",
                _ => "MouthRightPlatysma",
            }
        };
        out.push((format!("mouthSmile{ar}"), vec![(u("up"), 1.0, Both)]));
        out.push((format!("mouthFrown{ar}"), vec![(u("down"), 1.0, Both)]));
        out.push((format!("mouthDimple{ar}"), vec![(u("side"), 0.6, Both)]));
        out.push((format!("mouthStretch{ar}"), vec![(u("platysma"), 1.0, Both)]));
        out.push((format!("mouthPress{ar}"), vec![("UpperLipStretched", 0.5, side), ("lowerLipUp", 0.3, side)]));
        out.push((format!("mouthLowerDown{ar}"), vec![("lowerLipDown", 1.0, side)]));
        out.push((format!("mouthUpperUp{ar}"), vec![("UpperLipUp", 1.0, side)]));
    }
    out.push(("mouthRollLower".into(), vec![("lowerLipBackward", 1.0, Both)]));
    out.push(("mouthRollUpper".into(), vec![("UpperLipBackward", 1.0, Both)]));
    out.push(("mouthShrugLower".into(), vec![("lowerLipUp", 0.8, Both)]));
    out.push(("mouthShrugUpper".into(), vec![("UpperLipUp", 0.5, Both)]));
    out.push(("browDownLeft".into(), vec![("LeftBrowDown", 1.0, Both)]));
    out.push(("browDownRight".into(), vec![("RightBrowDown", 1.0, Both)]));
    out.push(("browInnerUp".into(), vec![("LeftInnerBrowUp", 1.0, Both), ("RightInnerBrowUp", 1.0, Both)]));
    out.push(("browOuterUpLeft".into(), vec![("LeftOuterBrowUp", 1.0, Both)]));
    out.push(("browOuterUpRight".into(), vec![("RightOuterBrowUp", 1.0, Both)]));
    out.push(("cheekPuff".into(), vec![("CheeksPump", 1.0, Both)]));
    out.push(("cheekSquintLeft".into(), vec![("LeftCheekUp", 1.0, Both)]));
    out.push(("cheekSquintRight".into(), vec![("RightCheekUp", 1.0, Both)]));
    out.push(("noseSneerLeft".into(), vec![("NoseWrinkler", 1.0, Left), ("UpperLipUp", 0.3, Left)]));
    out.push(("noseSneerRight".into(), vec![("NoseWrinkler", 1.0, Right), ("UpperLipUp", 0.3, Right)]));
    out.push(("tongueOut".into(), vec![("TongueOut", 1.0, Both)]));
    out
}

/// A face blendshape: sparse offsets (metres) of base-mesh vertices.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceShape {
    pub name: String,
    pub deltas: Vec<(u32, V3)>,
}

/// Bakes the 52 ARKit face blendshapes for a body. `positions` is every
/// base-mesh vertex of the evaluated body. Empty if the pack has no rig.
pub fn face_shapes(pack: &AssetPack, positions: &[V3]) -> Vec<FaceShape> {
    let rig = &pack.rig;
    if rig.bones.is_empty() || rig.weights.len() != positions.len() {
        return Vec::new();
    }
    let joints = joint_positions(rig, positions);
    let unit = |name: &str| rig.face_units.iter().find(|u| u.name == name);
    arkit_recipes()
        .into_iter()
        .map(|(name, terms)| {
            let mut total = vec![[0f32; 3]; positions.len()];
            for (unit_name, w, side) in terms {
                let Some(u) = unit(unit_name) else { continue };
                let d = pose_deltas(rig, &joints, positions, &[(&u.rotations, w)]);
                for (i, (t, dv)) in total.iter_mut().zip(d).enumerate() {
                    let x = positions[i][0];
                    let k = match side {
                        Side::Both => 1.0,
                        Side::Left => smoothstep(-0.004, 0.004, x),
                        Side::Right => 1.0 - smoothstep(-0.004, 0.004, x),
                    };
                    *t = add(*t, scale(dv, k));
                }
            }
            let deltas = total.into_iter().enumerate().filter(|(_, d)| len(*d) > 1e-6).map(|(i, d)| (i as u32, d)).collect();
            FaceShape { name, deltas }
        })
        .collect()
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Names of the face blendshapes [`face_shapes`] produces, in order.
pub fn face_shape_names() -> Vec<String> {
    arkit_recipes().into_iter().map(|r| r.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quaternions_round_trip() {
        let q = [0.1f32, -0.3, 0.2, 0.9];
        let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
        let q = q.map(|v| v / n);
        let back = mat_to_quat(quat_to_mat(q));
        assert!(q.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-5), "{q:?} {back:?}");
        let half = quat_pow(q, 0.5);
        let twice = mat_mul(quat_to_mat(half), quat_to_mat(half));
        let full = quat_to_mat(q);
        assert!((0..3).all(|r| (0..3).all(|c| (twice[r][c] - full[r][c]).abs() < 1e-5)));
    }

    #[test]
    fn frames_point_y_along_the_bone_and_are_orthonormal() {
        let m = frame([0.0, 1.0, 0.0], [0.3, 1.0, 0.1], Some([0.0, 0.0, 1.0]));
        let col = |c: usize| [m[0][c], m[1][c], m[2][c]];
        let y = col(1);
        assert!((dot(y, normalize([0.3, 0.0, 0.1]).unwrap()) - 1.0).abs() < 1e-6);
        for a in 0..3 {
            for b in 0..3 {
                let d = dot(col(a), col(b));
                assert!((d - if a == b { 1.0 } else { 0.0 }).abs() < 1e-5);
            }
        }
        assert!((dot(cross(col(0), col(1)), col(2)) - 1.0).abs() < 1e-5, "right-handed");
    }

    #[test]
    fn arkit_set_is_complete() {
        let names = face_shape_names();
        assert_eq!(names.len(), 52);
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 52, "no duplicates");
        for n in ["eyeBlinkLeft", "jawOpen", "mouthSmileRight", "browInnerUp", "tongueOut", "noseSneerLeft"] {
            assert!(names.iter().any(|x| x == n), "{n}");
        }
    }
}
