//! Runs the picture reader (ONNX Runtime, on the processor).

use std::sync::Mutex;

use hyuu_core::assets::AssetPack;
use hyuu_core::surface::Image;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

use crate::labels::{is_face, keypoint, layout, Layout, INPUT, KEYPOINTS, MASK, NUMBERS};
use crate::picture::head_box;
use crate::reading::{Area, Estimate, Mask, Point, Reading};

/// A square piece of a picture, as the network wants it: red, green and blue
/// planes, 0..1. Outside the picture it continues with the edge's colour.
pub fn crop(img: &Image, area: Area, size: usize) -> Vec<f32> {
    let (w, h) = (img.width as i64, img.height as i64);
    let paper = edge_color(img);
    let mut out = vec![0.0; 3 * size * size];
    let step = area.w / size as f32;
    // Enough samples that small pictures don't sparkle.
    let n = (step.ceil() as usize).clamp(1, 12);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.0f32; 3];
            for j in 0..n {
                for i in 0..n {
                    let sx = area.x + (x as f32 + (i as f32 + 0.5) / n as f32) * step - 0.5;
                    let sy = area.y + (y as f32 + (j as f32 + 0.5) / n as f32) * step - 0.5;
                    let (fx, fy) = (sx - sx.floor(), sy - sy.floor());
                    for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                        let (px, py) = (sx.floor() as i64 + dx, sy.floor() as i64 + dy);
                        if px < 0 || py < 0 || px >= w || py >= h {
                            sum.iter_mut().zip(paper).for_each(|(s, p)| *s += p * k);
                            continue;
                        }
                        let p = &img.rgba[((py * w + px) * 4) as usize..][..4];
                        let a = p[3] as f32 / 255.0;
                        for c in 0..3 {
                            sum[c] += (p[c] as f32 / 255.0 * a + paper[c] * (1.0 - a)) * k;
                        }
                    }
                }
            }
            for c in 0..3 {
                out[c * size * size + y * size + x] = sum[c] / (n * n) as f32;
            }
        }
    }
    out
}

/// The usual colour along the picture's edge (white where it is see-through).
fn edge_color(img: &Image) -> [f32; 3] {
    let (w, h) = (img.width as usize, img.height as usize);
    let at = |x: usize, y: usize| {
        let p = &img.rgba[(y * w + x) * 4..][..4];
        let a = p[3] as f32 / 255.0;
        [0, 1, 2].map(|k| p[k] as f32 / 255.0 * a + 1.0 - a)
    };
    let edge: Vec<[f32; 3]> = (0..w).flat_map(|x| [at(x, 0), at(x, h - 1)]).chain((0..h).flat_map(|y| [at(0, y), at(w - 1, y)])).collect();
    std::array::from_fn(|k| {
        let mut v: Vec<f32> = edge.iter().map(|p| p[k]).collect();
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(1.0)
    })
}

pub(crate) fn environment() -> Result<&'static ort::environment::Environment, String> {
    static ENV: std::sync::OnceLock<Result<ort::environment::Environment, String>> = std::sync::OnceLock::new();
    // Nothing about the user's pictures or models is reported anywhere.
    ENV.get_or_init(|| ort::init().with_name("hyuumanoido").with_telemetry(false).build().map_err(|e| e.to_string())).as_ref().map_err(Clone::clone)
}

pub(crate) fn session(model: &[u8]) -> Result<Session, String> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(1, 8);
    let fail = |e: String| format!("the reader can't be loaded: {e}");
    Session::builder(environment()?)
        .map_err(|e| fail(e.to_string()))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| fail(e.to_string()))?
        .with_intra_threads(threads)
        .map_err(|e| fail(e.to_string()))?
        .commit_from_memory(model)
        .map_err(|e| fail(e.to_string()))
}

/// The built-in reader.
pub struct Reader {
    session: Mutex<Session>,
    layout: Layout,
    usual: Vec<f32>,
}

/// `reader.json`, written with the model by `tools/train-image-reader/export.py`.
#[derive(serde::Deserialize)]
struct Described {
    layout: Layout,
    usual: Vec<f32>,
}

/// One look at a square of the picture.
struct Glance {
    mask: Mask,
    points: Vec<Point>,
    numbers: Vec<Estimate>,
    choices: Vec<Vec<f32>>,
}

impl Reader {
    /// `model`: the ONNX file; `described`: its `reader.json`, which has to
    /// agree with this version of the program.
    pub fn new(model: &[u8], described: &str, pack: &AssetPack) -> Result<Reader, String> {
        let d: Described = serde_json::from_str(described).map_err(|e| format!("the reader's description is damaged: {e}"))?;
        if d.layout != layout(pack) || d.usual.len() != NUMBERS.len() {
            return Err("the picture reader was trained for another version of the program".into());
        }
        Ok(Reader { session: Mutex::new(session(model)?), layout: d.layout, usual: d.usual })
    }

    /// How far each number usually is from its average (network units).
    pub fn usual(&self) -> &[f32] {
        &self.usual
    }

    fn glance(&self, img: &Image, area: Area, close: bool) -> Result<Glance, String> {
        let area = area.square(1.0);
        let input = Tensor::from_array(([1usize, 3, INPUT, INPUT], crop(img, area, INPUT))).map_err(|e| e.to_string())?;
        let flag = Tensor::from_array(([1usize], vec![close as u8 as f32])).map_err(|e| e.to_string())?;
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let out = session.run(ort::inputs!["image" => input, "closeup" => flag]).map_err(|e| format!("the reader failed: {e}"))?;
        let get = |n: &str| -> Result<Vec<f32>, String> {
            let v = out.get(n).ok_or_else(|| format!("the reader gave no {n}"))?;
            let v = v.try_extract_tensor::<f32>().map_err(|e| e.to_string())?.1.to_vec();
            // Better no character than one made of nonsense.
            if v.iter().any(|x| !x.is_finite()) {
                return Err(format!("the reader failed on this picture ({n})"));
            }
            Ok(v)
        };
        let mask = get("mask")?;
        let cells = MASK * MASK;
        let parts = (0..cells).map(|i| (0..self.layout.parts.len()).max_by(|a, b| mask[a * cells + i].total_cmp(&mask[b * cells + i])).unwrap_or(0) as u8).collect();
        let (p, inside) = (get("points")?, get("inside")?);
        let points = (0..KEYPOINTS.len())
            .map(|i| Point { x: area.x + p[i * 3] * area.w, y: area.y + p[i * 3 + 1] * area.h, spread: p[i * 3 + 2].max(0.004) * area.w, seen: 1.0 / (1.0 + (-inside[i]).exp()) })
            .collect();
        let (mean, spread) = (get("numbers")?, get("spreads")?);
        let numbers = mean.iter().zip(&spread).map(|(m, s)| Estimate { value: *m, spread: s.clamp(-4.0, 1.0).exp() }).collect();
        let logits = get("choices")?;
        let mut at = 0;
        let choices = self
            .layout
            .choices
            .iter()
            .map(|c| {
                let l = &logits[at..at + c.options.len()];
                at += c.options.len();
                let top = l.iter().copied().fold(f32::MIN, f32::max);
                let e: Vec<f32> = l.iter().map(|v| (v - top).exp()).collect();
                let sum: f32 = e.iter().sum();
                e.iter().map(|v| v / sum).collect()
            })
            .collect();
        Ok(Glance { mask: Mask { area, width: MASK, height: MASK, parts }, points, numbers, choices })
    }

    /// Reads the figure in `area` (the whole picture if `None`).
    pub fn read(&self, img: &Image, area: Option<Area>) -> Result<Reading, String> {
        if img.width < 16 || img.height < 16 {
            return Err("the picture is too small".into());
        }
        let start = area.unwrap_or(Area::whole(img));
        let mut body = self.glance(img, start.square(if area.is_some() { 1.12 } else { 1.0 }), false)?;
        // Look again, with the figure filling the view.
        for _ in 0..2 {
            let Some(f) = body.mask.figure() else { break };
            let next = f.square(1.15);
            if (next.w / body.mask.area.w - 1.0).abs() < 0.12 {
                break;
            }
            body = self.glance(img, next, false)?;
        }
        if body.mask.figure().is_none() {
            return Err("no figure was found in the picture".into());
        }
        let places: Vec<[f32; 2]> = body.points.iter().map(|p| [p.x, p.y]).collect();
        let (mid, side) = head_box(&places);
        let sees_head = body.points[keypoint("head_top")].seen.max(body.points[keypoint("chin")].seen) > 0.4 && side > 6.0;
        let head = if sees_head { Some(self.glance(img, Area { x: mid[0] - side / 2.0, y: mid[1] - side / 2.0, w: side, h: side }, true)?) } else { None };
        Ok(join(body, head, &self.layout))
    }
}

/// The surer of two readings counts for more.
pub fn combine(a: Estimate, b: Estimate) -> Estimate {
    let (wa, wb) = (a.spread.powi(-2), b.spread.powi(-2));
    Estimate { value: (a.value * wa + b.value * wb) / (wa + wb), spread: (wa + wb).powf(-0.5).max(0.8 * a.spread.min(b.spread)) }
}

fn join(body: Glance, head: Option<Glance>, layout: &Layout) -> Reading {
    let mut points = body.points;
    let mut numbers = body.numbers;
    let mut choices = body.choices;
    if let Some(h) = &head {
        for n in ["head_top", "chin", "eye_l", "eye_r", "neck"] {
            let i = keypoint(n);
            if h.points[i].seen > 0.5 && h.points[i].spread < points[i].spread {
                points[i] = h.points[i];
            }
        }
        for (i, n) in NUMBERS.iter().enumerate() {
            numbers[i] = if is_face(n.key) && h.numbers[i].spread < numbers[i].spread { h.numbers[i] } else { combine(numbers[i], h.numbers[i]) };
        }
        for (c, (mine, close)) in layout.choices.iter().zip(choices.iter_mut().zip(&h.choices)) {
            // Which look tells more about it.
            let k = match c.key.as_str() {
                "style" | "skin" | "scalp" | "facial" | "eyebrows" | "horns" | "ears" | "tusks" | "hat" => 0.75,
                "top" | "over" | "one_piece" | "crest" | "wings" => 0.15,
                _ => 0.0,
            };
            let mixed: Vec<f32> = mine.iter().zip(close).map(|(a, b)| a.max(1e-5).powf(1.0 - k) * b.max(1e-5).powf(k)).collect();
            let sum: f32 = mixed.iter().sum();
            *mine = mixed.iter().map(|v| v / sum).collect();
        }
    }
    let at = |k: &str| numbers[NUMBERS.iter().position(|n| n.key == k).unwrap()];
    let (s, c) = (at("view.sin"), at("view.cos"));
    let size = (s.value * s.value + c.value * c.value).sqrt().max(0.2);
    let yaw = Estimate { value: s.value.atan2(c.value).to_degrees(), spread: (s.spread.max(c.spread) / size).to_degrees().clamp(3.0, 60.0) };
    Reading { points, mask: body.mask, head: head.map(|h| h.mask), numbers, choices, yaw }
}
