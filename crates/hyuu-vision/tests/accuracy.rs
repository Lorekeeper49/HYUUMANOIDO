//! How well the built-in reader does on characters it never saw. Prints the
//! error of every option (run with `--nocapture`). Needs the asset pack.
#![cfg(feature = "onnx")]

use hyuu_core::morph::MorphModel;
use hyuu_core::random::Rng;
use hyuu_core::surface::Image;
use hyuu_core::{CharacterSpec, ValidatedSpec};
use hyuu_vision::import::{import, iris, is_safe, Options};
use hyuu_vision::labels::{choices, chosen, keypoint, KEYPOINTS, NUMBERS};
use hyuu_vision::picture::Figure;
use hyuu_vision::reader::Reader;
use hyuu_vision::sample::{character, setup, Library, Setup};

const SIDE: u32 = 640;

fn root(path: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
}

fn load() -> (MorphModel, Reader) {
    let model = MorphModel::from_bytes(&std::fs::read(root("app/public/assets/realistic.hyab")).expect("the asset pack")).unwrap();
    let onnx = std::fs::read(root("assets/reader/reader.onnx")).unwrap();
    let reader = Reader::new(&onnx, &std::fs::read_to_string(root("assets/reader/reader.json")).unwrap(), model.pack()).unwrap();
    (model, reader)
}

/// A character standing in front of a plain wall, whole and from near the front.
fn picture(model: &MorphModel, library: &Library, seed: u32, side: u32) -> Option<Drawn> {
    // Seeds the training pictures don't use.
    let spec = character(8_000_000 + seed, model, library).ok()?;
    let mut figure = Figure::new(model, &spec, 1024, &|_| None).ok()?;
    let mut rng = Rng::new(seed);
    let set = setup(&mut rng, &mut figure);
    let at: Vec<[f32; 2]> = figure.joints.iter().map(|p| set.camera.place(*p)).map(|p| [p[0] * side as f32, p[1] * side as f32]).collect();
    if set.camera.yaw.abs() > 50.0 || at.iter().flatten().any(|v| !(0.0..side as f32).contains(v)) {
        return None;
    }
    let mut img = figure.draw(&set.camera, side, side, if side > SIDE { 1 } else { 2 }, set.lights).image;
    let wall = [rng.unit(), rng.unit(), rng.unit()].map(|v| 90.0 + 150.0 * v);
    for p in img.rgba.chunks_exact_mut(4) {
        let a = p[3] as f32 / 255.0;
        for (c, w) in p.iter_mut().zip(wall) {
            *c = (*c as f32 * a + w * (1.0 - a)) as u8;
        }
        p[3] = 255;
    }
    Some((spec, img, at, set))
}

type Drawn = (ValidatedSpec, Image, Vec<[f32; 2]>, Setup);

/// The first `n` usable pictures from these seeds, drawn side by side.
fn pictures(model: &MorphModel, library: &Library, seeds: std::ops::Range<u32>, n: usize, side: u32) -> Vec<Drawn> {
    let mut out = Vec::new();
    let seeds: Vec<u32> = seeds.collect();
    for some in seeds.chunks(8) {
        let drawn: Vec<Option<Drawn>> = std::thread::scope(|scope| {
            let all: Vec<_> = some.iter().map(|s| scope.spawn(move || picture(model, library, *s, side))).collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        out.extend(drawn.into_iter().flatten());
        if out.len() >= n {
            break;
        }
    }
    out.truncate(n);
    out
}

fn middle(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

#[test]
#[cfg_attr(debug_assertions, ignore = "takes many minutes unless built with --release")]
fn reads_unseen_characters() {
    let (model, reader) = load();
    let library = Library::builtin();
    let all = choices(model.pack());
    let n = NUMBERS.len();
    let (mut truth, mut read) = (vec![Vec::new(); n], vec![Vec::new(); n]);
    let (mut right, mut asked) = (vec![0; all.len()], vec![0; all.len()]);
    let (mut off, mut turned, mut count) = (Vec::new(), Vec::new(), 0);
    for (spec, img, at, set) in pictures(&model, &library, 0..400, 60, SIDE) {
        count += 1;
        let r = reader.read(&img, None).unwrap();
        for (p, a) in r.points.iter().zip(&at) {
            off.push(((p.x - a[0]).powi(2) + (p.y - a[1]).powi(2)).sqrt() / SIDE as f32);
        }
        turned.push((r.yaw.value - set.camera.yaw).abs());
        for (i, k) in NUMBERS.iter().enumerate() {
            if let Some(v) = k.get(spec.spec()) {
                truth[i].push(k.encode(v));
                read[i].push(r.numbers[i].value);
            }
        }
        for (i, c) in all.iter().enumerate() {
            if let Some(on) = chosen(c, spec.spec()) {
                asked[i] += 1;
                let best = (0..c.options.len()).max_by(|a, b| r.choices[i][*a].total_cmp(&r.choices[i][*b])).unwrap();
                right[i] += (best == on) as i32;
            }
        }
    }
    println!("{count} pictures; share of the spread that is explained (0 = a guess, 1 = perfect):");
    let mut explained = std::collections::HashMap::new();
    for (i, k) in NUMBERS.iter().enumerate() {
        if truth[i].len() < 12 {
            continue;
        }
        let m = middle(truth[i].clone());
        let usual: f32 = truth[i].iter().map(|v| (v - m).abs()).sum();
        let error: f32 = truth[i].iter().zip(&read[i]).map(|(a, b)| (a - b).abs()).sum();
        explained.insert(k.key, 1.0 - error / usual.max(1e-6));
        println!("  {:34} {:5.2}   mean error {:.3}", k.key, 1.0 - error / usual.max(1e-6), error / truth[i].len() as f32);
    }
    for (i, c) in all.iter().enumerate() {
        println!("  {:34} {} of {} right", c.key, right[i], asked[i]);
    }
    let (off, turned) = (middle(off), middle(turned));
    println!("key points: {:.2}% of the picture off; turned: {turned:.1} degrees off", off * 100.0);
    // Set a little below what the reader reached when it was trained, so a
    // worse one is noticed. Fat, muscle and most of the face aren't checked:
    // they change a dressed, posed figure by about a pixel, and even exact
    // joints and outlines tell nothing about them.
    assert!(off < 0.01, "key points {off}");
    assert!(turned < 6.0, "yaw {turned}");
    for (key, least) in [("global.age_years", 0.15), ("global.sex", 0.3), ("proportions.head_size", 0.1), ("skin.melanin", 0.65), ("hair.r", 0.3), ("cloth.bottom.length", 0.5)] {
        assert!(explained[key] > least, "{key}: {}", explained[key]);
    }
    let of = |k: &str| {
        let i = all.iter().position(|c| c.key == k).unwrap();
        right[i] as f32 / asked[i].max(1) as f32
    };
    for (key, least) in [("top", 0.65), ("bottom", 0.8), ("scalp", 0.75), ("style", 0.85), ("feet", 0.85), ("horns", 0.9), ("wings", 0.9), ("facial", 0.85)] {
        assert!(of(key) > least, "{key}: {}", of(key));
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "takes many minutes unless built with --release")]
fn eye_colour_comes_from_the_picture() {
    let (model, reader) = load();
    let (mut guessed, mut sampled, mut n) = (0.0, 0.0, 0);
    for (spec, img, ..) in pictures(&model, &Library::builtin(), 1200..1400, 24, 1800) {
        let r = reader.read(&img, None).unwrap();
        let Some(seen) = r.head.as_ref().and_then(|m| iris(&img, m)) else { continue };
        let truth = spec.spec().surface.eye_color.0.map(|v| v as f32 / 255.0);
        let guess = ["eyes.r", "eyes.g", "eyes.b"].map(|k| NUMBERS.iter().position(|n| n.key == k).unwrap()).map(|i| NUMBERS[i].decode(r.numbers[i].value));
        let off = |c: [f32; 3]| (0..3).map(|k| (c[k] - truth[k]).abs()).sum::<f32>() / 3.0;
        guessed += off(guess);
        sampled += off(seen);
        n += 1;
    }
    println!("eye colour, {n} of 24 pictures: guessed {:.3} off, sampled {:.3} off", guessed / n as f32, sampled / n as f32);
    assert!(n >= 10 && sampled < 0.75 * guessed);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "takes many minutes unless built with --release")]
fn unusual_skin_keeps_its_colour() {
    let (model, reader) = load();
    let base = CharacterSpec::default().validate().unwrap().0;
    let (mut off, mut n, mut wrong) = (0.0, 0, 0);
    for (spec, img, ..) in pictures(&model, &Library::builtin(), 3000..3600, 70, 512) {
        let r = reader.read(&img, None).unwrap();
        let made = import(&model, &base, &[(img, r)], reader.usual(), &Options { refine: false, ..Options::default() }, &|_| None, &mut |_| true).unwrap();
        match (spec.spec().surface.skin.custom_color, made.spec.spec().surface.skin.custom_color) {
            (Some(a), Some(b)) => {
                off += (0..3).map(|k| (a.0[k] as f32 - b.0[k] as f32).abs() / 255.0).sum::<f32>() / 3.0;
                n += 1;
            }
            // Natural skin must not turn into paint.
            (None, Some(_)) => wrong += 1,
            _ => {}
        }
    }
    println!("unusual skin: {n} found, {:.3} off; {wrong} natural skins taken for unusual", off / n as f32);
    assert!(n >= 5 && off / (n as f32) < 0.05 && wrong <= 1);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "takes many minutes unless built with --release")]
fn a_picture_becomes_a_similar_character() {
    let (model, reader) = load();
    let library = Library::builtin();
    let base = CharacterSpec::default().validate().unwrap().0;
    let keys = ["global.body_fat", "proportions.head_size", "proportions.arm_length", "proportions.leg_length", "frame.shoulder_width", "frame.hip_width"];
    let get = |s: &CharacterSpec, k: &str| NUMBERS.iter().find(|n| n.key == k).unwrap().get(s).unwrap();
    // Error of: the default character, the reading alone, the reading and the fit.
    let mut errors = [[0.0f32; 6]; 3];
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for (spec, img, ..) in pictures(&model, &library, 400..1200, 20, SIDE) {
        let r = reader.read(&img, None).unwrap();
        assert!(r.points[keypoint("pelvis")].seen > 0.5 && r.points.len() == KEYPOINTS.len());
        let views = [(img, r)];
        let run = |refine| import(&model, &base, &views, reader.usual(), &Options { refine, ..Options::default() }, &|_| None, &mut |_| true).unwrap();
        let (plain, fitted) = (run(false), run(true));
        assert!(is_safe(base.spec(), &fitted) && !fitted.spec.spec().privates.enabled);
        before.push(plain.placed[0].overlap);
        after.push(fitted.placed[0].overlap);
        for (i, k) in keys.iter().enumerate() {
            for (e, s) in errors.iter_mut().zip([&base, &plain.spec, &fitted.spec]) {
                e[i] += (get(s.spec(), k) - get(spec.spec(), k)).abs();
            }
        }
    }
    let n = after.len() as f32;
    for (i, k) in keys.iter().enumerate() {
        println!("{k:28} default {:.3}, read {:.3}, fitted {:.3}", errors[0][i] / n, errors[1][i] / n, errors[2][i] / n);
    }
    let sum = |e: &[f32; 6]| e.iter().sum::<f32>();
    let (b, a) = (middle(before), middle(after));
    println!("all: default {:.3}, read {:.3}, fitted {:.3}; overlap {b:.3} -> {a:.3}", sum(&errors[0]) / n, sum(&errors[1]) / n, sum(&errors[2]) / n);
    assert!(a > 0.8 && a >= b, "overlap {b} -> {a}");
    // Every step has to help: reading, then fitting (0.91 and 0.87 of the
    // default's error over 30 pictures).
    assert!(sum(&errors[1]) < 0.96 * sum(&errors[0]));
    assert!(sum(&errors[2]) < 0.93 * sum(&errors[0]));
    assert!(sum(&errors[2]) < 1.02 * sum(&errors[1]));
}
