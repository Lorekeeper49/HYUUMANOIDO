//! Characters from pictures: reading, fitting, and the pose models the user
//! added. Everything runs on this computer; pictures never leave it.
//!
//! Added pose models live in `<app data>/readers/<id>.onnx` with a
//! `<id>.json` next to each one (name, licence, where it came from).

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use hyuu_core::surface::Image;
use hyuu_vision::import::{import, is_safe, overlay, Found, Options};
use hyuu_vision::pose_model::PoseModel;
use hyuu_vision::reader::Reader;
use hyuu_vision::reading::{figures, Area, Mask, Reading};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Runtime};

use crate::export::model;
use crate::library::data_dir;

const READER: &[u8] = include_bytes!("../../../assets/reader/reader.onnx");
const DESCRIBED: &str = include_str!("../../../assets/reader/reader.json");
/// Pictures are scaled down by the window before they get here.
const MAX_SIDE: u32 = 4096;
const MAX_MODEL_BYTES: u64 = 512 << 20;
const MAX_LICENSE_BYTES: u64 = 512 << 10;
const MAX_VIEWS: usize = 8;

fn reader<R: Runtime>(app: &AppHandle<R>) -> Result<&'static Reader, String> {
    static READY: OnceLock<Result<Reader, String>> = OnceLock::new();
    let model = model(app)?;
    READY.get_or_init(|| Reader::new(READER, DESCRIBED, model.pack())).as_ref().map_err(Clone::clone)
}

fn picture(png: &str) -> Result<Image, String> {
    let data = png.split_once("base64,").map_or(png, |p| p.1);
    let bytes = STANDARD.decode(data).map_err(|_| "the picture is damaged".to_string())?;
    let img = hyuu_core::surface::decode_png_rgba(&bytes)?;
    if img.width > MAX_SIDE || img.height > MAX_SIDE {
        return Err("the picture is too large".into());
    }
    Ok(img)
}

async fn away<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct Read1 {
    reading: Reading,
    /// The figure's outline, picture pixels, to be corrected by hand.
    outline: Vec<[f32; 2]>,
}

impl Read1 {
    fn new(reading: Reading) -> Read1 {
        Read1 { outline: reading.mask.outline(48), reading }
    }
}

/// The separate figures of a sheet with several views; one area otherwise.
#[tauri::command]
pub async fn find_figures(png: String) -> Result<Vec<Area>, String> {
    away(move || Ok(figures(&picture(&png)?))).await
}

/// Reads the figure in a picture (or in one area of it), with the joints of
/// an added pose model if one is chosen.
#[tauri::command]
pub async fn read_picture<R: Runtime>(app: AppHandle<R>, png: String, area: Option<Area>, pose_model: Option<String>) -> Result<Read1, String> {
    away(move || {
        let img = picture(&png)?;
        let mut r = reader(&app)?.read(&img, area)?;
        if let Some(id) = pose_model {
            loaded(&app, &id)?.improve(&img, &mut r)?;
        }
        Ok(Read1::new(r))
    })
    .await
}

/// Points and an outline to drag into place, without any reader.
#[tauri::command]
pub async fn picture_by_hand(png: String, area: Option<Area>) -> Result<Read1, String> {
    away(move || {
        let img = picture(&png)?;
        let a = area.unwrap_or_else(|| {
            // On plain paper the figure is easy to find.
            let (w, h) = (img.width as f32, img.height as f32);
            match figures(&img)[..] {
                [a] if a.h < 0.98 * h => a,
                _ => Area { x: 0.1 * w, y: 0.05 * h, w: 0.8 * w, h: 0.9 * h },
            }
        });
        Ok(Read1::new(Reading::by_hand(a)))
    })
    .await
}

#[derive(Deserialize)]
pub struct View {
    png: String,
    reading: Reading,
    /// Given when the outline was changed by hand.
    outline: Option<Vec<[f32; 2]>>,
}

#[derive(Serialize)]
pub struct Imported {
    spec: hyuu_core::CharacterSpec,
    notes: Vec<String>,
    found: Vec<Found>,
    /// The character as it stands in each picture, as PNG data URIs.
    overlays: Vec<String>,
    overlaps: Vec<f32>,
}

static STOP: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn stop_import() {
    STOP.store(true, Ordering::Relaxed);
}

/// Makes a character from the pictures. Sends `import-progress` (0..1).
#[tauri::command]
pub async fn import_pictures<R: Runtime>(app: AppHandle<R>, spec_json: String, views: Vec<View>, options: Options) -> Result<Imported, String> {
    away(move || {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.try_lock().map_err(|_| "another picture is still being worked on".to_string())?;
        STOP.store(false, Ordering::Relaxed);
        if views.len() > MAX_VIEWS {
            return Err(format!("use at most {MAX_VIEWS} pictures of one figure"));
        }
        let (base, _) = hyuu_core::CharacterSpec::from_json(&spec_json).map_err(|e| e.to_string())?;
        let model = model(&app)?;
        let mut read = Vec::new();
        for v in views {
            let img = picture(&v.png)?;
            let mut r = v.reading;
            r.check(&img)?;
            if let Some(line) = v.outline.filter(|l| l.len() >= 3) {
                if line.len() > 2000 || !line.iter().flatten().all(|v| v.is_finite()) {
                    return Err("the outline is damaged".into());
                }
                // Room for an outline pulled past what the mask covered.
                let (lo, hi) = line.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
                let area = Area { x: lo[0], y: lo[1], w: (hi[0] - lo[0]).max(1.0), h: (hi[1] - lo[1]).max(1.0) }.square(1.15);
                r.mask = Mask::from_outline(&line, area, 160, Some(&r.mask));
                if r.mask.figure().is_none() {
                    return Err("the outline is empty".into());
                }
            }
            read.push((img, r));
        }
        // Without a reader there are no numbers to judge.
        let usual = if read.iter().any(|v| !v.1.numbers.is_empty()) { reader(&app)?.usual() } else { &[] };
        // Garments of the user's own that the character wears already.
        let garments = crate::garments::worn(&app, &base);
        let look = |id: &str| garments.get(id).cloned();
        let mut last = -1.0f32;
        let out = import(model, &base, &read, usual, &options, &look, &mut |p| {
            if p - last > 0.01 || p >= 1.0 {
                last = p;
                let _ = app.emit("import-progress", p);
            }
            !STOP.load(Ordering::Relaxed)
        })?;
        if !is_safe(base.spec(), &out) {
            return Err("the picture can't be used".into());
        }
        let mut overlays = Vec::new();
        for (p, (img, r)) in out.placed.iter().zip(&read) {
            let shown = overlay(model, &out.spec, p, r, (img.width, img.height), 1000, &look)?;
            overlays.push(format!("data:image/png;base64,{}", STANDARD.encode(hyuu_core::surface::encode_png(&shown, true))));
        }
        Ok(Imported { spec: out.spec.spec().clone(), notes: out.notes, found: out.found, overlays, overlaps: out.placed.iter().map(|p| p.overlap).collect() })
    })
    .await
}

// ------------------------------------------------------------------ added pose models

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoseInfo {
    #[serde(default)]
    id: String,
    name: String,
    /// The licence text the user was shown, or what they typed.
    license: String,
    source: String,
}

fn good_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn files<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<(PathBuf, PathBuf), String> {
    if !good_id(id) {
        return Err("bad reader id".into());
    }
    let dir = data_dir(app, "readers")?;
    Ok((dir.join(format!("{id}.onnx")), dir.join(format!("{id}.json"))))
}

fn cache() -> &'static Mutex<HashMap<String, Arc<PoseModel>>> {
    static LOADED: OnceLock<Mutex<HashMap<String, Arc<PoseModel>>>> = OnceLock::new();
    LOADED.get_or_init(Default::default)
}

fn loaded<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<Arc<PoseModel>, String> {
    if let Some(m) = cache().lock().unwrap_or_else(|e| e.into_inner()).get(id) {
        return Ok(m.clone());
    }
    let bytes = fs::read(files(app, id)?.0).map_err(|e| format!("can't read the added reader: {e}"))?;
    let m = Arc::new(PoseModel::new(&bytes)?);
    cache().lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), m.clone());
    Ok(m)
}

#[tauri::command(async)]
pub fn list_pose_models(app: AppHandle) -> Result<Vec<PoseInfo>, String> {
    let dir = data_dir(&app, "readers")?;
    let mut out: Vec<PoseInfo> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| {
            let id = p.file_stem()?.to_str()?.to_string();
            let (onnx, about) = files(&app, &id).ok()?;
            let info: PoseInfo = serde_json::from_str(&fs::read_to_string(about).ok()?).ok()?;
            onnx.exists().then_some(PoseInfo { id, ..info })
        })
        .collect();
    out.sort_by_key(|m| m.name.to_lowercase());
    Ok(out)
}

fn add<R: Runtime>(app: &AppHandle<R>, bytes: &[u8], name: &str, license: &str, source: &str) -> Result<PoseInfo, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("give the reader a name of at most 100 characters".into());
    }
    if license.trim().is_empty() {
        return Err("the reader's licence is missing".into());
    }
    // Only files that load and have the right shape are kept.
    PoseModel::new(bytes)?;
    let stem: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(60).collect();
    let mut id = stem.clone();
    let mut n = 2;
    while files(app, &id)?.0.exists() {
        id = format!("{stem}_{n}");
        n += 1;
    }
    let (onnx, about) = files(app, &id)?;
    let info = PoseInfo { id, name: name.into(), license: license.into(), source: source.into() };
    let fail = |e: std::io::Error| format!("can't save the reader: {e}");
    fs::write(&onnx, bytes).map_err(fail)?;
    fs::write(&about, serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?).map_err(fail)?;
    Ok(info)
}

#[tauri::command]
pub async fn add_pose_model<R: Runtime>(app: AppHandle<R>, path: String, name: String, license: String) -> Result<PoseInfo, String> {
    away(move || {
        let path = PathBuf::from(path);
        crate::library::require_ext(&path, "onnx")?;
        let fail = |e: std::io::Error| format!("can't read {}: {e}", path.display());
        if fs::metadata(&path).map_err(fail)?.len() > MAX_MODEL_BYTES {
            return Err("the file is larger than 512 MB".into());
        }
        let bytes = fs::read(&path).map_err(fail)?;
        add(&app, &bytes, &name, &license, &path.file_name().unwrap_or_default().to_string_lossy())
    })
    .await
}

#[tauri::command]
pub fn remove_pose_model(app: AppHandle, id: String) -> Result<(), String> {
    let (onnx, about) = files(&app, &id)?;
    cache().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    fs::remove_file(&onnx).map_err(|e| format!("can't delete the reader: {e}"))?;
    let _ = fs::remove_file(about);
    Ok(())
}

fn fetch(url: &str, most: u64) -> Result<(Vec<u8>, Option<u64>), String> {
    if !url.starts_with("https://") {
        return Err("use a link that starts with https://".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().https_only(true).timeout_global(Some(std::time::Duration::from_secs(1200))).user_agent("model-download").build().into();
    let mut answer = agent.get(url).call().map_err(|e| format!("the download failed: {e}"))?;
    let size = answer.body().content_length();
    if size.is_some_and(|s| s > most) {
        return Err(format!("the file is larger than {} MB", most >> 20));
    }
    let mut bytes = Vec::new();
    answer.body_mut().as_reader().take(most + 1).read_to_end(&mut bytes).map_err(|e| format!("the download failed: {e}"))?;
    if bytes.len() as u64 > most {
        return Err("the file is too large".into());
    }
    Ok((bytes, size))
}

/// The licence behind a link, as text, to be read before downloading.
#[tauri::command]
pub async fn fetch_license(url: String) -> Result<String, String> {
    away(move || {
        let (bytes, _) = fetch(&url, MAX_LICENSE_BYTES)?;
        let text = String::from_utf8(bytes).map_err(|_| "the licence link isn't a text file".to_string())?;
        if text.trim().is_empty() || text.trim_start().starts_with('<') {
            return Err("the licence link shows a web page; use a link to the plain text".into());
        }
        Ok(text)
    })
    .await
}

/// Downloads a pose model whose licence the user has read and accepted.
#[tauri::command]
pub async fn download_pose_model<R: Runtime>(app: AppHandle<R>, url: String, name: String, license: String) -> Result<PoseInfo, String> {
    away(move || {
        if license.trim().is_empty() {
            return Err("read the licence first".into());
        }
        let (bytes, _) = fetch(&url, MAX_MODEL_BYTES)?;
        add(&app, &bytes, &name, &license, &url)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_files_stay_in_the_folder() {
        for bad in ["", "../evil", "a/b", "C:evil", "Upper", "a.b"] {
            assert!(!good_id(bad), "{bad}");
        }
        assert!(good_id("movenet_2"));
        assert!(fetch("http://example.com/x", 10).is_err());
    }

    #[test]
    fn the_bundled_reader_fits_this_version() {
        let pack = fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../public/assets/realistic.hyab")).expect("the asset pack");
        let m = hyuu_core::morph::MorphModel::from_bytes(&pack).unwrap();
        Reader::new(READER, DESCRIBED, m.pack()).unwrap();
    }
}
