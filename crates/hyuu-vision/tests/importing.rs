//! From readings to characters: what was read ends up on the character, and
//! the rules hold whatever was read. Needs the asset pack.

use hyuu_core::morph::MorphModel;
use hyuu_core::random::Rng;
use hyuu_core::surface::Image;
use hyuu_core::{CharacterSpec, ValidatedSpec};
use hyuu_vision::import::{import, is_safe, overlay, Group, Height, Options};
use hyuu_vision::labels::{chosen, choices, INPUT, NUMBERS};
use hyuu_vision::picture::Figure;
use hyuu_vision::reading::{Area, Estimate, Mask, Point, Reading};
use hyuu_vision::sample::{character, setup, Library};

fn model() -> MorphModel {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/public/assets/realistic.hyab");
    MorphModel::from_bytes(&std::fs::read(path).expect("the asset pack")).unwrap()
}

/// A picture of a character and what a perfect reader would say about it.
fn picture(model: &MorphModel, spec: &ValidatedSpec, seed: u32) -> (Image, Reading) {
    let mut figure = Figure::new(model, spec, 512, &|_| None).unwrap();
    let set = setup(&mut Rng::new(seed), &mut figure);
    let shot = figure.draw(&set.camera, INPUT as u32, INPUT as u32, 2, set.lights);
    let n = INPUT as f32;
    let s = spec.spec();
    let numbers = NUMBERS
        .iter()
        .map(|k| match (k.key, k.get(s)) {
            ("view.sin", _) => Estimate { value: set.camera.yaw.to_radians().sin(), spread: 0.02 },
            ("view.cos", _) => Estimate { value: set.camera.yaw.to_radians().cos(), spread: 0.02 },
            (_, Some(v)) => Estimate { value: k.encode(v), spread: 0.02 },
            _ => Estimate { value: 0.0, spread: 1.0 },
        })
        .collect();
    let all = choices(model.pack());
    let choices = all
        .iter()
        .map(|c| {
            let on = chosen(c, s).unwrap_or(0);
            (0..c.options.len()).map(|i| if i == on { 0.97 } else { 0.03 / c.options.len() as f32 }).collect()
        })
        .collect();
    let r = Reading {
        points: figure.joints.iter().map(|p| set.camera.place(*p)).map(|q| Point { x: q[0] * n, y: q[1] * n, spread: 0.01 * n, seen: if q.iter().all(|v| (0.0..1.0).contains(v)) { 1.0 } else { 0.0 } }).collect(),
        mask: Mask { area: Area { x: 0.0, y: 0.0, w: n, h: n }, width: INPUT, height: INPUT, parts: shot.parts.iter().map(|p| *p as u8).collect() },
        head: None,
        numbers,
        choices,
        yaw: Estimate { value: set.camera.yaw, spread: 3.0 },
    };
    (shot.image, r)
}

fn value(s: &CharacterSpec, key: &str) -> f32 {
    NUMBERS.iter().find(|n| n.key == key).unwrap().get(s).unwrap()
}

fn with_privates(age: f32) -> ValidatedSpec {
    let mut s = CharacterSpec::default();
    s.global.age_years = age;
    s.privates.enabled = true;
    s.validate().unwrap().0
}

const FLAT: f32 = 0.4;

#[test]
fn what_was_read_ends_up_on_the_character() {
    let model = model();
    let library = Library::builtin();
    let base = CharacterSpec::default().validate().unwrap().0;
    let all = choices(model.pack());
    let (mut agree, mut total) = (0, 0);
    let still = Options { refine: false, ..Options::default() };
    for seed in 0..8 {
        let truth = character(9_100_000 + seed, &model, &library).unwrap();
        let view = picture(&model, &truth, seed);
        let out = import(&model, &base, std::slice::from_ref(&view), &vec![FLAT; NUMBERS.len()], &still, &|_| None, &mut |_| true).unwrap();
        let (got, want) = (out.spec.spec(), truth.spec());
        for key in ["global.age_years", "global.sex", "global.body_fat", "proportions.head_size", "region.nose.width"] {
            let wide = if key == "global.age_years" { 1.0 } else { 0.03 };
            assert!((value(got, key) - value(want, key)).abs() < wide, "seed {seed} {key}: {} instead of {}", value(got, key), value(want, key));
        }
        for c in &all {
            if let (Some(a), Some(b)) = (chosen(c, got), chosen(c, want)) {
                total += 1;
                agree += (a == b) as i32;
                if a != b {
                    println!("seed {seed} {}: {} instead of {}", c.key, c.options[a], c.options[b]);
                }
            }
        }
        assert!(is_safe(base.spec(), &out));
        assert!(!got.privates.enabled);
    }
    println!("{agree} of {total} choices");
    assert!(agree as f32 > 0.95 * total as f32, "{agree} of {total}");
}

#[test]
fn privates_are_never_turned_on_and_go_off_for_young_figures() {
    let model = model();
    let library = Library::builtin();
    let still = Options { refine: false, ..Options::default() };
    let run = |base: &ValidatedSpec, view: &(Image, Reading), o: &Options| import(&model, base, std::slice::from_ref(view), &vec![FLAT; NUMBERS.len()], o, &|_| None, &mut |_| true).unwrap();
    let mut seen = [false; 2];
    for seed in 0..60 {
        let truth = character(9_200_000 + seed, &model, &library).unwrap();
        let age = truth.spec().global.age_years;
        let young = age < 17.0;
        if (!young && age < 19.0) || seen[young as usize] {
            continue;
        }
        seen[young as usize] = true;
        let view = picture(&model, &truth, seed);
        let plain = run(&CharacterSpec::default().validate().unwrap().0, &view, &still);
        assert!(!plain.spec.spec().privates.enabled);
        let on = run(&with_privates(30.0), &view, &still);
        assert_eq!(on.spec.spec().privates.enabled, !young, "read age {age}");
        // The user keeping the body as it is doesn't get around it.
        for take in [vec![Group::Face], vec![Group::Style], vec![]] {
            let o = Options { take, locked: vec!["global.age_years".into()], refine: false, ..Options::default() };
            let kept = run(&with_privates(30.0), &view, &o);
            assert!(!(young && kept.spec.spec().privates.enabled));
            assert!(is_safe(with_privates(30.0).spec(), &kept));
        }
        if seen == [true; 2] {
            break;
        }
    }
    assert_eq!(seen, [true; 2]);
}

#[test]
fn locked_values_stay_and_height_can_be_measured() {
    let model = model();
    let library = Library::builtin();
    let mut base = CharacterSpec::default();
    base.global.proportions.head_size = 0.77;
    base.global.body_fat = 0.11;
    let base = base.validate().unwrap().0;
    // A whole dressed adult.
    let (truth, view) = (0..200)
        .find_map(|seed| {
            let t = character(9_300_000 + seed, &model, &library).ok()?;
            if t.spec().global.age_years < 20.0 {
                return None;
            }
            let v = picture(&model, &t, seed);
            (v.1.points.iter().all(|p| p.seen > 0.5) && v.1.yaw.value.abs() < 30.0).then_some((t, v))
        })
        .unwrap();
    let (top, sole) = (view.1.points[0], view.1.points.iter().map(|p| p.y).fold(0.0, f32::max));
    let cm = truth.spec().global.height_cm;
    let o = Options {
        take: vec![Group::Body],
        locked: vec!["proportions.head_size".into(), "global.body_fat".into()],
        height: Height::Reference { view: 0, a: [top.x, top.y], b: [top.x, sole], cm },
        ..Options::default()
    };
    let out = import(&model, &base, std::slice::from_ref(&view), &vec![FLAT; NUMBERS.len()], &o, &|_| None, &mut |_| true).unwrap();
    let s = out.spec.spec();
    assert_eq!((s.global.proportions.head_size, s.global.body_fat), (0.77, 0.11));
    assert_eq!(s.hair, base.spec().hair);
    assert_eq!(s.clothing, base.spec().clothing);
    assert!((s.global.height_cm / cm - 1.0).abs() < 0.12, "{} instead of {cm}", s.global.height_cm);
    assert!(out.placed[0].overlap > 0.6, "{}", out.placed[0].overlap);
    let shown = overlay(&model, &out.spec, &out.placed[0], &view.1, (view.0.width, view.0.height), 200, &|_| None).unwrap();
    assert_eq!((shown.width, shown.height), (200, 200));
    assert!(shown.rgba.chunks_exact(4).filter(|p| p[3] > 200).count() > 1500);
    // Stopping works.
    assert!(import(&model, &base, &[view], &vec![FLAT; NUMBERS.len()], &o, &|_| None, &mut |_| false).is_err());
}

#[test]
fn works_without_a_reader() {
    let model = model();
    let base = with_privates(30.0);
    let img = Image { width: 300, height: 500, rgba: vec![200; 300 * 500 * 4] };
    let r = Reading::by_hand(Area { x: 40.0, y: 20.0, w: 220.0, h: 460.0 });
    // A useless known length is refused before the slow part starts.
    for (view, b, cm) in [(0, [50.0, 51.0], 180.0), (0, [50.0, 400.0], 0.0), (0, [f32::NAN, 400.0], 180.0), (3, [50.0, 400.0], 180.0)] {
        let o = Options { height: Height::Reference { view, a: [50.0, 50.0], b, cm }, ..Options::default() };
        let mut started = false;
        assert!(import(&model, &base, &[(img.clone(), r.clone())], &[], &o, &|_| None, &mut |_| { started = true; true }).is_err());
        assert!(!started);
    }
    let out = import(&model, &base, &[(img, r)], &[], &Options::default(), &|_| None, &mut |_| true).unwrap();
    assert!(out.placed[0].overlap > 0.6, "{}", out.placed[0].overlap);
    assert_eq!(out.spec.spec().surface, base.spec().surface);
    assert!(is_safe(base.spec(), &out));
}
