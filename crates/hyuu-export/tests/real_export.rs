//! Exports from the real asset pack (build it first with
//! `cargo run --release -p import-makehuman -- --fetch`).

use std::sync::OnceLock;

use hyuu_core::morph::MorphModel;
use hyuu_core::spec::{ExportFormat, TextureResolution};
use hyuu_core::{CharacterSpec, ValidatedSpec};
use hyuu_export::{build_scene, gltf, simplified, ExportOptions};

fn model() -> &'static MorphModel {
    static MODEL: OnceLock<MorphModel> = OnceLock::new();
    MODEL.get_or_init(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/public/assets/realistic.hyab");
        MorphModel::from_bytes(&std::fs::read(&path).expect("asset pack built")).expect("pack loads")
    })
}

fn spec(edit: impl FnOnce(&mut CharacterSpec)) -> ValidatedSpec {
    let mut s = CharacterSpec::default();
    s.output.texture_resolution = TextureResolution::K1;
    edit(&mut s);
    s.validate().expect("valid").0
}

fn out_dir(name: &str) -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn scene_has_rig_blendshapes_and_textures() {
    let sp = spec(|s| {
        s.surface.details.scars.push(hyuu_core::spec::Decal { image: "builtin:scar_line".into(), uv_center: [0.3, 0.6], scale: 0.08, rotation_deg: 20.0, opacity: 1.0 });
    });
    let scene = build_scene(model(), &sp, &ExportOptions::from_spec(&sp)).unwrap();
    let sk = scene.skeleton.as_ref().expect("skeleton");
    assert!(sk.bones.len() >= 60, "{} bones", sk.bones.len());
    let names: Vec<&str> = scene.meshes.iter().map(|m| m.name.as_str()).collect();
    for n in ["Body", "Eyes", "Teeth", "Tongue", "Eyebrows", "Eyelashes", "Hair"] {
        assert!(names.contains(&n), "{n} missing from {names:?}");
    }
    let body = &scene.meshes[0];
    assert_eq!(body.morphs.len(), 52, "body has every ARKit shape");
    assert_eq!(body.skin.len(), body.positions.len());
    for inf in scene.meshes.iter().flat_map(|m| &m.skin) {
        let s: f32 = inf.iter().map(|x| x.1).sum();
        assert!((s - 1.0).abs() < 1e-3);
        assert!(inf.iter().all(|x| (x.0 as usize) < sk.bones.len()));
    }
    let lashes = scene.meshes.iter().find(|m| m.name == "Eyelashes").unwrap();
    assert!(lashes.morphs.iter().any(|m| m.name == "eyeBlinkLeft"), "eyelashes follow blinks");
    let eyes = scene.meshes.iter().find(|m| m.name == "Eyes").unwrap();
    assert!(eyes.morphs.iter().any(|m| m.name == "eyeLookUpRight"), "eyes follow gaze shapes");
    assert!(scene.images.iter().any(|i| i.name == "body_normal"));
    let height = body.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max) - body.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    assert!((height - 1.70).abs() < 0.002, "height {height}");

    let lod = simplified(&scene, 0.25);
    let tris = |s: &hyuu_export::Scene| s.meshes.iter().map(|m| m.indices.len() / 3).sum::<usize>();
    assert!(tris(&lod) < tris(&scene) * 6 / 10, "LOD reduces triangles: {} -> {}", tris(&scene), tris(&lod));
    assert!(lod.meshes[0].morphs.len() >= 50);

    let glb = gltf::to_glb(&scene);
    assert_eq!(&glb[..4], b"glTF");
    assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
    std::fs::write(out_dir("glb").join("character.glb"), &glb).unwrap();
}

#[test]
fn no_rig_means_no_skin_or_shapes() {
    let sp = spec(|s| {
        s.output.rig = false;
        s.output.face_blendshapes = false;
    });
    let scene = build_scene(model(), &sp, &ExportOptions::from_spec(&sp)).unwrap();
    assert!(scene.skeleton.is_none());
    assert!(scene.meshes.iter().all(|m| m.skin.is_empty() && m.morphs.is_empty()));
}

#[test]
fn writes_text_formats_with_shared_textures() {
    let sp = spec(|s| s.output.lod_count = 1);
    let dir = out_dir("text_formats");
    let report = hyuu_export::export(model(), &sp, &dir, "hero", &[ExportFormat::Gltf, ExportFormat::Obj, ExportFormat::Usd, ExportFormat::Vrm], None).unwrap();
    for f in ["hero.gltf", "hero.bin", "hero_LOD1.gltf", "hero.obj", "hero.mtl", "hero_LOD1.obj", "hero.usda", "hero_LOD1.usda", "hero_body_color.png"] {
        assert!(dir.join(f).is_file(), "{f} missing");
    }
    assert!(!dir.join("hero_LOD1_body_color.png").exists(), "LODs share textures");
    assert!(report.files.contains(&dir.join("hero.vrm")), "{report:?}");
    let usda = std::fs::read_to_string(dir.join("hero.usda")).unwrap();
    assert!(usda.contains("def Skeleton") && usda.contains("def BlendShape \"jawOpen\"") && usda.contains("UsdPreviewSurface"));
}

/// Needs Blender: cargo test -p hyuu-export --test real_export -- --ignored --nocapture
#[test]
#[ignore]
fn fbx_and_blend_through_blender() {
    let blender = hyuu_export::blender::find_blender().expect("Blender installed");
    let sp = spec(|s| s.output.lod_count = 1);
    let dir = out_dir("blender");
    let report = hyuu_export::export(model(), &sp, &dir, "hero", &[ExportFormat::Fbx, ExportFormat::Blend], Some(&blender)).unwrap();
    println!("{report:#?}");
    for f in ["hero.fbx", "hero_LOD1.fbx", "hero.blend"] {
        assert!(dir.join(f).is_file(), "{f} missing");
    }
    let check = hyuu_export::blender::run_bridge(&blender, &[], &[dir.join("hero.fbx"), dir.join("hero.blend")], &dir.join("work")).unwrap();
    println!("{}", serde_json::to_string_pretty(&check).unwrap());
    for r in &check {
        assert_eq!(r["ok"], true, "{r}");
        let got = &r["reimported"];
        assert!(got["bones"].as_u64().unwrap() >= 60, "{got}");
        assert_eq!(got["shape_keys"]["Body"].as_u64(), Some(52), "{got}");
        assert!(got["materials"].as_array().unwrap().iter().any(|m| m == "Skin"), "{got}");
        let mats = got["materials"].as_array().unwrap();
        assert!(mats.iter().all(|m| !m.as_str().unwrap().contains('.')), "material names are unique: {got}");
        assert!(got["meshes"].as_array().unwrap().iter().all(|m| ["Body", "Eyes", "Teeth", "Tongue", "Eyebrows", "Eyelashes", "Hair"].contains(&m.as_str().unwrap())), "{got}");
        assert!((got["height"].as_f64().unwrap() - 1.70).abs() < 0.01, "{got}");
    }
}

/// Reads the JSON chunk of a GLB.
fn glb_json(bytes: &[u8]) -> serde_json::Value {
    assert_eq!(&bytes[0..4], b"glTF");
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).unwrap()
}

#[test]
fn vrm_is_a_t_posed_humanoid_with_expressions_and_mtoon() {
    let sp = spec(|s| {
        s.style = hyuu_core::style::builtin(hyuu_core::style::ANIME_PRESET).unwrap();
        s.output.rig = false; // VRM turns it on by itself
        s.output.lod_count = 0;
        s.output.author = "Tester".into();
    });
    let dir = out_dir("vrm");
    let report = hyuu_export::export(model(), &sp, &dir, "anime", &[ExportFormat::Vrm], None).unwrap();
    let path = dir.join("anime.vrm");
    assert!(report.files.contains(&path), "{report:?}");
    let doc = glb_json(&std::fs::read(&path).unwrap());
    let vrm = &doc["extensions"]["VRMC_vrm"];
    assert_eq!(vrm["specVersion"], "1.0");
    assert_eq!(vrm["meta"]["authors"][0], "Tester");
    let bones = vrm["humanoid"]["humanBones"].as_object().unwrap();
    for b in ["hips", "spine", "chest", "neck", "head", "leftUpperArm", "rightHand", "leftUpperLeg", "rightFoot", "leftEye", "leftIndexProximal", "rightThumbDistal"] {
        assert!(bones.contains_key(b), "{b} missing");
    }
    // Every node is unrotated, and the arms are straight out: shoulder, elbow
    // and wrist at the same height, the wrists far apart.
    let nodes = doc["nodes"].as_array().unwrap();
    assert!(nodes.iter().all(|n| n.get("rotation").map_or(true, |q| (q[3].as_f64().unwrap() - 1.0).abs() < 1e-6)));
    let parent: std::collections::HashMap<usize, usize> = nodes.iter().enumerate().flat_map(|(i, n)| n["children"].as_array().into_iter().flatten().map(move |c| (c.as_u64().unwrap() as usize, i))).collect();
    let world = |mut i: usize| {
        let mut p = [0.0f64; 3];
        loop {
            if let Some(t) = nodes[i]["translation"].as_array() {
                for k in 0..3 {
                    p[k] += t[k].as_f64().unwrap();
                }
            }
            match parent.get(&i) {
                Some(&q) => i = q,
                None => return p,
            }
        }
    };
    let at = |name: &str| world(bones[name]["node"].as_u64().unwrap() as usize);
    let (s, e, w) = (at("leftUpperArm"), at("leftLowerArm"), at("leftHand"));
    assert!((s[1] - e[1]).abs() < 0.01 && (s[1] - w[1]).abs() < 0.01, "arm not level: {s:?} {e:?} {w:?}");
    assert!(w[0] > e[0] && e[0] > s[0], "left arm points to +X");
    assert!(at("rightHand")[0] < -0.6, "right hand out to -X");
    let preset = vrm["expressions"]["preset"].as_object().unwrap();
    for e in ["blink", "aa", "ih", "ou", "ee", "oh", "happy", "angry", "sad", "relaxed", "surprised"] {
        assert!(preset.contains_key(e), "{e} missing");
    }
    assert!(doc["extensionsUsed"].as_array().unwrap().iter().any(|x| x == "VRMC_materials_mtoon"));
    let skin = doc["materials"].as_array().unwrap().iter().find(|m| m["name"] == "Skin").unwrap();
    assert!(skin["extensions"]["VRMC_materials_mtoon"]["outlineWidthFactor"].as_f64().unwrap() > 0.0);
    // Keep a copy for checking in other tools.
    let keep = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("anime_check.vrm");
    std::fs::copy(&path, keep).unwrap();
}

#[test]
fn realistic_vrm_has_no_mtoon() {
    let sp = spec(|s| s.output.lod_count = 0);
    let dir = out_dir("vrm_real");
    hyuu_export::export(model(), &sp, &dir, "real", &[ExportFormat::Vrm], None).unwrap();
    let doc = glb_json(&std::fs::read(dir.join("real.vrm")).unwrap());
    assert_eq!(doc["extensionsUsed"], serde_json::json!(["VRMC_vrm"]));
}

/// Needs Blender: cargo test -p hyuu-export --test real_export -- --ignored --nocapture
#[test]
#[ignore]
fn toon_style_blend_has_cel_shading_and_outline() {
    let blender = hyuu_export::blender::find_blender().expect("Blender installed");
    let sp = spec(|s| {
        s.style = hyuu_core::style::builtin(hyuu_core::style::ANIME_PRESET).unwrap();
        s.output.lod_count = 0;
    });
    let dir = out_dir("blender_toon");
    let report = hyuu_export::export(model(), &sp, &dir, "toon", &[ExportFormat::Blend, ExportFormat::Fbx], Some(&blender)).unwrap();
    println!("{report:#?}");
    assert!(report.notes.iter().any(|n| n.contains("toon material in Unreal")), "{report:?}");
    let check = hyuu_export::blender::run_bridge(&blender, &[], &[dir.join("toon.blend"), dir.join("toon.fbx")], &dir.join("work")).unwrap();
    println!("{}", serde_json::to_string_pretty(&check).unwrap());
    let blend = &check[0]["reimported"];
    let toon: Vec<&str> = blend["toon_materials"].as_array().unwrap().iter().map(|m| m.as_str().unwrap()).collect();
    assert!(toon.contains(&"Skin") && toon.iter().any(|m| m.starts_with("Hair")), "{blend}");
    assert_eq!(blend["outline"], true, "{blend}");
    assert!(blend["materials"].as_array().unwrap().iter().any(|m| m == "Outline"), "{blend}");
    assert_eq!(blend["shape_keys"]["Body"].as_u64(), Some(52), "{blend}");
    let fbx = &check[1]["reimported"];
    assert_eq!(fbx["outline"], false, "{fbx}");
    assert!((fbx["height"].as_f64().unwrap() - 1.70).abs() < 0.01, "{fbx}");
}

#[test]
fn fantasy_parts_export_skinned_with_tail_bones() {
    use hyuu_core::fantasy::*;
    let sp = spec(|s| {
        s.output.lod_count = 1;
        s.fantasy.horns = Some(Horns { style: HornStyle::Ram, ..Default::default() });
        s.fantasy.tail = Some(Tail { style: TailStyle::Demon, ..Default::default() });
        s.fantasy.crest = Some(Crest::default());
    });
    let scene = hyuu_export::scene::build_scene(model(), &sp, &hyuu_export::scene::ExportOptions::from_spec(&sp)).unwrap();
    let sk = scene.skeleton.as_ref().unwrap();
    let tail: Vec<usize> = (1..=5).map(|i| sk.index(&format!("tail_{i:02}")).expect("tail bone")).collect();
    assert_eq!(sk.bones[tail[0]].parent, sk.index("pelvis"));
    assert_eq!(sk.bones[tail[4]].parent, Some(tail[3]));
    let head = sk.index("head").unwrap() as u16;
    for name in ["Horns", "Tail", "Crest"] {
        let m = scene.meshes.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("{name} missing"));
        assert_eq!(m.skin.len(), m.positions.len());
        assert!(scene.materials[m.material].base_color.is_none());
        match name {
            "Tail" => assert!(m.skin.iter().all(|w| tail.contains(&(w[0].0 as usize)))),
            _ => assert!(m.skin.iter().all(|w| w[0].0 == head && w[0].1 > 0.5), "{name} not on the head"),
        }
    }
    let dir = out_dir("fantasy");
    let report = hyuu_export::export(model(), &sp, &dir, "demon", &[ExportFormat::Glb, ExportFormat::Vrm], None).unwrap();
    let doc = glb_json(&std::fs::read(dir.join("demon.glb")).unwrap());
    let names: Vec<&str> = doc["meshes"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Horns") && names.contains(&"Tail"), "{names:?}");
    assert!(doc["nodes"].as_array().unwrap().iter().any(|n| n["name"] == "tail_05"));
    assert!(report.files.contains(&dir.join("demon.vrm")), "{report:?}");
    let _ = std::fs::copy(dir.join("demon.glb"), std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("fantasy_check.glb"));
}
