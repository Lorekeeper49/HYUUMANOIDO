//! The user's own garments: `<app data>/garments/<id>.hyuugarment`.
//!
//! What a valid garment is comes from `hyuu_core::garment`; importing and
//! fitting happens in the preview, on the body on screen.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hyuu_core::garment::GarmentFile;
use hyuu_core::ValidatedSpec;
use serde::Serialize;
use tauri::{AppHandle, Runtime};

use crate::library::{data_dir, require_ext};

const EXT: &str = "hyuugarment";
/// Garment and model files larger than this are refused.
const MAX_FILE_BYTES: u64 = 256 << 20;

#[derive(Serialize)]
pub struct OwnGarment {
    id: String,
    name: String,
}

fn path_for(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.len() > 100 || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        return Err("bad garment id".into());
    }
    Ok(dir.join(format!("{id}.{EXT}")))
}

fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let fail = |e: std::io::Error| format!("can't read {}: {e}", path.display());
    if fs::metadata(path).map_err(fail)?.len() > MAX_FILE_BYTES {
        return Err(format!("{} is larger than 256 MB", path.display()));
    }
    fs::read(path).map_err(fail)
}

fn read_garment(path: &Path) -> Result<GarmentFile, String> {
    let text = String::from_utf8(read_limited(path)?).map_err(|_| "not a garment file".to_string())?;
    GarmentFile::from_json(&text).map_err(|e| e.to_string())
}

/// The user's garments this character wears, by id. Ones that can't be
/// loaded are left out (the export reports them as missing).
pub fn worn<R: Runtime>(app: &AppHandle<R>, spec: &ValidatedSpec) -> HashMap<String, Arc<GarmentFile>> {
    let Ok(dir) = data_dir(app, "garments") else { return HashMap::new() };
    let ids = spec.spec().clothing.garments.iter().filter_map(|g| g.asset.as_deref()?.strip_prefix("user:"));
    ids.filter_map(|id| Some((id.to_string(), Arc::new(read_garment(&path_for(&dir, id).ok()?).ok()?)))).collect()
}

/// Lists the garments that load, by name.
#[tauri::command(async)]
pub fn list_garments(app: AppHandle) -> Result<Vec<OwnGarment>, String> {
    let dir = data_dir(&app, "garments")?;
    let mut out: Vec<OwnGarment> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == EXT))
        .filter_map(|p| {
            // The file name is the id, whatever the file says.
            let id = p.file_stem()?.to_str()?.to_string();
            path_for(&dir, &id).ok()?;
            Some(OwnGarment { name: read_garment(&p).ok()?.name, id })
        })
        .collect();
    out.sort_by_key(|g| g.name.to_lowercase());
    Ok(out)
}

#[tauri::command(async)]
pub fn load_garment(app: AppHandle, id: String) -> Result<String, String> {
    let mut g = read_garment(&path_for(&data_dir(&app, "garments")?, &id)?)?;
    g.id = id;
    Ok(g.to_json())
}

#[tauri::command(async)]
pub fn save_garment(app: AppHandle, json: String, overwrite: bool) -> Result<(), String> {
    let g = GarmentFile::from_json(&json).map_err(|e| e.to_string())?;
    let path = path_for(&data_dir(&app, "garments")?, &g.id)?;
    if path.exists() && !overwrite {
        return Err(format!("EXISTS:You already have a garment called \"{}\"", g.name));
    }
    fs::write(&path, g.to_json()).map_err(|e| format!("can't write {}: {e}", path.display()))
}

#[tauri::command]
pub fn delete_garment(app: AppHandle, id: String) -> Result<(), String> {
    let path = path_for(&data_dir(&app, "garments")?, &id)?;
    fs::remove_file(&path).map_err(|e| format!("can't delete {}: {e}", path.display()))
}

/// Saves a copy of a garment to share.
#[tauri::command(async)]
pub fn copy_garment(app: AppHandle, id: String, path: String) -> Result<(), String> {
    let out = PathBuf::from(&path);
    require_ext(&out, EXT)?;
    let src = path_for(&data_dir(&app, "garments")?, &id)?;
    fs::copy(&src, &out).map(|_| ()).map_err(|e| format!("can't write {}: {e}", out.display()))
}

/// The bytes of a file the user picked to import; FBX comes back as GLB,
/// converted by Blender.
#[tauri::command]
pub async fn read_garment_source(path: String) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let src = PathBuf::from(&path);
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        let bytes = match ext.as_str() {
            "obj" | "glb" | EXT => read_limited(&src)?,
            "fbx" => {
                let blender = crate::export::blender().ok_or("FBX files need Blender, which wasn't found. Install Blender 4.2 or newer, or use OBJ or GLB.")?;
                hyuu_export::blender::fbx_to_glb(blender, &src)?
            }
            other => return Err(format!("can't import .{other} files; use OBJ, GLB, FBX or .hyuugarment")),
        };
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garment_paths_stay_in_the_folder() {
        let dir = Path::new("x");
        for bad in ["", "../evil", "a/b", "C:evil", "Upper"] {
            assert!(path_for(dir, bad).is_err(), "{bad}");
        }
        assert_eq!(path_for(dir, "my_coat").unwrap(), dir.join("my_coat.hyuugarment"));
    }
}
