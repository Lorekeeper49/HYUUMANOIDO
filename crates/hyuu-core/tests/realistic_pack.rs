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
fn anime_keeps_the_exact_height_and_changes_the_face() {
    let real = spec(|s| s.global.height_cm = 158.0);
    let anime = spec(|s| {
        s.global.height_cm = 158.0;
        s.style = hyuu_core::style::builtin(hyuu_core::style::ANIME_PRESET).unwrap();
    });
    let (a, b) = (model().evaluate(&real), model().evaluate(&anime));
    let h = measure_height_m(&b.positions, Some(model().body_mask())).unwrap();
    assert!((h - 1.58).abs() < 0.001, "{h}");
    let moved = a.positions.iter().zip(&b.positions).filter(|(p, q)| (0..3).any(|k| (p[k] - q[k]).abs() > 0.002)).count();
    assert!(moved > 1000, "{moved}");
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

// ---------------------------------------------------------------- Phase 4: parts and surface

use hyuu_core::assets::PartKind;
use hyuu_core::parts::{fit_part, missing_styles, selected_parts, style_options};
use hyuu_core::color::Rgb;
use hyuu_core::surface::{EyeBaker, SkinBaker};

fn centroid(points: &[[f32; 3]]) -> [f32; 3] {
    let mut c = [0f32; 3];
    for p in points {
        for k in 0..3 {
            c[k] += p[k] / points.len() as f32;
        }
    }
    c
}

fn group_centroid(base: &[[f32; 3]], group: &str) -> [f32; 3] {
    let g = model().pack().vertex_group(group).unwrap();
    centroid(&g.vertices.iter().map(|&v| base[v as usize]).collect::<Vec<_>>())
}

#[test]
fn default_character_shows_every_part_kind() {
    let s = spec(|_| {});
    let parts = selected_parts(model().pack(), s.spec());
    for kind in [PartKind::Eyes, PartKind::Teeth, PartKind::Tongue, PartKind::Eyebrows, PartKind::Eyelashes, PartKind::Hair] {
        assert!(parts.iter().any(|p| p.kind == kind), "{kind:?} missing");
    }
    assert!(missing_styles(model().pack(), s.spec()).is_empty());
    let options = style_options(model().pack());
    assert_eq!(options.iter().find(|o| o.0 == "scalp").unwrap().1.len(), 11, "10 hair meshes + buzz cut");
}

#[test]
fn parts_follow_the_body() {
    for s in [
        spec(|_| {}),
        spec(|s| {
            s.global.age_years = 6.0;
            s.global.height_cm = 115.0;
        }),
        spec(|s| {
            s.global.height_cm = 210.0;
            s.global.body_fat = 1.0;
            s.global.proportions.head_size = 1.0;
        }),
    ] {
        let e = model().evaluate(&s);
        let parts = selected_parts(model().pack(), s.spec());
        let head_top = e.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        for p in parts {
            let fitted = fit_part(p, &e.positions);
            let c = centroid(&fitted);
            match p.kind {
                PartKind::Eyes => {
                    let eyes = centroid(&[group_centroid(&e.positions, "joint-l-eye"), group_centroid(&e.positions, "joint-r-eye")]);
                    let d = ((c[0] - eyes[0]).powi(2) + (c[1] - eyes[1]).powi(2) + (c[2] - eyes[2]).powi(2)).sqrt();
                    assert!(d < 0.02, "eyes {d:.3} m from the eye sockets");
                }
                PartKind::Teeth | PartKind::Tongue => {
                    let mouth = group_centroid(&e.positions, "helper-tongue");
                    assert!((c[1] - mouth[1]).abs() < 0.03, "{:?} not in the mouth", p.kind);
                }
                PartKind::Hair => {
                    let top = fitted.iter().map(|q| q[1]).fold(f32::MIN, f32::max);
                    assert!((top - head_top).abs() < 0.06, "hair top {top:.3} vs head top {head_top:.3}");
                }
                _ => {}
            }
        }
    }
}

#[test]
fn skin_and_eye_textures_follow_the_options() {
    let pack = model().pack();
    let t = Instant::now();
    let skin = SkinBaker::new(pack, 512).unwrap();
    let setup = t.elapsed();
    let mean = |img: &hyuu_core::surface::Image| -> [f64; 3] {
        let mut s = [0f64; 3];
        for px in img.rgba.chunks_exact(4) {
            for k in 0..3 {
                s[k] += px[k] as f64;
            }
        }
        s.map(|v| v / (img.rgba.len() / 4) as f64)
    };
    let t = Instant::now();
    let light = skin.bake(spec(|s| s.surface.skin.melanin = 0.05).spec());
    let bake = t.elapsed();
    let dark = skin.bake(spec(|s| s.surface.skin.melanin = 0.95).spec());
    assert!(mean(&light)[0] > mean(&dark)[0] + 60.0);
    let freckled = skin.bake(spec(|s| {
        s.surface.details.freckles = 1.0;
        s.surface.details.moles = 1.0;
        s.surface.details.vitiligo = 0.5;
    }).spec());
    assert_ne!(freckled.rgba, skin.bake(spec(|_| {}).spec()).rgba);
    // A beard on a child is not painted.
    let child = |beard: bool| skin.bake(spec(|s| {
        s.global.age_years = 8.0;
        s.global.height_cm = 128.0;
        if beard {
            s.hair.facial.style = Some("builtin:full_beard".into());
        }
    }).spec());
    assert_eq!(child(true).rgba, child(false).rgba);
    println!("skin 512: setup {setup:?}, bake {bake:?}");

    let eyes = EyeBaker::new(pack).unwrap();
    let blue = eyes.bake(spec(|s| s.surface.eye_color = Rgb::new(0x20, 0x60, 0xD0)).spec());
    let hetero = eyes.bake(spec(|s| {
        s.surface.eye_color = Rgb::new(0x20, 0x60, 0xD0);
        s.surface.eye_color_right = Some(Rgb::new(0x30, 0xA0, 0x40));
    }).spec());
    let iris_mean = |img: &hyuu_core::surface::Image, left: bool| -> [f64; 3] {
        let d = pack.eye.irises.iter().find(|d| d.left == left).unwrap();
        let (w, h) = (img.width as f32, img.height as f32);
        let mut s = [0f64; 3];
        let mut n = 0.0;
        for y in 0..img.height {
            for x in 0..img.width {
                let uv = [(x as f32 + 0.5) / w, 1.0 - (y as f32 + 0.5) / h];
                let r = (uv[0] - d.center[0]).hypot(uv[1] - d.center[1]);
                if r > d.radius * 0.4 && r < d.radius * 0.8 {
                    let o = ((y * img.width + x) * 4) as usize;
                    for k in 0..3 {
                        s[k] += img.rgba[o + k] as f64;
                    }
                    n += 1.0;
                }
            }
        }
        s.map(|v| v / n)
    };
    let b = iris_mean(&blue, true);
    assert!(b[2] > b[0] + 30.0, "left iris should be blue: {b:?}");
    let r = iris_mean(&hetero, false);
    assert!(r[1] > r[2] && r[1] > r[0], "right iris should be green: {r:?}");
    assert_eq!(iris_mean(&hetero, true), b, "left eye unchanged");
}

#[test]
fn skeleton_follows_the_body_and_matches_the_mannequin_layout() {
    use hyuu_core::rig::{ue_skeleton, ue_weights};
    let m = model();
    for height in [120.0, 175.0, 210.0] {
        let e = m.evaluate(&spec(|s| s.global.height_cm = height));
        let sk = ue_skeleton(m.pack(), &e.positions);
        let names: Vec<&str> = sk.bones.iter().map(|b| b.name.as_str()).collect();
        for n in ["root", "pelvis", "spine_01", "spine_05", "neck_01", "neck_02", "head", "clavicle_l", "upperarm_r", "lowerarm_l", "hand_r", "thumb_03_l", "index_metacarpal_r", "pinky_03_l", "thigh_l", "calf_r", "foot_l", "ball_r", "ik_hand_gun", "jaw", "eye_l"] {
            assert!(names.contains(&n), "missing bone {n}");
        }
        let mut uniq = names.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), names.len(), "bone names are unique");
        let bone = |n: &str| &sk.bones[sk.index(n).unwrap()];
        let h = height as f32 / 100.0;
        assert_eq!(bone("root").head, [0.0; 3]);
        assert!(bone("head").head[1] > 0.8 * h && bone("head").head[1] < 0.95 * h, "head joint height");
        assert!(bone("pelvis").head[1] > 0.45 * h && bone("pelvis").head[1] < 0.62 * h, "pelvis height");
        assert!(bone("hand_l").head[0] > 0.1 * h && bone("hand_r").head[0] < -0.1 * h, "character's left is +X");
        assert!(bone("foot_l").head[1] < 0.1 * h);
        for (i, b) in sk.bones.iter().enumerate() {
            assert!(b.parent.is_none_or(|p| p < i), "{} comes after its parent", b.name);
        }
        let w = ue_weights(m.pack(), &sk);
        let body = m.pack().vertex_group("body").unwrap();
        for &v in &body.vertices {
            let s: f32 = w[v as usize].iter().map(|x| x.1).sum();
            assert!((s - 1.0).abs() < 1e-4, "weights of vertex {v} sum to {s}");
        }
        // The left hand's vertices are driven by left-arm bones.
        let hand_tip = body.vertices.iter().copied().max_by(|&a, &b| e.positions[a as usize][0].total_cmp(&e.positions[b as usize][0])).unwrap();
        let bones_of_tip: Vec<&str> = w[hand_tip as usize].iter().filter(|x| x.1 > 0.0).map(|x| sk.bones[x.0 as usize].name.as_str()).collect();
        assert!(bones_of_tip.iter().all(|n| n.ends_with("_l")), "{bones_of_tip:?}");
    }
}

#[test]
fn face_shapes_move_the_right_way() {
    use hyuu_core::rig::face_shapes;
    let m = model();
    let e = m.evaluate(&spec(|_| {}));
    let shapes = face_shapes(m.pack(), &e.positions);
    assert_eq!(shapes.len(), 52);
    let shape = |n: &str| shapes.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("{n}"));
    // Mean offset of the moved vertices on one side (x sign), or all.
    let mean = |n: &str, side: f32| -> [f32; 3] {
        let s = shape(n);
        let sel: Vec<_> = s.deltas.iter().filter(|(v, _)| side == 0.0 || e.positions[*v as usize][0] * side > 0.002).collect();
        assert!(!sel.is_empty(), "{n} moves nothing on side {side}");
        let k = 1.0 / sel.len() as f32;
        sel.iter().fold([0.0; 3], |a, (_, d)| [a[0] + d[0] * k, a[1] + d[1] * k, a[2] + d[2] * k])
    };
    for s in &shapes {
        assert!(!s.deltas.is_empty(), "{} moves nothing", s.name);
    }
    let amount = |n: &str, side: f32| -> f32 {
        shape(n).deltas.iter().filter(|(v, _)| e.positions[*v as usize][0] * side > 0.002).map(|(_, d)| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()).sum()
    };
    for n in ["mouthSmile", "mouthFrown", "mouthDimple", "mouthStretch", "cheekSquint", "browDown", "eyeSquint", "mouthPress", "noseSneer", "eyeBlink", "mouthUpperUp"] {
        let (l, r) = (format!("{n}Left"), format!("{n}Right"));
        assert!(amount(&l, 1.0) > 3.0 * amount(&l, -1.0), "{l} is on the character's left");
        assert!(amount(&r, -1.0) > 3.0 * amount(&r, 1.0), "{r} is on the character's right");
    }
    assert!(mean("jawOpen", 0.0)[1] < -0.001, "jawOpen lowers the jaw");
    assert!(mean("eyeBlinkLeft", 1.0)[1] < -0.0005, "eyeBlinkLeft lowers the left upper lid");
    assert!(mean("mouthSmileLeft", 1.0)[1] > 0.0005, "mouthSmileLeft raises the left corner");
    assert!(mean("mouthLeft", 0.0)[0] > 0.0005, "mouthLeft moves toward the character's left");
    assert!(mean("jawLeft", 0.0)[0] > 0.0005, "jawLeft moves toward the character's left");
    assert!(mean("browInnerUp", 0.0)[1] > 0.0005);
    assert!(mean("tongueOut", 0.0)[2] > 0.002, "tongue comes forward");
    // Looking in turns the left eye's front toward the nose (-X).
    let eye_front = |n: &str| {
        let s = shape(n);
        let g = m.pack().vertex_group("helper-l-eye").expect("left eye helper");
        let front = g.vertices.iter().copied().max_by(|&a, &b| e.positions[a as usize][2].total_cmp(&e.positions[b as usize][2])).unwrap();
        s.deltas.iter().find(|(v, _)| *v == front).map(|x| x.1).unwrap_or([0.0; 3])
    };
    assert!(eye_front("eyeLookInLeft")[0] < -0.0005, "{:?}", eye_front("eyeLookInLeft"));
    assert!(eye_front("eyeLookOutLeft")[0] > 0.0005, "{:?}", eye_front("eyeLookOutLeft"));
    assert!(eye_front("eyeLookUpLeft")[1] > 0.0005);
}

#[test]
fn bust_is_measured_like_a_tape_measure() {
    use hyuu_core::measure::{cup_for_difference, difference_for_cup};
    use hyuu_core::morph::BustTarget;
    let m = model();
    let measure = |bust: f32| {
        let s = spec(|s| {
            s.global.sex = 0.0;
            s.global.bust_size = bust;
        });
        let body = m.evaluate(&s);
        m.measure_bust(&s, &body.positions).expect("bust measures")
    };
    // An average adult woman at 1.70 m: underbust around 70-80 cm, a few inches more at the bust.
    let avg = measure(0.5);
    assert!((68.0..82.0).contains(&avg.underbust_cm), "{avg:?}");
    assert!((2.0 * 2.54..7.0 * 2.54).contains(&avg.difference_cm()), "{avg:?}");
    // Bigger values give bigger busts, past the slider too, over the same ribcage.
    let mut last = measure(0.0);
    for v in [0.25, 0.5, 0.75, 1.0, 1.5, 2.0] {
        let now = measure(v);
        assert!(now.bust_cm > last.bust_cm + 1.0, "{v}: {now:?} after {last:?}");
        assert!((now.underbust_cm - avg.underbust_cm).abs() < 0.5, "{v}: {now:?}");
        last = now;
    }
    // Typing a cup finds a size that measures as that cup.
    let base = spec(|s| s.global.sex = 0.0);
    for cup in ["B", "DD", "H", "L"] {
        let v = m.bust_size_for(&base, BustTarget::DifferenceCm(difference_for_cup(cup).unwrap())).expect(cup);
        assert_eq!(cup_for_difference(measure(v).difference_cm()), cup, "{cup} -> {v}");
    }
    let v = m.bust_size_for(&base, BustTarget::BustCm(100.0)).unwrap();
    assert!((measure(v).bust_cm - 100.0).abs() < 0.5);
    // No cap: far past the slider is found too.
    let v = m.bust_size_for(&base, BustTarget::BustCm(250.0)).unwrap();
    assert!(v > 2.0 && (measure(v).bust_cm - 250.0).abs() < 1.0, "{v}");
    // A male chest has no cup to speak of.
    let male = spec(|s| s.global.sex = 1.0);
    let g = m.bust_size_for(&male, BustTarget::DifferenceCm(difference_for_cup("G").unwrap()));
    assert!(g.is_none(), "male G -> {g:?}");
}

#[test]
fn procedural_segments_keep_the_exact_height() {
    let m = model();
    let leg = |sp: &ValidatedSpec| -> f32 {
        let e = m.evaluate(sp);
        let sk = hyuu_core::rig::ue_skeleton(m.pack(), &e.positions);
        let j = |n: &str| sk.bones[sk.index(n).unwrap()].head;
        let (hip, foot) = (j("thigh_l"), j("foot_l"));
        hip[1] - foot[1]
    };
    let plain = spec(|s| s.generator = hyuu_core::spec::Generator::Procedural);
    let long = spec(|s| {
        s.generator = hyuu_core::spec::Generator::Procedural;
        s.procedural.thigh_length = 1.0;
        s.procedural.shin_length = 1.0;
        s.procedural.head_size = 0.5;
        s.procedural.chest_size = 0.8;
        s.global.height_cm = 183.0;
    });
    // Neutral procedural = the morph body.
    assert_eq!(m.evaluate(&plain).positions, m.evaluate(&spec(|_| {})).positions);
    let e = m.evaluate(&long);
    let h = measure_height_m(&e.positions, Some(m.body_mask())).unwrap();
    assert!((h - 1.83).abs() < 0.001, "{h}");
    // Longer legs: a bigger share of the height, even after scaling to 183 cm.
    let (a, b) = (leg(&plain) / 1.70, leg(&long) / 1.83);
    assert!(b > a * 1.15, "{a} {b}");
    assert!(e.positions.iter().all(|p| p.iter().all(|v| v.is_finite())));
}

#[test]
fn fantasy_parts_sit_on_the_body() {
    use hyuu_core::fantasy::*;
    let m = model();
    for style in 0..4 {
        let sp = spec(|s| {
            s.fantasy = FantasyParts {
                horns: Some(Horns { style: [HornStyle::Straight, HornStyle::Curved, HornStyle::Ram, HornStyle::Antlers][style], ..Default::default() }),
                ears: Some(AnimalEars { style: [EarStyle::Cat, EarStyle::Fox, EarStyle::Wolf, EarStyle::Rabbit][style], ..Default::default() }),
                tail: Some(Tail { style: [TailStyle::Cat, TailStyle::Fox, TailStyle::Reptile, TailStyle::Demon][style], ..Default::default() }),
                fins: Some(Fins { back: 1.0, forearms: 1.0, calves: 1.0, head: 1.0, color: None }),
                crest: Some(Crest { style: [CrestStyle::Spikes, CrestStyle::Ridge, CrestStyle::Feathers, CrestStyle::Spikes][style], ..Default::default() }),
                tusks: Some(Tusks::default()),
                wings: Some(Wings { style: [WingStyle::Feathered, WingStyle::Bat, WingStyle::Butterfly, WingStyle::Dragonfly][style], ..Default::default() }),
            };
        });
        let e = m.evaluate(&sp);
        let b = build(m, sp.spec(), &e.positions);
        let names: Vec<&str> = b.meshes.iter().map(|m| m.name).collect();
        assert_eq!(names, ["Horns", "AnimalEars", "Tail", "Fins", "Crest", "Tusks", "Wings"], "style {style}");
        let bones = |p: &str| b.bones.iter().filter(|x| x.name.starts_with(p)).count();
        assert_eq!((bones("tail_"), bones("wing_")), (TAIL_BONES, if style < 2 { 6 } else { 4 }));
        for (i, x) in b.bones.iter().enumerate() {
            assert!(!matches!(x.parent, BoneParent::Part(p) if p >= i), "{} comes before its parent", x.name);
        }
        for mesh in &b.meshes {
            let n = mesh.positions.len();
            assert!(n > 20 && mesh.indices.len() % 3 == 0 && mesh.indices.iter().all(|&i| (i as usize) < n), "{}", mesh.name);
            assert_eq!(mesh.normals.len(), n);
            assert_eq!(mesh.attach.len(), n);
            assert!(mesh.positions.iter().chain(&mesh.normals).all(|p| p.iter().all(|v| v.is_finite())), "{}", mesh.name);
            // Every vertex near the body vertex it follows.
            let far = mesh.positions.iter().zip(&mesh.attach).map(|(p, &a)| {
                let q = e.positions[a as usize];
                ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
            });
            let max = far.fold(0.0f32, f32::max);
            assert!(max < if mesh.name == "Wings" { 1.6 } else { 0.9 }, "{} reaches {max} m from its anchor", mesh.name);
            let top = mesh.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            match mesh.name {
                "Horns" | "AnimalEars" | "Crest" => assert!(top > 1.55, "{} top {top}", mesh.name),
                "Tail" => assert!(mesh.bone_weights.len() == n && top < 1.4, "tail top {top}"),
                "Wings" => {
                    assert_eq!(mesh.bone_weights.len(), n);
                    // The same on both sides, behind the chest, and wide open.
                    let side = |k: f32| mesh.positions.iter().map(|p| p[0] * k).fold(f32::MIN, f32::max);
                    assert!((side(1.0) - side(-1.0)).abs() < 0.03 && side(1.0) > 0.4, "wings reach {} and {}", side(1.0), side(-1.0));
                    assert!(mesh.positions.iter().all(|p| p[2] < 0.12), "a wing comes through the chest");
                }
                _ => {}
            }
        }
        // Parts don't change the measured height.
        let h = measure_height_m(&e.positions, Some(m.body_mask())).unwrap();
        assert!((h - 1.70).abs() < 0.001);
    }
}

/// Beards are hair on the face: longer settings hang lower, children have
/// none, and only stubble is still drawn on the skin.
#[test]
fn beards_are_hair() {
    let m = model();
    let skin = hyuu_core::surface::SkinBaker::new(m.pack(), 256).unwrap();
    let man = |style: Option<&str>, length: f32, age: f32| {
        spec(|s| {
            s.global.sex = 1.0;
            s.global.age_years = age;
            s.hair.facial = hyuu_core::spec::HairPart { style: style.map(String::from), density: 1.0, length };
        })
    };
    let beard = |sp: &hyuu_core::ValidatedSpec| {
        let e = m.evaluate(sp);
        hyuu_core::fantasy::build(m, sp.spec(), &e.positions).meshes.into_iter().find(|x| x.name == "Beard").map(|b| (b, e.positions))
    };
    for (id, _) in hyuu_core::beard::STYLES {
        let mut last = f32::MAX;
        for length in [0.1, 0.4, 0.8, 1.2] {
            let sp = man(Some(id), length, 40.0);
            let (b, body) = beard(&sp).expect(id);
            let n = b.positions.len();
            assert!((1_000..45_000).contains(&n), "{id} {length}: {n} vertices");
            assert!(b.normals.len() == n && b.uvs.len() == n && b.attach.len() == n && b.indices.iter().all(|&i| (i as usize) < n));
            assert!(b.positions.iter().chain(&b.normals).all(|p| p.iter().all(|v| v.is_finite())));
            assert!(b.positions.iter().all(|p| p[1] < 1.62 && p[1] > 0.8), "{id} {length} leaves the face");
            let low = b.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            assert!(low <= last + 0.004, "{id}: longer hair ends higher");
            last = low;
            // Follows the skin right under it.
            for (p, &a) in b.positions.iter().zip(&b.attach).take(300) {
                let q = body[a as usize];
                assert!((0..3).all(|k| (p[k] - q[k]).abs() < 0.03));
            }
            assert_eq!(skin.bake(sp.spec()).rgba, skin.bake(man(None, length, 40.0).spec()).rgba, "{id} is still painted");
        }
    }
    let low = |l: f32| beard(&man(Some("builtin:full_beard"), l, 60.0)).unwrap().0.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    assert!(low(0.25) - low(1.0) > 0.14, "long beards hang down");
    assert!(beard(&man(Some("builtin:full_beard"), 0.5, 11.0)).is_none());
    assert!(beard(&man(Some("builtin:stubble"), 0.5, 40.0)).is_none());
    assert_ne!(skin.bake(man(Some("builtin:stubble"), 0.15, 40.0).spec()).rgba, skin.bake(man(None, 0.15, 40.0).spec()).rgba);
}

/// Hunching moves the head forward and the shoulders with it, keeps the feet
/// where they are, and still reaches the exact height.
#[test]
fn posture_bends_the_spine_and_keeps_the_height() {
    use hyuu_core::rig::ue_skeleton;
    let m = model();
    let head = |p: f32| {
        let e = m.evaluate(&spec(|s| s.frame.posture = p));
        let h = measure_height_m(&e.positions, Some(m.body_mask())).unwrap();
        assert!((h - 1.70).abs() < 1e-3, "posture {p}: {h}");
        let sk = ue_skeleton(m.pack(), &e.positions);
        let at = |n: &str| sk.bones[sk.index(n).unwrap()].head;
        (at("head")[2] - at("foot_l")[2], at("spine_05")[2] - at("pelvis")[2])
    };
    let (up, mid, down) = (head(-1.0), head(0.0), head(1.0));
    assert!(down.0 > mid.0 + 0.05 && down.1 > mid.1, "hunched {down:?}, average {mid:?}");
    assert!(up.0 < mid.0 && up.1 < mid.1, "upright {up:?}, average {mid:?}");
    // Typed far past the slider: still a finite body of the right height.
    head(100.0);
}
