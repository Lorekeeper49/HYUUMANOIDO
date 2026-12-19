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
    assert!(report.notes.iter().any(|n| n.contains("VRM")));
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
