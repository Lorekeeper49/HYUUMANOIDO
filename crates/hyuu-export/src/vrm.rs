//! VRM 1.0 writer (`.vrm`, a GLB with the `VRMC_vrm` extension).
//!
//! VRM wants the model in a T-pose facing +Z, with a humanoid bone map. The
//! export scene is in MakeHuman's A-pose, so the arms are first posed
//! straight out to the sides with the rig (body, parts, blendshapes and the
//! skeleton all follow), and every bone is written without rotation, as
//! most VRM tools expect. Face blendshapes become VRM expressions (blink,
//! visemes, emotions), and toon styles get `VRMC_materials_mtoon`.

use serde_json::{json, Value};

use hyuu_core::rig::{Skeleton, M3, V3};
use hyuu_core::style::ResolvedLook;

use crate::gltf::{document_with_layout, glb_bytes, Images};
use crate::scene::Scene;

/// What the VRM `meta` block says about the model.
#[derive(Debug, Clone, PartialEq)]
pub struct VrmMeta {
    pub name: String,
    pub author: String,
}

const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn normalize(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    a.map(|v| v / l)
}
fn mat_vec(m: M3, v: V3) -> V3 {
    std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}
fn mat_mul(a: M3, b: M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

/// The shortest rotation taking direction `from` onto direction `to`.
fn rotation_between(from: V3, to: V3) -> M3 {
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
struct Xf {
    r: M3,
    t: V3,
}

impl Xf {
    const ID: Xf = Xf { r: IDENTITY, t: [0.0; 3] };
    fn apply(&self, p: V3) -> V3 {
        add(mat_vec(self.r, p), self.t)
    }
}

/// Where each arm bone should point in the T-pose (the character's left is +X).
fn t_pose_direction(name: &str) -> Option<V3> {
    match name {
        "upperarm_l" | "lowerarm_l" | "hand_l" => Some([1.0, 0.0, 0.0]),
        "upperarm_r" | "lowerarm_r" | "hand_r" => Some([-1.0, 0.0, 0.0]),
        _ => None,
    }
}

/// Poses the scene's arms straight out to the sides. Returns false without a rig.
pub fn t_pose(scene: &mut Scene) -> bool {
    let Some(sk) = scene.skeleton.clone() else { return false };
    let n = sk.bones.len();
    let mut xf = vec![Xf::ID; n];
    for i in 0..n {
        let b = &sk.bones[i];
        let parent = b.parent.map(|p| xf[p]).unwrap_or(Xf::ID);
        let joint = parent.apply(b.head);
        let mut own = parent;
        if let Some(want) = t_pose_direction(&b.name) {
            // A hand points at its middle finger; arm bones at their tails.
            let aim = if b.name.starts_with("hand_") {
                let side = &b.name[5..];
                sk.index(&format!("middle_01_{side}")).map(|m| sk.bones[m].head).unwrap_or(b.tail)
            } else {
                b.tail
            };
            let dir = mat_vec(parent.r, sub(aim, b.head));
            let d = rotation_between(dir, want);
            own = Xf { r: mat_mul(d, parent.r), t: add(mat_vec(d, sub(parent.t, joint)), joint) };
        }
        xf[i] = own;
    }

    for mesh in &mut scene.meshes {
        if mesh.skin.is_empty() {
            continue;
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

    let mut posed = Skeleton { bones: sk.bones.clone() };
    for (i, b) in posed.bones.iter_mut().enumerate() {
        let own = xf[i];
        let parent = b.parent.map(|p| xf[p]).unwrap_or(Xf::ID);
        b.head = parent.apply(b.head);
        b.tail = own.apply(b.tail);
        b.rotation = IDENTITY;
    }
    // The IK helpers sit on the hands.
    for (helper, hand) in [("ik_hand_gun", "hand_r"), ("ik_hand_r", "hand_r"), ("ik_hand_l", "hand_l")] {
        if let (Some(h), Some(src)) = (posed.index(helper), posed.index(hand)) {
            posed.bones[h].head = posed.bones[src].head;
            posed.bones[h].tail = posed.bones[src].tail;
        }
    }
    scene.skeleton = Some(posed);
    true
}

/// VRM humanoid bone name for each mannequin bone.
fn humanoid(name: &str) -> Option<String> {
    let fixed = match name {
        "pelvis" => "hips",
        "spine_01" => "spine",
        "spine_03" => "chest",
        "spine_05" => "upperChest",
        "neck_01" => "neck",
        "head" => "head",
        "jaw" => "jaw",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed.to_string());
    }
    let (base, side) = name.rsplit_once('_')?;
    let side = match side {
        "l" => "left",
        "r" => "right",
        _ => return None,
    };
    let part = match base {
        "eye" => "Eye",
        "clavicle" => "Shoulder",
        "upperarm" => "UpperArm",
        "lowerarm" => "LowerArm",
        "hand" => "Hand",
        "thigh" => "UpperLeg",
        "calf" => "LowerLeg",
        "foot" => "Foot",
        "ball" => "Toes",
        "thumb_01" => "ThumbMetacarpal",
        "thumb_02" => "ThumbProximal",
        "thumb_03" => "ThumbDistal",
        _ => {
            let (finger, k) = base.rsplit_once('_')?;
            let finger = match finger {
                "index" => "Index",
                "middle" => "Middle",
                "ring" => "Ring",
                "pinky" => "Little",
                _ => return None,
            };
            let joint = match k {
                "01" => "Proximal",
                "02" => "Intermediate",
                "03" => "Distal",
                _ => return None,
            };
            return Some(format!("{side}{finger}{joint}"));
        }
    };
    Some(format!("{side}{part}"))
}

/// VRM preset expressions from the ARKit face shapes: (preset, [(shape, weight)]).
const EXPRESSIONS: &[(&str, &[(&str, f32)])] = &[
    ("happy", &[("mouthSmileLeft", 1.0), ("mouthSmileRight", 1.0), ("cheekSquintLeft", 0.6), ("cheekSquintRight", 0.6), ("eyeSquintLeft", 0.4), ("eyeSquintRight", 0.4)]),
    ("angry", &[("browDownLeft", 1.0), ("browDownRight", 1.0), ("mouthFrownLeft", 0.6), ("mouthFrownRight", 0.6), ("noseSneerLeft", 0.4), ("noseSneerRight", 0.4)]),
    ("sad", &[("browInnerUp", 1.0), ("mouthFrownLeft", 0.8), ("mouthFrownRight", 0.8), ("mouthShrugLower", 0.3)]),
    ("relaxed", &[("mouthSmileLeft", 0.4), ("mouthSmileRight", 0.4), ("eyeBlinkLeft", 0.25), ("eyeBlinkRight", 0.25)]),
    ("surprised", &[("browInnerUp", 1.0), ("browOuterUpLeft", 1.0), ("browOuterUpRight", 1.0), ("eyeWideLeft", 1.0), ("eyeWideRight", 1.0), ("jawOpen", 0.4)]),
    ("aa", &[("jawOpen", 0.9)]),
    ("ih", &[("jawOpen", 0.25), ("mouthStretchLeft", 0.6), ("mouthStretchRight", 0.6)]),
    ("ou", &[("mouthPucker", 1.0), ("jawOpen", 0.2)]),
    ("ee", &[("jawOpen", 0.15), ("mouthStretchLeft", 0.5), ("mouthStretchRight", 0.5), ("mouthSmileLeft", 0.3), ("mouthSmileRight", 0.3)]),
    ("oh", &[("mouthFunnel", 0.9), ("jawOpen", 0.45)]),
    ("blink", &[("eyeBlinkLeft", 1.0), ("eyeBlinkRight", 1.0)]),
    ("blinkLeft", &[("eyeBlinkLeft", 1.0)]),
    ("blinkRight", &[("eyeBlinkRight", 1.0)]),
];

/// `VRMC_materials_mtoon` for one material in a toon style.
fn mtoon(look: &ResolvedLook, base_texture: Option<usize>, base: [f32; 4], outline: Option<f32>) -> Value {
    let t = look.shadow_tone;
    let mut m = json!({
        "specVersion": "1.0",
        "transparentWithZWrite": false,
        "renderQueueOffsetNumber": 0,
        "shadeColorFactor": [base[0] * t, base[1] * t * 0.9, base[2] * t * 0.94],
        "shadingShiftFactor": 0.1,
        "shadingToonyFactor": (1.0 - look.shadow_softness * 0.5).clamp(0.0, 1.0),
        "giEqualizationFactor": 0.9,
        "matcapFactor": [0.0, 0.0, 0.0],
        "parametricRimColorFactor": [0.0, 0.0, 0.0],
        "rimLightingMixFactor": 1.0,
        "outlineWidthMode": "none",
        "outlineWidthFactor": 0.0,
        "outlineColorFactor": look.outline_color.map(hyuu_core::surface::srgb_to_linear),
        "outlineLightingMixFactor": 1.0,
    });
    if let Some(i) = base_texture {
        m["shadeMultiplyTexture"] = json!({ "index": i });
    }
    if let Some(w) = outline.filter(|w| *w > 0.0) {
        m["outlineWidthMode"] = json!("worldCoordinates");
        m["outlineWidthFactor"] = json!(w);
    }
    m
}

/// The scene as a VRM 1.0 file. Needs the rig (the humanoid map comes from it).
pub fn to_vrm(scene: &Scene, look: &ResolvedLook, height_m: f32, meta: &VrmMeta) -> Result<Vec<u8>, String> {
    let mut scene = scene.clone();
    if !t_pose(&mut scene) {
        return Err("VRM needs the rig: turn on \"Rig\" in the output settings".into());
    }
    let sk = scene.skeleton.clone().expect("posed above");
    let (mut doc, bin, layout) = document_with_layout(&scene, Images::Embedded);

    // Humanoid bones.
    let mut bones = serde_json::Map::new();
    for (i, b) in sk.bones.iter().enumerate() {
        if let Some(h) = humanoid(&b.name) {
            bones.insert(h, json!({ "node": layout.bone_nodes[i] }));
        }
    }
    for required in ["hips", "spine", "head", "leftUpperArm", "leftLowerArm", "leftHand", "rightUpperArm", "rightLowerArm", "rightHand", "leftUpperLeg", "leftLowerLeg", "leftFoot", "rightUpperLeg", "rightLowerLeg", "rightFoot"] {
        if !bones.contains_key(required) {
            return Err(format!("VRM: the rig has no bone for \"{required}\""));
        }
    }

    // Expressions bind to every mesh that has the shapes.
    let mut preset = serde_json::Map::new();
    for (name, parts) in EXPRESSIONS {
        let mut binds = Vec::new();
        for &(shape, weight) in *parts {
            for (mi, mesh) in scene.meshes.iter().enumerate() {
                if let Some(k) = mesh.morphs.iter().position(|m| m.name == shape) {
                    binds.push(json!({ "node": layout.mesh_nodes[mi], "index": k, "weight": weight }));
                }
            }
        }
        if binds.is_empty() {
            continue;
        }
        let blinks = name.starts_with("blink");
        let mut e = json!({ "morphTargetBinds": binds, "isBinary": false, "overrideBlink": "none", "overrideLookAt": "none", "overrideMouth": "none" });
        if !blinks && ["happy", "angry", "sad", "relaxed", "surprised"].contains(name) {
            // Emotions close the eyes partly on their own; blinking on top looks broken.
            e["overrideBlink"] = json!("blend");
        }
        preset.insert(name.to_string(), e);
    }

    // Eyes look around with their bones.
    let head = sk.index("head").map(|i| sk.bones[i].head).unwrap_or([0.0; 3]);
    let eyes: Vec<V3> = ["eye_l", "eye_r"].iter().filter_map(|n| sk.index(n)).map(|i| sk.bones[i].head).collect();
    let eye_mid = if eyes.is_empty() { head } else { eyes.iter().fold([0.0; 3], |a, e| add(a, e.map(|v| v / eyes.len() as f32))) };
    let range = |scale: f32| json!({ "inputMaxValue": 90.0, "outputScale": scale });

    let vrm = json!({
        "specVersion": "1.0",
        "meta": {
            "name": meta.name,
            "version": "1.0",
            "authors": [if meta.author.trim().is_empty() { "Unknown".to_string() } else { meta.author.trim().to_string() }],
            "licenseUrl": "https://vrm.dev/licenses/1.0/",
            "avatarPermission": "onlyAuthor",
            "allowExcessivelyViolentUsage": false,
            "allowExcessivelySexualUsage": false,
            "commercialUsage": "personalNonProfit",
            "allowPoliticalOrReligiousUsage": false,
            "allowAntisocialOrHateUsage": false,
            "creditNotation": "required",
            "allowRedistribution": false,
            "modification": "prohibited",
            "otherLicenseUrl": "",
        },
        "humanoid": { "humanBones": bones },
        "firstPerson": { "meshAnnotations": [] },
        "lookAt": {
            "offsetFromHeadBone": sub(eye_mid, head),
            "type": "bone",
            "rangeMapHorizontalInner": range(10.0),
            "rangeMapHorizontalOuter": range(10.0),
            "rangeMapVerticalDown": range(10.0),
            "rangeMapVerticalUp": range(10.0),
        },
        "expressions": { "preset": preset },
    });

    let mut used = vec![json!("VRMC_vrm")];
    if look.toon {
        used.push(json!("VRMC_materials_mtoon"));
        let outline = look.outline_mm / 1000.0 * (height_m / 1.7);
        for (mi, m) in scene.materials.iter().enumerate() {
            let tex = m.base_color;
            let ext = mtoon(look, tex, m.base_factor, (m.is_skin || m.is_cloth).then_some(outline));
            let gm = &mut doc["materials"][mi];
            gm["extensions"] = json!({ "VRMC_materials_mtoon": ext });
            // MToon draws its own shading; the PBR maps stay for viewers without it.
        }
    } else if scene.materials.iter().any(|m| m.sheen > 0.0) {
        used.push(json!(crate::gltf::SHEEN));
    }
    doc["extensionsUsed"] = json!(used);
    doc["extensions"] = json!({ "VRMC_vrm": vrm });
    Ok(glb_bytes(&doc, bin))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_between_maps_directions() {
        for (a, b) in [([0.0, -1.0, 0.2], [1.0, 0.0, 0.0]), ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]), ([0.3, 0.4, 0.5], [0.3, 0.4, 0.5])] {
            let r = rotation_between(a, b);
            let got = mat_vec(r, normalize(a));
            let want = normalize(b);
            assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-5), "{a:?} -> {got:?}");
        }
    }

    #[test]
    fn humanoid_names() {
        assert_eq!(humanoid("pelvis").as_deref(), Some("hips"));
        assert_eq!(humanoid("upperarm_l").as_deref(), Some("leftUpperArm"));
        assert_eq!(humanoid("pinky_02_r").as_deref(), Some("rightLittleIntermediate"));
        assert_eq!(humanoid("thumb_01_l").as_deref(), Some("leftThumbMetacarpal"));
        assert_eq!(humanoid("ball_r").as_deref(), Some("rightToes"));
        assert_eq!(humanoid("index_metacarpal_l"), None);
        assert_eq!(humanoid("ik_hand_l"), None);
        assert_eq!(humanoid("spine_02"), None);
    }
}
