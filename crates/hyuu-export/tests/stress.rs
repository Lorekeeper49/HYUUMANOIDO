//! Many unusual characters through the exporter: whatever validation accepts
//! has to come out as a sound scene. Shape only (no pictures), so it's quick.

use std::sync::OnceLock;

use hyuu_core::color::Rgb;
use hyuu_core::fantasy::{WingStyle, Wings};
use hyuu_core::library::builtin_presets;
use hyuu_core::morph::MorphModel;
use hyuu_core::random::{randomize, RandomizeOptions};
use hyuu_core::{CharacterSpec, ValidatedSpec};
use hyuu_export::pose::{pose, rotation_between};
use hyuu_export::{build_scene, gltf, ExportOptions, Scene};

fn model() -> &'static MorphModel {
    static MODEL: OnceLock<MorphModel> = OnceLock::new();
    MODEL.get_or_init(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/public/assets/realistic.hyab");
        MorphModel::from_bytes(&std::fs::read(&path).expect("asset pack built")).expect("pack loads")
    })
}

const SHAPE: ExportOptions = ExportOptions { texture_size: 0, lods: 0, rig: true, blendshapes: false };

fn scene(spec: &ValidatedSpec) -> Scene {
    build_scene(model(), spec, &SHAPE).unwrap()
}

/// Everything a program reading the export relies on.
fn sound(s: &Scene, what: &str) {
    let sk = s.skeleton.as_ref().expect("skeleton");
    let mut names = std::collections::HashSet::new();
    for (i, b) in sk.bones.iter().enumerate() {
        assert!(names.insert(&b.name), "{what}: bone {} is there twice", b.name);
        assert!(b.parent.is_none_or(|p| p < i), "{what}: {} comes before its parent", b.name);
        assert!(i == 0 || b.parent.is_some(), "{what}: {} has no parent", b.name);
        assert!(b.head.iter().chain(&b.tail).chain(b.rotation.iter().flatten()).all(|v| v.is_finite()), "{what}: {} isn't finite", b.name);
    }
    for m in &s.meshes {
        let (n, at) = (m.positions.len(), format!("{what}: {}", m.name));
        assert!(n > 0 && !m.indices.is_empty(), "{at} is empty");
        assert_eq!((m.normals.len(), m.uvs.len(), m.skin.len()), (n, n, n), "{at}");
        assert_eq!(m.indices.len() % 3, 0, "{at}");
        assert!(m.indices.iter().all(|i| (*i as usize) < n), "{at}: index out of range");
        assert!(m.positions.iter().flatten().all(|v| v.is_finite()), "{at}: position");
        assert!(m.uvs.iter().flatten().all(|v| v.is_finite()), "{at}: uv");
        for v in &m.normals {
            let l = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            assert!((l - 1.0).abs() < 0.02, "{at}: normal {v:?}");
        }
        for inf in &m.skin {
            assert!((inf.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-3, "{at}: weights {inf:?}");
            assert!(inf.iter().all(|x| x.1 >= 0.0 && (x.0 as usize) < sk.bones.len()), "{at}: weights {inf:?}");
        }
        assert!(m.material < s.materials.len(), "{at}: material");
    }
}

fn edited(edit: impl FnOnce(&mut CharacterSpec)) -> ValidatedSpec {
    let mut s = CharacterSpec::default();
    edit(&mut s);
    s.validate().expect("valid").0
}

#[test]
fn random_characters_are_sound() {
    let presets = builtin_presets();
    for seed in 0..40u32 {
        let o = RandomizeOptions { seed, fantasy: true, outfit: seed % 2 == 0, from_presets: seed % 3 == 0, amount: [0.5, 1.0, 3.0][seed as usize % 3], ..Default::default() };
        let s = randomize(&CharacterSpec::default(), &o, Some(model().pack()), &presets);
        assert_eq!(s, randomize(&CharacterSpec::default(), &o, Some(model().pack()), &presets), "seed {seed} isn't repeatable");
        let v = s.validate().unwrap_or_else(|e| panic!("seed {seed}: {e}")).0;
        assert!(!v.spec().privates.enabled, "seed {seed}");
        let sc = scene(&v);
        sound(&sc, &format!("seed {seed}"));
        let glb = gltf::to_glb(&sc);
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
    }
}

#[test]
fn wings_are_sound_at_their_limits() {
    let set: [(&str, fn(&mut Wings, f32), &[f32]); 6] = [
        ("size", |w, v| w.size = v, &[0.0, 1e-4, 100.0]),
        ("length", |w, v| w.length = v, &[0.0, 1e-4, 100.0]),
        ("width", |w, v| w.width = v, &[0.0, 1e-4, 100.0]),
        ("spread", |w, v| w.spread = v, &[-100.0, 0.0, 100.0]),
        ("lift", |w, v| w.lift = v, &[-100.0, 100.0]),
        ("placement", |w, v| w.placement = v, &[0.0, 1.0]),
    ];
    for style in [WingStyle::Feathered, WingStyle::Bat, WingStyle::Butterfly, WingStyle::Dragonfly] {
        for (name, apply, values) in &set {
            for &v in *values {
                let mut w = Wings { style, color: Some(Rgb([200, 30, 90])), ..Wings::default() };
                apply(&mut w, v);
                let what = format!("{style:?} wings, {name} {v}");
                let sc = scene(&edited(|s| s.fantasy.wings = Some(w)));
                sound(&sc, &what);
            }
        }
    }
}

#[test]
fn beards_are_sound_at_their_limits() {
    for (style, _) in hyuu_core::beard::STYLES {
        for (length, density, age) in [(0.0, 1.0, 30.0), (1.0, 1.0, 30.0), (100.0, 1.0, 30.0), (-100.0, 1.0, 30.0), (0.5, 100.0, 30.0), (0.5, 1e-3, 30.0), (0.5, 1.0, 12.1), (0.5, 1.0, 5.0)] {
            let v = edited(|s| {
                s.global.age_years = age;
                s.hair.facial.style = Some(style.to_string());
                (s.hair.facial.length, s.hair.facial.density) = (length, density);
            });
            let what = format!("{style}, length {length}, density {density}, age {age}");
            let sc = scene(&v);
            sound(&sc, &what);
            let beard = sc.meshes.iter().find(|m| m.name == "Beard");
            assert_eq!(beard.is_some(), age > 12.0, "{what}");
            assert!(beard.is_none_or(|b| b.positions.len() < 400_000), "{what}: {} vertices", beard.unwrap().positions.len());
        }
    }
}

#[test]
fn posing_moves_the_ik_helpers_with_the_limbs() {
    let mut sc = scene(&edited(|s| s.fantasy.wings = Some(Wings::default())));
    assert!(pose(&mut sc, |name, dir| match name {
        "thigh_l" => Some(rotation_between(dir, [0.6, -0.5, 0.6])),
        "upperarm_r" => Some(rotation_between(dir, [-1.0, 0.3, 0.0])),
        _ => None,
    }));
    sound(&sc, "posed");
    let sk = sc.skeleton.as_ref().unwrap();
    for (helper, bone) in [("ik_foot_l", "foot_l"), ("ik_foot_r", "foot_r"), ("ik_hand_l", "hand_l"), ("ik_hand_r", "hand_r"), ("ik_hand_gun", "hand_r")] {
        let at = |n: &str| sk.bones[sk.index(n).unwrap()].head;
        let far = (0..3).map(|k| (at(helper)[k] - at(bone)[k]).abs()).fold(0.0, f32::max);
        assert!(far < 1e-4, "{helper} is {far} m from {bone}");
    }
}
