//! Tests against the real asset pack built by tools/import-makehuman.
//! Build it first:  cargo run --release -p import-makehuman -- --fetch

use std::sync::OnceLock;
use std::time::Instant;

use hyuu_core::mesh::measure_height_m;
use hyuu_core::morph::MorphModel;
use hyuu_core::{CharacterSpec, ValidatedSpec};

fn model() -> &'static MorphModel {
    static MODEL: OnceLock<MorphModel> = OnceLock::new();
    MODEL.get_or_init(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/public/assets/realistic.hyab");
        let bytes = std::fs::read(&path).unwrap_or_else(|_| {
            panic!("{} is missing; build it with: cargo run --release -p import-makehuman -- --fetch", path.display())
        });
        MorphModel::from_bytes(&bytes).expect("asset pack loads")
    })
}

fn spec(edit: impl FnOnce(&mut CharacterSpec)) -> ValidatedSpec {
    let mut s = CharacterSpec::default();
    edit(&mut s);
    s.validate().expect("valid spec").0
}

/// Weighted targets the pack may legitimately lack: there is no file for
/// "average cup, average firmness" because that is the base shape.
fn expected_missing(name: &str) -> bool {
    name.contains("averagecup-averagefirmness")
}

#[test]
fn every_weighted_target_exists() {
    let cases = [
        spec(|_| {}),
        spec(|s| {
            s.global.sex = 0.0;
            s.global.age_years = 16.0;
            s.global.bust_size = 0.9;
            s.global.muscle = 0.1;
            s.global.body_fat = 0.95;
            s.global.height_cm = 190.0;
        }),
        spec(|s| {
            s.global.sex = 1.0;
            s.global.age_years = 3.0;
            s.global.height_cm = 80.0;
            s.global.proportions.leg_length = -1.0;
            s.global.proportions.head_size = 1.0;
            s.frame.shoulder_width = 0.8;
            s.frame.glutes = -0.5;
        }),
        spec(|s| {
            s.global.age_years = 85.0;
            s.global.asymmetry = 1.0;
            s.global.bust_size = 0.0;
            s.frame.neck_length = -1.0;
            s.frame.neck_thickness = 1.0;
            s.frame.hip_width = 1.0;
        }),
    ];
    for s in &cases {
        let e = model().evaluate(s);
        let unexpected: Vec<_> = e.missing.iter().filter(|n| !expected_missing(n)).collect();
        assert!(unexpected.is_empty(), "targets missing from the pack: {unexpected:?}");
        assert!(e.targets_applied > 10);
    }
}

#[test]
fn every_catalog_target_exists() {
    let missing: Vec<_> = hyuu_core::catalog::all_target_names().into_iter().filter(|n| !model().has_target(n)).collect();
    assert!(missing.is_empty(), "catalog targets not in the pack: {missing:?}");
}

#[test]
fn region_controls_move_only_their_area() {
    let m = model();
    let base = m.evaluate(&spec(|_| {})).positions;
    let nosed = m.evaluate(&spec(|s| {
        s.regions.nose.values.insert("length".into(), 1.0);
    }))
    .positions;
    let moved: Vec<usize> = (0..base.len())
        .filter(|&i| m.body_mask()[i] && (0..3).any(|k| (base[i][k] - nosed[i][k]).abs() > 1e-4))
        .collect();
    assert!(!moved.is_empty());
    // A nose change shifts the overall height fit slightly, so compare a far-away point
    // relative to the soles: the feet must not move.
    let max_y_moved = moved.iter().map(|&i| base[i][1]).fold(f32::MAX, f32::min);
    assert!(max_y_moved > 1.2, "nose control moved vertices down at y = {max_y_moved}");

    // Unmirrored right hand changes only the right side (character's right is -X).
    let hand = m.evaluate(&spec(|s| {
        s.regions.mirror.hands = false;
        s.regions.hand_r.values.insert("size".into(), 1.0);
    }))
    .positions;
    let moved_x: Vec<f32> = (0..base.len())
        .filter(|&i| m.body_mask()[i] && (0..3).any(|k| (base[i][k] - hand[i][k]).abs() > 1e-4))
        .map(|i| base[i][0])
        .collect();
    assert!(!moved_x.is_empty());
    assert!(moved_x.iter().all(|&x| x < 0.0), "right hand control moved left-side vertices");
}

#[test]
fn exact_height_within_a_millimetre() {
    let m = model();
    for height_cm in [50.0, 91.44, 152.4, 175.26, 182.88, 213.36, 300.0] {
        for (sex, age) in [(0.0, 30.0), (1.0, 30.0), (0.5, 8.0), (0.7, 70.0)] {
            let s = spec(|s| {
                s.global.height_cm = height_cm;
                s.global.sex = sex;
                s.global.age_years = age;
            });
            let e = m.evaluate(&s);
            let measured_cm = measure_height_m(&e.positions, Some(m.body_mask())).unwrap() as f64 * 100.0;
            assert!((measured_cm - height_cm).abs() < 0.1, "target {height_cm} cm, sex {sex}, age {age}: got {measured_cm:.3} cm");
            let sole = e.positions.iter().zip(m.body_mask()).filter(|(_, b)| **b).map(|(p, _)| p[1]).fold(f32::INFINITY, f32::min);
            assert!(sole.abs() < 1e-4, "soles at {sole}");
        }
    }
}

#[test]
fn options_change_the_shape_and_evaluation_is_deterministic() {
    let m = model();
    let a = m.evaluate(&spec(|s| s.global.sex = 0.0)).positions;
    let b = m.evaluate(&spec(|s| s.global.sex = 1.0)).positions;
    let a2 = m.evaluate(&spec(|s| s.global.sex = 0.0)).positions;
    assert_eq!(a, a2);
    let diff = a.iter().zip(&b).filter(|(p, q)| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() + (p[2] - q[2]).abs() > 1e-3).count();
    assert!(diff > 1000, "sex slider moved only {diff} vertices");

    // Asymmetry depends on the seed.
    let s1 = m.evaluate(&spec(|s| {
        s.global.asymmetry = 1.0;
        s.seed = 1;
    }));
    let s2 = m.evaluate(&spec(|s| {
        s.global.asymmetry = 1.0;
        s.seed = 2;
    }));
    assert_ne!(s1.positions, s2.positions);
}

#[test]
fn body_faces_front_and_up() {
    let m = model();
    let e = m.evaluate(&spec(|_| {}));
    let mask = m.body_mask();
    let body: Vec<_> = e.positions.iter().zip(mask).filter(|(_, b)| **b).map(|(p, _)| *p).collect();
    // Highest point (top of the head) is near the centre line.
    let top = body.iter().cloned().fold([0.0f32, f32::MIN, 0.0], |a, p| if p[1] > a[1] { p } else { a });
    assert!(top[0].abs() < 0.05, "head top at x = {}", top[0]);
    // The nose (most forward point in the upper body) points +Z.
    let nose = body.iter().filter(|p| p[1] > 1.4).cloned().fold([0.0, 0.0, f32::MIN], |a: [f32; 3], p| if p[2] > a[2] { p } else { a });
    assert!(nose[2] > 0.05, "face points -Z?");
    // Body spans roughly ±0.9 m arm to arm at most (A-pose), so it is centred.
    let (minx, maxx) = body.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    assert!((minx + maxx).abs() < 0.05, "not centred: {minx}..{maxx}");
}

#[test]
fn evaluation_speed() {
    let m = model();
    let s = spec(|s| {
        s.global.sex = 0.37;
        s.global.age_years = 41.0;
        s.global.asymmetry = 0.3;
    });
    m.evaluate(&s); // decode the targets once
    let start = Instant::now();
    let runs = 10;
    for _ in 0..runs {
        std::hint::black_box(m.evaluate(&s));
    }
    let per = start.elapsed() / runs;
    println!("evaluate: {per:?} per character");
    // Generous bound for unoptimised test builds; the release WASM figure is checked in the app.
    assert!(per.as_millis() < 250, "evaluate took {per:?}");
}
