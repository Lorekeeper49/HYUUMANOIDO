//! Draws the thumbnails of the built-in presets into `app/public/thumbnails`.
//!
//!     cargo run --release -p render-thumbnails              (all of them)
//!     cargo run --release -p render-thumbnails -- nose eyes (some categories or ids)
//!     cargo run --release -p render-thumbnails -- --out DIR nose
//!
//! Needs the asset pack (tools/import-makehuman). A full run also removes
//! pictures of presets that no longer exist.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use hyuu_core::library::{builtin_presets, thumbnail_name};
use hyuu_core::morph::MorphModel;
use hyuu_core::preset::Preset;
use hyuu_export::thumbnail::{encode_jpeg, preset_thumbnail};

fn main() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = root.join("app/public/thumbnails");
    let mut wanted: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = wanted.iter().position(|a| a == "--out") {
        out = wanted.get(i + 1).ok_or("--out needs a folder")?.into();
        wanted.drain(i..i + 2);
    }
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(root.join("app/public/assets/realistic.hyab")).map_err(|e| format!("asset pack: {e}"))?;
    let model = MorphModel::from_bytes(&bytes).map_err(|e| e.to_string())?;

    let all = builtin_presets();
    let category = |p: &Preset| p.category.key();
    let todo: Vec<&Preset> = all.iter().filter(|p| wanted.is_empty() || wanted.iter().any(|w| *w == category(p) || *w == p.id || format!("builtin:{w}") == p.id)).collect();
    let (next, drawn) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let start = Instant::now();
    // Leave a couple of cores for everything else.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(2)).clamp(1, 12);
    let errors: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut errors = Vec::new();
                    while let Some(p) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let done = preset_thumbnail(&model, p, &|_| None).and_then(|img| {
                            let Some(img) = img else { return Ok(()) };
                            std::fs::write(out.join(thumbnail_name(&p.id)), encode_jpeg(&img)?).map_err(|e| e.to_string())?;
                            drawn.fetch_add(1, Ordering::Relaxed);
                            Ok(())
                        });
                        if let Err(e) = done {
                            errors.push(format!("{}: {e}", p.id));
                        }
                    }
                    errors
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_else(|_| vec!["a worker crashed".into()])).collect()
    });

    if wanted.is_empty() && errors.is_empty() {
        let known: Vec<String> = all.iter().map(|p| thumbnail_name(&p.id)).collect();
        for f in std::fs::read_dir(&out).map_err(|e| e.to_string())?.flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if name.ends_with(".jpg") && !known.contains(&name) {
                std::fs::remove_file(f.path()).map_err(|e| e.to_string())?;
                println!("removed {name}");
            }
        }
    }
    println!("{} thumbnails in {:.1} s", drawn.load(Ordering::Relaxed), start.elapsed().as_secs_f32());
    if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
}
