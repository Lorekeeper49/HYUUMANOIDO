//! Exporting characters from the desktop app.

use std::path::PathBuf;
use std::sync::OnceLock;

use hyuu_core::morph::MorphModel;
use tauri::{AppHandle, Runtime};

const PACK: &str = "assets/realistic.hyab";

/// The asset pack, loaded once: from the bundled frontend assets in a release
/// build, or from `app/public` while developing (an old `dist` copy may be
/// out of date, so each source is tried in turn).
fn model<R: Runtime>(app: &AppHandle<R>) -> Result<&'static MorphModel, String> {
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

fn blender() -> Option<&'static hyuu_export::blender::BlenderInstall> {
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
        hyuu_export::export(model, &spec, &PathBuf::from(folder), &stem, &formats, if needs_blender { blender() } else { None })
    })
    .await
    .map_err(|e| e.to_string())?
}
