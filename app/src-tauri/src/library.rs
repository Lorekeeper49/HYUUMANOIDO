//! Files on disk: characters (`.hyuu`), user presets and preset packs.
//!
//! User presets live in `<app data>/presets/*.hyuupreset`; installed packs in
//! `<app data>/packs/*.hyuupack`. All rules about what a valid preset or pack
//! is come from `hyuu_core::library`.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use hyuu_core::library::{self, Entry, LoadedPack, Source};
use hyuu_core::preset::{PackManifest, Preset, PresetCategory, Side};
use hyuu_core::CharacterSpec;
use serde::Serialize;
use tauri::{AppHandle, Manager};

/// A pack file larger than this is refused outright.
const MAX_PACK_FILE_BYTES: u64 = 64 << 20;
/// Unpacked size a pack may reach in all (small zips can unpack to huge ones).
const MAX_PACK_UNPACKED_BYTES: u64 = 256 << 20;

pub fn data_dir<R: tauri::Runtime>(app: &AppHandle<R>, sub: &str) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join(sub);
    fs::create_dir_all(&dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    Ok(dir)
}

pub fn require_ext(path: &Path, ext: &str) -> Result<(), String> {
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
        Ok(())
    } else {
        Err(format!("expected a .{ext} file"))
    }
}

#[derive(Serialize)]
pub struct PackInfo {
    id: String,
    name: String,
    author: String,
    version: String,
    license: String,
    description: Option<String>,
    preset_count: usize,
    warnings: Vec<String>,
}

impl PackInfo {
    fn from(pack: &LoadedPack) -> PackInfo {
        let m = &pack.manifest;
        PackInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            author: m.author.clone(),
            version: m.version.clone(),
            license: m.license.clone(),
            description: m.description.clone(),
            preset_count: pack.presets.len(),
            warnings: pack.warnings.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct Listing {
    entries: Vec<Entry>,
    packs: Vec<PackInfo>,
    /// Files that could not be loaded, with the reason.
    errors: Vec<String>,
    user_dir: String,
    packs_dir: String,
}

/// Reads a `.hyuupack` zip with size limits.
fn read_pack(path: &Path) -> Result<LoadedPack, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_PACK_FILE_BYTES {
        return Err("pack is larger than 64 MB".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("not a valid pack (zip): {e}"))?;
    let mut budget = MAX_PACK_UNPACKED_BYTES;
    let mut read = |name: &str| -> Option<String> {
        let entry = zip.by_name(name).ok()?;
        let limit = (library::MAX_PRESET_BYTES as u64).min(budget);
        if entry.size() > limit {
            return None;
        }
        let mut text = String::new();
        entry.take(limit + 1).read_to_string(&mut text).ok()?;
        budget = budget.saturating_sub(text.len() as u64);
        Some(text)
    };
    let manifest = read("manifest.json").ok_or("pack has no manifest.json")?;
    library::load_pack(&manifest, read)
}

#[tauri::command]
pub fn list_presets(app: AppHandle) -> Result<Listing, String> {
    let user_dir = data_dir(&app, "presets")?;
    let packs_dir = data_dir(&app, "packs")?;
    let mut entries = library::builtin_entries();
    let mut errors = Vec::new();
    let mut packs = Vec::new();

    let mut files: Vec<PathBuf> = fs::read_dir(&user_dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
    files.sort();
    for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "hyuupreset")) {
        match fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| library::load_user_preset(&t)) {
            Ok(preset) => entries.push(Entry { preset, source: Source::User }),
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }

    let mut files: Vec<PathBuf> = fs::read_dir(&packs_dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
    files.sort();
    for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "hyuupack")) {
        match read_pack(path) {
            Ok(pack) => {
                let source = Source::Pack { id: pack.manifest.id.clone(), name: pack.manifest.name.clone() };
                packs.push(PackInfo::from(&pack));
                entries.extend(pack.presets.into_iter().map(|preset| Entry { preset, source: source.clone() }));
            }
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }

    Ok(Listing { entries, packs, errors, user_dir: user_dir.display().to_string(), packs_dir: packs_dir.display().to_string() })
}

fn user_preset_path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    let name = id.strip_prefix("user:").ok_or("only user presets can be changed")?;
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        return Err("bad preset id".into());
    }
    Ok(dir.join(format!("{name}.hyuupreset")))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn save_user_preset(
    app: AppHandle,
    spec_json: String,
    category: PresetCategory,
    side: Side,
    name: String,
    author: Option<String>,
    description: Option<String>,
    overwrite: bool,
) -> Result<Preset, String> {
    let (spec, _) = CharacterSpec::from_json(&spec_json).map_err(|e| e.to_string())?;
    let preset = library::preset_from_spec(&spec, category, side, &name, author, description)?;
    let path = user_preset_path(&data_dir(&app, "presets")?, &preset.id)?;
    if path.exists() && !overwrite {
        return Err(format!("EXISTS:a preset called \"{}\" already exists", preset.name));
    }
    let text = serde_json::to_string_pretty(&preset).unwrap();
    // Never write something that couldn't be loaded again.
    library::load_user_preset(&text)?;
    fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(preset)
}

#[tauri::command]
pub fn delete_user_preset(app: AppHandle, id: String) -> Result<(), String> {
    let path = user_preset_path(&data_dir(&app, "presets")?, &id)?;
    fs::remove_file(&path).map_err(|e| format!("can't delete {}: {e}", path.display()))
}

#[tauri::command]
pub fn import_pack(app: AppHandle, path: String, replace: bool) -> Result<PackInfo, String> {
    let src = PathBuf::from(&path);
    require_ext(&src, "hyuupack")?;
    let pack = read_pack(&src)?;
    if pack.presets.is_empty() {
        return Err(format!("pack has no usable presets: {}", pack.warnings.join("; ")));
    }
    let dest = data_dir(&app, "packs")?.join(format!("{}.hyuupack", pack.manifest.id));
    if dest.exists() && !replace {
        return Err(format!("EXISTS:a pack with the id \"{}\" is already installed", pack.manifest.id));
    }
    fs::copy(&src, &dest).map_err(|e| e.to_string())?;
    Ok(PackInfo::from(&pack))
}

#[tauri::command]
pub fn remove_pack(app: AppHandle, id: String) -> Result<(), String> {
    if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') || id.is_empty() {
        return Err("bad pack id".into());
    }
    let path = data_dir(&app, "packs")?.join(format!("{id}.hyuupack"));
    fs::remove_file(&path).map_err(|e| format!("can't remove {}: {e}", path.display()))
}

/// Writes the chosen user presets as a pack the user can share.
#[tauri::command]
pub fn export_pack(app: AppHandle, path: String, manifest_json: String, preset_ids: Vec<String>) -> Result<String, String> {
    let out = PathBuf::from(&path);
    require_ext(&out, "hyuupack")?;
    let manifest = PackManifest::from_json(&manifest_json)?;
    let dir = data_dir(&app, "presets")?;
    let presets = preset_ids
        .iter()
        .map(|id| {
            let p = user_preset_path(&dir, id)?;
            library::load_user_preset(&fs::read_to_string(&p).map_err(|e| format!("{id}: {e}"))?)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let (manifest_json, files) = library::build_pack(manifest, &presets)?;
    write_pack_zip(&out, &manifest_json, &files)?;
    // Read it back the way an importer would.
    read_pack(&out)?;
    Ok(out.display().to_string())
}

fn write_pack_zip(out: &Path, manifest_json: &str, files: &[(String, String)]) -> Result<(), String> {
    let file = fs::File::create(out).map_err(|e| format!("can't write {}: {e}", out.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, text: &str| -> Result<(), String> {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e| e.to_string())
    };
    put("manifest.json", manifest_json)?;
    for (name, text) in files {
        put(name, text)?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn save_character(path: String, spec_json: String) -> Result<(), String> {
    let out = PathBuf::from(&path);
    require_ext(&out, "hyuu")?;
    let (spec, _) = CharacterSpec::from_json(&spec_json).map_err(|e| e.to_string())?;
    fs::write(&out, serde_json::to_string_pretty(&spec).unwrap()).map_err(|e| format!("can't write {}: {e}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_zip_round_trip_and_limits() {
        let dir = std::env::temp_dir().join(format!("hyuu-pack-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (spec, _) = CharacterSpec::default().validate().unwrap();
        let p = library::preset_from_spec(&spec, PresetCategory::Nose, Side::Both, "Test nose", None, None).unwrap();
        let manifest = PackManifest::from_json(
            r#"{ "format_version": 1, "id": "t", "name": "T", "author": "A", "version": "1", "license": "CC0-1.0", "presets": [] }"#,
        )
        .unwrap();
        let (mjson, files) = library::build_pack(manifest, &[p]).unwrap();
        let out = dir.join("t.hyuupack");
        write_pack_zip(&out, &mjson, &files).unwrap();
        let pack = read_pack(&out).unwrap();
        assert_eq!(pack.presets[0].id, "t:test_nose");

        // An oversized preset entry is skipped, not read into memory.
        let big = "x".repeat(library::MAX_PRESET_BYTES + 10);
        let mut files2 = files.clone();
        files2[0].1 = big;
        write_pack_zip(&out, &mjson, &files2).unwrap();
        let pack = read_pack(&out).unwrap();
        assert!(pack.presets.is_empty());
        assert_eq!(pack.warnings.len(), 1);

        // Not a zip at all.
        fs::write(&out, b"hello").unwrap();
        assert!(read_pack(&out).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_preset_paths_stay_in_the_folder() {
        let dir = Path::new("x");
        assert!(user_preset_path(dir, "user:../../evil").is_err());
        assert!(user_preset_path(dir, "builtin:elf").is_err());
        assert_eq!(user_preset_path(dir, "user:my_nose").unwrap(), dir.join("my_nose.hyuupreset"));
    }
}

#[tauri::command]
pub fn open_character(path: String) -> Result<serde_json::Value, String> {
    let src = PathBuf::from(&path);
    require_ext(&src, "hyuu")?;
    // Tattoo and fabric pictures are stored inside the character.
    if fs::metadata(&src).map_err(|e| e.to_string())?.len() > 64 << 20 {
        return Err("file is larger than 64 MB; not a character file".into());
    }
    let text = fs::read_to_string(&src).map_err(|e| e.to_string())?;
    let (spec, adjustments) = CharacterSpec::from_json(&text).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "spec": spec, "notes": adjustments.iter().map(|a| a.message()).collect::<Vec<_>>() }))
}
