//! Draws random dressed characters with all their answers, for training the
//! image reader (tools/train-image-reader).
//!
//!     cargo run --release -p render-training -- --out DIR --characters 12000 [--shots 4] [--seed 0] [--threads 12]
//!
//! Every worker writes its own folder `partNN` with raw arrays, one row per
//! picture:
//! - `body.rgba`, `head.rgba`: 256 x 256 x 4 bytes (sRGB, coverage in alpha);
//! - `body.mask`, `head.mask`: 128 x 128 bytes, see `parts` in `layout.json`;
//! - `labels.f32`: numbers (NaN = doesn't apply), choices (-1 = unknown), then
//!   x and y of every key point in the body picture and in the head picture.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use hyuu_core::morph::MorphModel;
use hyuu_core::random::Rng;
use hyuu_vision::labels::{choices, chosen, layout, INPUT, MASK, NUMBERS};
use hyuu_vision::picture::{Figure, Shot};
use hyuu_vision::sample::{character, setup, Library};

fn arg<T: std::str::FromStr>(name: &str, default: T) -> T {
    let mut a = std::env::args();
    a.find(|x| x == name).and_then(|_| a.next()).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn main() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out: PathBuf = arg("--out", root.join("tools/train-image-reader/data/train"));
    let (count, shots, seed): (u32, u32, u32) = (arg("--characters", 100), arg("--shots", 4), arg("--seed", 0));
    // Leave some of the computer for everything else.
    let threads: usize = arg("--threads", std::thread::available_parallelism().map_or(4, |n| n.get() * 7 / 10).clamp(1, 14));
    let bytes = std::fs::read(root.join("app/public/assets/realistic.hyab")).map_err(|e| format!("asset pack: {e}"))?;
    let model = MorphModel::from_bytes(&bytes).map_err(|e| e.to_string())?;
    let library = Library::builtin();
    let choices = choices(model.pack());
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let layout = layout(model.pack());
    std::fs::write(out.join("layout.json"), serde_json::to_string_pretty(&layout).unwrap()).map_err(|e| e.to_string())?;

    let next = AtomicU32::new(0);
    let start = Instant::now();
    let work = |worker: usize| -> Result<(), String> {
        let dir = out.join(format!("part{worker:02}"));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let open = |n: &str| File::create(dir.join(n)).map(|f| BufWriter::with_capacity(1 << 20, f)).map_err(|e| e.to_string());
        let mut files = [open("body.rgba")?, open("head.rgba")?, open("body.mask")?, open("head.mask")?, open("labels.f32")?];
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= count {
                break;
            }
            let id = seed.wrapping_add(i);
            // A character that can't be made is skipped, and said so.
            let made = character(id, &model, &library).and_then(|spec| Figure::new(&model, &spec, 512, &|_| None).map(|f| (spec, f)));
            let (spec, mut figure) = match made {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("character {id}: {e}");
                    continue;
                }
            };
            let s = spec.spec();
            let mut rng = Rng::new(id ^ 0x00CA_3E2A);
            for _ in 0..shots {
                let set = setup(&mut rng, &mut figure);
                let near = set.camera.framed(set.head.0, set.head.1);
                let (sin, cos) = set.camera.yaw.to_radians().sin_cos();
                let mut row: Vec<f32> = NUMBERS
                    .iter()
                    .map(|n| match n.key {
                        "view.sin" => sin,
                        "view.cos" => cos,
                        _ => n.get(s).map_or(f32::NAN, |v| n.encode(v)),
                    })
                    .collect();
                row.extend(choices.iter().map(|c| chosen(c, s).map_or(-1.0, |v| v as f32)));
                for cam in [&set.camera, &near] {
                    row.extend(figure.joints.iter().flat_map(|p| cam.place(*p)));
                }
                for (k, cam) in [&set.camera, &near].into_iter().enumerate() {
                    let Shot { image, parts } = figure.draw(cam, INPUT as u32, INPUT as u32, 2, set.lights);
                    let step = INPUT / MASK;
                    let mask: Vec<u8> = (0..MASK * MASK).map(|i| parts[(i / MASK * step) * INPUT + i % MASK * step] as u8).collect();
                    files[k].write_all(&image.rgba).map_err(|e| e.to_string())?;
                    files[2 + k].write_all(&mask).map_err(|e| e.to_string())?;
                }
                files[4].write_all(&row.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).map_err(|e| e.to_string())?;
            }
            if i % 200 == 199 {
                println!("{} characters, {:.0} s", i + 1, start.elapsed().as_secs_f32());
            }
        }
        files.iter_mut().try_for_each(|f| f.flush()).map_err(|e| e.to_string())
    };
    let errors: Vec<String> = std::thread::scope(|scope| {
        let work = &work;
        let workers: Vec<_> = (0..threads).map(|w| scope.spawn(move || work(w))).collect();
        workers.into_iter().filter_map(|w| w.join().unwrap_or_else(|_| Err("a worker crashed".into())).err()).collect()
    });
    println!("{} pictures in {:.1} s", count * shots, start.elapsed().as_secs_f32());
    if errors.is_empty() { Ok(()) } else { Err(errors.join("\n")) }
}
