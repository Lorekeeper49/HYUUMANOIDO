//! Exporters: GLB/glTF, OBJ, USD, VRM 1.0, and FBX/.blend through a headless
//! Blender bridge.
//!
//! [`export`] builds the character once ([`scene::build_scene`]), makes the
//! lower-detail versions, then writes every requested format into a folder.

pub mod blender;
pub mod gltf;
pub mod obj;
pub mod pose;
pub mod scene;
pub mod thumbnail;
pub mod usd;
pub mod vrm;

use std::path::{Path, PathBuf};

use hyuu_core::morph::MorphModel;
use hyuu_core::spec::ExportFormat;
use hyuu_core::ValidatedSpec;

pub use scene::{build_scene, build_scene_with, simplified, ExportOptions, GarmentLookup, Scene};

/// File extension for each format.
pub fn extension(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Glb => "glb",
        ExportFormat::Gltf => "gltf",
        ExportFormat::Obj => "obj",
        ExportFormat::Usd => "usda",
        ExportFormat::Vrm => "vrm",
        ExportFormat::Fbx => "fbx",
        ExportFormat::Blend => "blend",
    }
}

/// Formats written through the headless Blender bridge.
pub fn needs_blender(format: ExportFormat) -> bool {
    matches!(format, ExportFormat::Fbx | ExportFormat::Blend)
}

/// Triangle share of each LOD level (LOD1 = half of LOD0, and so on).
pub const LOD_RATIOS: [f32; 4] = [0.5, 0.25, 0.125, 0.0625];

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ExportReport {
    pub files: Vec<PathBuf>,
    /// Things the user should know (a format skipped, Blender missing...).
    pub notes: Vec<String>,
}

/// Turns a character name into a safe file stem.
pub fn file_stem(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let s = s.trim_matches('_').to_string();
    if s.is_empty() { "character".into() } else { s }
}

/// Writes the character in every format of `formats` into `dir` as
/// `<stem>.<ext>` (LODs as `<stem>_LOD1.<ext>`...). Textures are PNG files
/// next to them, except in GLB, FBX and .blend, which hold their own.
/// `blender` is needed for FBX and .blend.
pub fn export(
    model: &MorphModel,
    spec: &ValidatedSpec,
    dir: &Path,
    stem: &str,
    formats: &[ExportFormat],
    blender: Option<&blender::BlenderInstall>,
) -> Result<ExportReport, String> {
    export_with(model, spec, dir, stem, formats, blender, &|_| None)
}

/// [`export`], finding the character's own imported garments with `garments`.
pub fn export_with(
    model: &MorphModel,
    spec: &ValidatedSpec,
    dir: &Path,
    stem: &str,
    formats: &[ExportFormat],
    blender: Option<&blender::BlenderInstall>,
    garments: &GarmentLookup,
) -> Result<ExportReport, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    let opts = ExportOptions::from_spec(spec);
    let scene = build_scene_with(model, spec, &opts, garments)?;
    let lods: Vec<(String, Scene)> = LOD_RATIOS.iter().take(opts.lods as usize).enumerate().map(|(i, &r)| (format!("{stem}_LOD{}", i + 1), simplified(&scene, r))).collect();
    let mut report = ExportReport { notes: scene.notes.clone(), ..ExportReport::default() };
    let io = |e: std::io::Error| e.to_string();
    let write = |path: PathBuf, bytes: &[u8], report: &mut ExportReport| -> Result<(), String> {
        std::fs::write(&path, bytes).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        report.files.push(path);
        Ok(())
    };

    let mut bridge_jobs = Vec::new();
    // A folder of its own per export, so two exports at once can't collide.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = std::env::temp_dir().join(format!("hyuumanoido-export-{}-{n}", std::process::id()));
    for &format in formats {
        match format {
            ExportFormat::Glb => {
                write(dir.join(format!("{stem}.glb")), &gltf::to_glb(&scene), &mut report)?;
                for (s, lod) in &lods {
                    write(dir.join(format!("{s}.glb")), &gltf::to_glb(lod), &mut report)?;
                }
            }
            ExportFormat::Gltf => {
                report.files.extend(gltf::write_gltf(&scene, dir, stem, stem, true).map_err(io)?);
                for (s, lod) in &lods {
                    report.files.extend(gltf::write_gltf(lod, dir, s, stem, false).map_err(io)?);
                }
            }
            ExportFormat::Obj => {
                report.files.extend(obj::write_obj(&scene, dir, stem, stem, true).map_err(io)?);
                for (s, lod) in &lods {
                    report.files.extend(obj::write_obj(lod, dir, s, stem, false).map_err(io)?);
                }
                report.notes.push("OBJ holds the mesh and textures only (no skeleton or face blendshapes).".into());
            }
            ExportFormat::Usd => {
                report.files.extend(usd::write_usd(&scene, dir, stem, stem, true).map_err(io)?);
                for (s, lod) in &lods {
                    report.files.extend(usd::write_usd(lod, dir, s, stem, false).map_err(io)?);
                }
            }
            ExportFormat::Vrm => {
                // VRM is a humanoid format: it always gets the rig.
                let rigged;
                let source = if opts.rig {
                    &scene
                } else {
                    rigged = build_scene_with(model, spec, &ExportOptions { rig: true, ..opts }, garments)?;
                    report.notes.push("VRM always includes the rig (it needs the humanoid bones).".into());
                    &rigged
                };
                let s = spec.spec();
                let name = if s.name.trim().is_empty() || s.name == "Untitled" { stem.to_string() } else { scene.name.clone() };
                let meta = vrm::VrmMeta { name, author: s.output.author.clone() };
                let look = hyuu_core::style::look(s);
                write(dir.join(format!("{stem}.vrm")), &vrm::to_vrm(source, &look, s.global.height_cm as f32 / 100.0, &meta)?, &mut report)?;
                if !opts.blendshapes {
                    report.notes.push("VRM: face blendshapes are off, so the model has no expressions (blink, mouth shapes, emotions).".into());
                }
            }
            ExportFormat::Fbx | ExportFormat::Blend => {
                if blender.is_none() {
                    report.notes.push(format!("{} needs Blender, which wasn't found; it was skipped. Install Blender 4.2 or newer, or set HYUU_BLENDER to blender.exe.", extension(format).to_uppercase()));
                    continue;
                }
                std::fs::create_dir_all(&work).map_err(io)?;
                let ext = extension(format);
                let toon = blender::ToonSettings::from_look(&hyuu_core::style::look(spec.spec()), spec.spec().global.height_cm as f32 / 100.0);
                if toon.is_some() && format == ExportFormat::Fbx {
                    report.notes.push("FBX can't hold Blender's toon shader nodes: the FBX gets flat, non-shiny materials; use a toon material in Unreal for cel shading (the .blend and VRM exports have it built in).".into());
                }
                let mut normal_dx = std::collections::BTreeMap::new();
                for m in scene.materials.iter().filter(|_| format == ExportFormat::Fbx) {
                    if let Some(img) = m.normal_dx.and_then(|i| scene.extra_images.get(i)) {
                        let p = work.join(format!("{stem}_{}.png", img.name));
                        std::fs::write(&p, &img.png).map_err(io)?;
                        normal_dx.insert(m.name.clone(), p);
                    }
                }
                let mut add_job = |s: &str, sc: &Scene| -> Result<(), String> {
                    let glb = work.join(format!("{s}.{ext}.glb"));
                    std::fs::write(&glb, gltf::to_glb(sc)).map_err(|e| e.to_string())?;
                    bridge_jobs.push(blender::BridgeJob { glb, out: dir.join(format!("{s}.{ext}")), format: if ext == "fbx" { "fbx" } else { "blend" }, normal_dx: normal_dx.clone(), toon: toon.clone() });
                    Ok(())
                };
                add_job(stem, &scene)?;
                // A .blend holds the full-detail model; LODs go to FBX only.
                if format == ExportFormat::Fbx {
                    for (s, lod) in &lods {
                        add_job(s, lod)?;
                    }
                }
            }
        }
    }
    if let (false, Some(b)) = (bridge_jobs.is_empty(), blender) {
        let results = blender::run_bridge(b, &bridge_jobs, &[], &work);
        let _ = std::fs::remove_dir_all(&work);
        for r in results? {
            let out = PathBuf::from(r["out"].as_str().unwrap_or_default());
            if r["ok"].as_bool() == Some(true) && out.is_file() {
                report.files.push(out);
            } else {
                report.notes.push(format!("{}: {}", out.display(), r["error"].as_str().unwrap_or("Blender reported a problem")));
            }
        }
    }
    if !lods.is_empty() {
        report.notes.push(format!("{} lower-detail versions were saved as separate files (_LOD1...).", lods.len()));
    }
    Ok(report)
}
