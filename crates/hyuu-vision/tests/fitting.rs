//! Fitting from exact joints and outlines, as if they had been set by hand.
//! Needs the asset pack (tools/import-makehuman).

use hyuu_core::morph::MorphModel;
use hyuu_core::random::Rng;
use hyuu_core::CharacterSpec;
use hyuu_vision::fit::{fit, pose_only, Knob, What};
use hyuu_vision::labels::{INPUT, NUMBERS};
use hyuu_vision::picture::Figure;
use hyuu_vision::reading::{Area, Estimate, Mask, Point, Reading};
use hyuu_vision::sample::{character, setup, Library};

fn model() -> MorphModel {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/public/assets/realistic.hyab");
    MorphModel::from_bytes(&std::fs::read(path).expect("the asset pack")).unwrap()
}

/// What a perfect reader would say about a picture.
fn perfect(figure: &Figure, set: &hyuu_vision::sample::Setup) -> Reading {
    let shot = figure.draw(&set.camera, INPUT as u32, INPUT as u32, 1, set.lights);
    let n = INPUT as f32;
    Reading {
        points: figure
            .joints
            .iter()
            .map(|p| set.camera.place(*p))
            .map(|q| Point { x: q[0] * n, y: q[1] * n, spread: 0.01 * n, seen: if q.iter().all(|v| (0.0..1.0).contains(v)) { 1.0 } else { 0.0 } })
            .collect(),
        mask: Mask { area: Area { x: 0.0, y: 0.0, w: n, h: n }, width: INPUT, height: INPUT, parts: shot.parts.iter().map(|p| *p as u8).collect() },
        head: None,
        numbers: Vec::new(),
        choices: vec![vec![1.0]],
        yaw: Estimate { value: set.camera.yaw, spread: 5.0 },
    }
}

const KEYS: [&str; 6] = ["global.body_fat", "proportions.head_size", "proportions.arm_length", "proportions.leg_length", "frame.shoulder_width", "frame.hip_width"];

#[test]
fn moves_values_towards_the_picture() {
    let model = model();
    let library = Library::builtin();
    let index = |k: &str| NUMBERS.iter().position(|n| n.key == k).unwrap();
    let (mut before, mut after, mut overlaps, mut start) = (vec![0.0f32; KEYS.len()], vec![0.0f32; KEYS.len()], Vec::new(), std::time::Instant::now());
    let mut count = 0.0;
    for seed in 0..60u32 {
        if count >= 6.0 {
            break;
        }
        let spec = character(9_000_000 + seed, &model, &library).unwrap();
        let mut rng = Rng::new(seed);
        let mut figure = Figure::new(&model, &spec, 0, &|_| None).unwrap();
        let set = setup(&mut rng, &mut figure);
        let r = perfect(&figure, &set);
        // Whole figures seen from around the front.
        if r.points.iter().any(|p| p.seen < 0.5) || set.camera.yaw.abs() > 40.0 || !spec.spec().fantasy.is_empty() {
            continue;
        }
        count += 1.0;
        // The same person with those values unknown.
        let (blank, _) = spec.edit(|s| KEYS.iter().for_each(|k| assert!(NUMBERS[index(k)].set(s, if *k == "global.body_fat" { 0.5 } else { 0.0 })))).unwrap();
        let knobs: Vec<Knob> = KEYS.iter().map(|k| Knob { what: What::Number(index(k)), start: Estimate { value: NUMBERS[index(k)].get(blank.spec()).unwrap(), spread: 0.3 } }).collect();
        let f = fit(&model, &blank, std::slice::from_ref(&r), &knobs, 14, &|_| None, &mut |_| true).unwrap();
        let truth = |s: &CharacterSpec, k: &str| NUMBERS[index(k)].get(s).unwrap();
        for (i, k) in KEYS.iter().enumerate() {
            before[i] += (truth(blank.spec(), k) - truth(spec.spec(), k)).abs();
            after[i] += (truth(f.spec.spec(), k) - truth(spec.spec(), k)).abs();
        }
        let ideal = pose_only(&model, &spec, std::slice::from_ref(&r), &|_| None).unwrap()[0].overlap;
        overlaps.push(f.placed[0].overlap);
        println!("seed {seed}: overlap {:.3} (true values {ideal:.3}), {:.1} s", f.placed[0].overlap, start.elapsed().as_secs_f32());
        start = std::time::Instant::now();
    }
    for (i, k) in KEYS.iter().enumerate() {
        println!("{k}: {:.3} -> {:.3}", before[i] / count, after[i] / count);
    }
    let mean = overlaps.iter().sum::<f32>() / count;
    let (b, a): (f32, f32) = (before.iter().sum(), after.iter().sum());
    println!("mean overlap {mean:.3}, error {b:.3} -> {a:.3}");
    assert!(mean > 0.85, "overlap {mean}");
    assert!(a < 0.85 * b, "error {b} -> {a}");
}
