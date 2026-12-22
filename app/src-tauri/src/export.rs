//! Exporting characters from the desktop app.

use std::path::PathBuf;
use std::sync::OnceLock;

use hyuu_core::morph::MorphModel;
use tauri::{AppHandle, Manager, Runtime};

const PACK: &str = "assets/realistic.hyab";

/// The asset pack, loaded once: from the bundled frontend assets in a release
/// build, or from `app/public` while developing (an old `dist` copy may be
/// out of date, so each source is tried in turn).
pub fn model<R: Runtime>(app: &AppHandle<R>) -> Result<&'static MorphModel, String> {
    static MODEL: OnceLock<Result<MorphModel, String>> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            let sources = [
                app.asset_resolver().get(PACK.to_string()).map(|a| a.bytes),
                std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public").join(PACK)).ok(),
            ];
            let mut error = "the base mesh asset pack is missing from this build".to_string();
            for bytes in sources.into_iter().flatten() {
                match MorphModel::from_bytes(&bytes) {
                    Ok(m) => return Ok(m),
                    Err(e) => error = e.to_string(),
                }
            }
            Err(error)
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub fn blender() -> Option<&'static hyuu_export::blender::BlenderInstall> {
    static FOUND: OnceLock<Option<hyuu_export::blender::BlenderInstall>> = OnceLock::new();
    FOUND.get_or_init(hyuu_export::blender::find_blender).as_ref()
}

/// Exports the character in the formats its output settings list, into
/// `folder` as `<name>.<ext>`. Runs off the main thread.
#[tauri::command]
pub async fn export_character<R: Runtime>(app: AppHandle<R>, spec_json: String, folder: String, name: String) -> Result<hyuu_export::ExportReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (spec, _) = hyuu_core::CharacterSpec::from_json(&spec_json).map_err(|e| e.to_string())?;
        let formats = spec.spec().output.formats.clone();
        if formats.is_empty() {
            return Err("choose at least one format".into());
        }
        let needs_blender = formats.iter().any(|&f| hyuu_export::needs_blender(f));
        let model = model(&app)?;
        let stem = hyuu_export::file_stem(&name);
        let garments = crate::garments::worn(&app, &spec);
        hyuu_export::export_with(model, &spec, &PathBuf::from(folder), &stem, &formats, if needs_blender { blender() } else { None }, &|id| garments.get(id).cloned())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Draws the thumbnail of a user or pack preset; a data URI, or `None` for
/// kinds without a picture. Pictures are kept in the cache folder.
#[tauri::command]
pub async fn preset_thumbnail<R: Runtime>(app: AppHandle<R>, preset_json: String) -> Result<Option<String>, String> {
    // One at a time, so a big pack doesn't take over the computer.
    static DRAWING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    tauri::async_runtime::spawn_blocking(move || {
        use hyuu_export::thumbnail::{encode_jpeg, preset_thumbnail, thumbnail_spec};
        use std::hash::{Hash, Hasher};
        let preset = hyuu_core::preset::Preset::from_json(&preset_json).map_err(|e| e.to_string())?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (env!("CARGO_PKG_VERSION"), &preset_json).hash(&mut h);
        let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("thumbnails");
        let file = dir.join(format!("{:016x}.jpg", h.finish()));
        let uri = |jpeg: &[u8]| Some(format!("data:image/jpeg;base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, jpeg)));
        if let Ok(jpeg) = std::fs::read(&file) {
            return Ok(uri(&jpeg));
        }
        let Some(spec) = thumbnail_spec(&preset)? else { return Ok(None) };
        let garments = crate::garments::worn(&app, &spec);
        let _one = DRAWING.lock().unwrap_or_else(|e| e.into_inner());
        let Some(img) = preset_thumbnail(model(&app)?, &preset, &|id| garments.get(id).cloned())? else { return Ok(None) };
        let jpeg = encode_jpeg(&img)?;
        // Without a cache it is drawn again next time.
        let _ = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, &jpeg));
        Ok(uri(&jpeg))
    })
    .await
    .map_err(|e| e.to_string())?
}
