//! Poses: where the limbs point and how the back and head turn.

use hyuu_core::random::Rng;
use hyuu_core::rig::{Skeleton, V3};
use hyuu_export::pose::{rotation_between, transforms, turn_about, Xf};
use serde::{Deserialize, Serialize};

/// A pose of the exported skeleton, in the character's own axes (+X its left,
/// +Y up, +Z the way it faces).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    /// Bones and the direction they point in.
    pub aim: Vec<(String, V3)>,
    /// Bones and an extra turn: unit axis, radians.
    pub turn: Vec<(String, V3, f32)>,
}

impl Pose {
    /// How every bone moves.
    pub fn transforms(&self, sk: &Skeleton) -> Vec<Xf> {
        transforms(sk, |name, dir| {
            if let Some((_, want)) = self.aim.iter().find(|a| a.0 == name) {
                return Some(rotation_between(dir, *want));
            }
            self.turn.iter().find(|t| t.0 == name).map(|(_, axis, angle)| turn_about(*axis, *angle))
        })
    }

    fn aim_at(&mut self, bone: String, dir: V3) {
        self.aim.push((bone, dir));
    }
}

/// A direction from angles: `out` from hanging down (0) to straight out (90°)
/// and up (180°), and `forward` swings it to the front. `side` is 1 for the
/// left limb and -1 for the right.
pub fn limb(side: f32, out: f32, forward: f32) -> V3 {
    let (so, co) = out.sin_cos();
    let (sf, cf) = forward.sin_cos();
    [side * so * cf, -co, so * sf]
}

fn rad(d: f32) -> f32 {
    d.to_radians()
}

/// A random everyday pose: standing, mostly, with the arms anywhere people
/// put them in drawings and photos.
pub fn random(rng: &mut Rng) -> Pose {
    let mut p = Pose::default();
    let both = rng.chance(0.55);
    let first = arm(rng);
    for (side, u) in [(1.0f32, "l"), (-1.0, "r")] {
        let a = if side > 0.0 || both { first } else { arm(rng) };
        let mut jig = |v: f32| v + rng.normal(4.0);
        let (out, forward, elbow, inward) = (jig(a[0]), jig(a[1]), jig(a[2]).max(2.0), jig(a[3]));
        let upper = limb(side, rad(out.max(6.0)), rad(forward));
        // The elbow bends towards the front (inward 0) or across the body (90).
        let hinge = [-side * rad(inward).sin(), 0.35 * rad(inward).sin(), rad(inward).cos()];
        let fore = bend(upper, hinge, rad(elbow));
        p.aim_at(format!("upperarm_{u}"), upper);
        p.aim_at(format!("lowerarm_{u}"), fore);
        let hand: V3 = [fore[0] + rng.normal(0.12), fore[1] + rng.normal(0.12), fore[2] + rng.normal(0.12)];
        p.aim_at(format!("hand_{u}"), hand);
    }
    // Fingers a little curled, about the character's own side axis.
    let curl = rng.range(0.0, 0.7);
    for u in ["l", "r"] {
        for f in ["index", "middle", "ring", "pinky"] {
            for k in 1..=3 {
                // Curl towards the palm, which faces the body.
                let s = if u == "l" { 1.0 } else { -1.0 };
                p.turn.push((format!("{f}_0{k}_{u}"), [0.0, 0.0, 1.0], -s * curl * 0.5));
            }
        }
    }
    let widest = if rng.chance(0.25) { 28.0 } else { 9.0 };
    let wide = rng.range(1.0, widest);
    let step = if rng.chance(0.3) { rng.range(8.0, 40.0) } else { 0.0 };
    for (side, u) in [(1.0f32, "l"), (-1.0, "r")] {
        let ahead = side * step * if rng.chance(0.5) { 1.0 } else { 0.6 } + rng.normal(3.0);
        let thigh = [side * rad(wide).sin(), -1.0, rad(ahead).tan()];
        let knee = rng.range(0.0, if step > 0.0 { 45.0 } else { 10.0 }) * if ahead < 0.0 { 1.0 } else { 0.5 };
        p.aim_at(format!("thigh_{u}"), thigh);
        p.aim_at(format!("calf_{u}"), bend(thigh, [0.0, -0.05, -1.0], rad(knee)));
    }
    let (lean, side, twist) = (rad(rng.normal(3.5)), rad(rng.normal(3.0)), rad(rng.normal(6.0)));
    for bone in ["spine_01", "spine_02", "spine_03", "spine_04"] {
        let v = [lean / 4.0, twist / 4.0, side / 4.0];
        p.turn.push(axis_turn(bone, v));
    }
    let head = if rng.chance(0.6) { 6.0 } else { 18.0 };
    let (nod, look, tilt) = (rad(rng.normal(head * 0.5)), rad(rng.normal(head)), rad(rng.normal(head * 0.4)));
    for bone in ["neck_01", "head"] {
        p.turn.push(axis_turn(bone, [nod / 2.0, look / 2.0, tilt / 2.0]));
    }
    p
}

fn axis_turn(bone: &str, v: V3) -> (String, V3, f32) {
    let angle = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    (bone.to_string(), v.map(|x| x / angle), angle)
}

/// Bends direction `d` towards `to` by `angle`.
pub fn bend(d: V3, to: V3, angle: f32) -> V3 {
    let unit = |v: V3| {
        let l = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        v.map(|x| x / l)
    };
    let d = unit(d);
    let k: f32 = (0..3).map(|i| d[i] * to[i]).sum();
    let side = unit(std::array::from_fn(|i| to[i] - d[i] * k));
    let (s, c) = angle.sin_cos();
    std::array::from_fn(|i| d[i] * c + side[i] * s)
}

/// Out from the body, swing to the front, elbow bend, and whether the elbow
/// bends across the body; degrees.
fn arm(rng: &mut Rng) -> [f32; 4] {
    match (rng.unit() * 100.0) as u32 {
        // Hanging.
        0..=34 => [rng.range(6.0, 22.0), rng.range(-10.0, 20.0), rng.range(3.0, 28.0), 10.0],
        // A-pose and T-pose, as on model sheets.
        35..=54 => [rng.range(28.0, 60.0), rng.range(-5.0, 5.0), rng.range(2.0, 14.0), 0.0],
        55..=64 => [rng.range(78.0, 95.0), rng.range(-5.0, 5.0), rng.range(2.0, 10.0), 0.0],
        // Hands on the hips.
        65..=74 => [rng.range(38.0, 58.0), rng.range(-20.0, 5.0), rng.range(80.0, 110.0), rng.range(75.0, 95.0)],
        // Crossed or held in front.
        75..=84 => [rng.range(12.0, 32.0), rng.range(15.0, 60.0), rng.range(60.0, 110.0), rng.range(35.0, 80.0)],
        // Reaching forward.
        85..=91 => [rng.range(40.0, 90.0), rng.range(50.0, 85.0), rng.range(5.0, 60.0), 20.0],
        // Raised.
        _ => [rng.range(100.0, 150.0), rng.range(0.0, 30.0), rng.range(5.0, 70.0), 0.0],
    }
}
