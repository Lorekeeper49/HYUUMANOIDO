// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod export;
mod garments;
mod library;
mod pictures;

use serde::Serialize;

#[derive(Serialize)]
struct BlenderStatus {
    found: bool,
    path: Option<String>,
    version: Option<String>,
}

/// Whether Blender is installed, for the FBX/.blend bridge. Runs Blender once
/// to read its version, so it happens off the main thread.
#[tauri::command]
async fn blender_status() -> BlenderStatus {
    let found = tauri::async_runtime::spawn_blocking(hyuu_export::blender::find_blender).await.ok().flatten();
    BlenderStatus {
        found: found.is_some(),
        path: found.as_ref().map(|b| b.exe.display().to_string()),
        version: found.map(|b| b.version),
    }
}

/// Native validation of a character (the same core the preview runs as WASM).
#[tauri::command]
fn validate_character(json: String) -> Result<serde_json::Value, String> {
    let (spec, adjustments) = hyuu_core::CharacterSpec::from_json(&json).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "spec": spec,
        "notes": adjustments.iter().map(|a| a.message()).collect::<Vec<_>>(),
    }))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            blender_status,
            validate_character,
            export::export_character,
            export::preset_thumbnail,
            library::list_presets,
            library::save_user_preset,
            library::delete_user_preset,
            library::import_pack,
            library::remove_pack,
            library::export_pack,
            library::save_character,
            library::open_character,
            garments::list_garments,
            garments::load_garment,
            garments::save_garment,
            garments::delete_garment,
            garments::copy_garment,
            garments::read_garment_source,
            pictures::find_figures,
            pictures::read_picture,
            pictures::picture_by_hand,
            pictures::import_pictures,
            pictures::stop_import,
            pictures::list_pose_models,
            pictures::add_pose_model,
            pictures::remove_pose_model,
            pictures::fetch_license,
            pictures::download_pose_model,
        ])
        .run(tauri::generate_context!())
        .expect("error while running HYUUMANOIDO");
}
