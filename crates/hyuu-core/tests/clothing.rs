//! Clothes on real bodies (needs the asset pack, like `realistic_pack.rs`).

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use hyuu_core::assets::PartKind;
use hyuu_core::clothing::*;
use hyuu_core::dress::{bind_body, body_normals, dress, garment_maps, Dressed};
use hyuu_core::garment::{self, GarmentFile, ImportedMesh};
use hyuu_core::mesh::measure_height_m;
use hyuu_core::morph::MorphModel;
use hyuu_core::{CharacterSpec, ValidatedSpec};

fn model() -> &'static MorphModel {
    static MODEL: OnceLock<MorphModel> = OnceLock::new();
    MODEL.get_or_init(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/public/assets/realistic.hyab");
        let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("{} is missing; build it with: cargo run --release -p import-makehuman -- --fetch", path.display()));
        MorphModel::from_bytes(&bytes).expect("asset pack loads")
    })
}

fn spec(edit: impl FnOnce(&mut CharacterSpec)) -> ValidatedSpec {
    let mut s = CharacterSpec::default();
    edit(&mut s);
    s.validate().expect("valid spec").0
}

type Edit = fn(&mut CharacterSpec);

/// Very different bodies: average, tall heavy man, chibi-like, small child, big bust.
const BODIES: &[(&str, Edit)] = &[
    ("default", |_| {}),
    ("heavy", |s| {
        s.global.sex = 1.0;
        s.global.body_fat = 1.0;
        s.global.height_cm = 195.0;
    }),
    ("muscular", |s| {
        s.global.sex = 1.0;
        s.global.muscle = 1.0;
    }),
    ("child", |s| {
        s.global.age_years = 6.0;
        s.global.height_cm = 115.0;
    }),
    ("procedural", |s| {
        s.generator = hyuu_core::spec::Generator::Procedural;
        s.procedural.head_size = 1.5;
        s.procedural.thigh_length = -1.0;
        s.procedural.shin_length = -1.0;
    }),
];

fn wear(body: Edit, garments: Vec<Garment>) -> (ValidatedSpec, Vec<[f32; 3]>, Dressed) {
    let sp = spec(|s| {
        body(s);
        s.clothing.garments = garments;
    });
    let e = model().evaluate(&sp);
    let d = dress(model(), sp.spec(), &e.positions, &|_| None);
    (sp, e.positions, d)
}

fn check_mesh(what: &str, d: &Dressed, body: &[[f32; 3]]) {
    let h = 2.5;
    for g in &d.garments {
        let n = g.positions.len();
        assert!(n > 20 && !g.indices.is_empty(), "{what}: {} is empty", g.name);
        assert!(g.indices.len() % 3 == 0 && g.indices.iter().all(|&i| (i as usize) < n), "{what}: bad indices");
        assert_eq!((g.normals.len(), g.uvs.len(), g.skin.len()), (n, n, n), "{what}");
        assert!(g.sources.is_empty() || g.sources.len() == n, "{what}");
        for p in &g.positions {
            assert!(p.iter().all(|v| v.is_finite() && v.abs() < h), "{what}: {} has a vertex at {p:?}", g.name);
        }
        assert!(g.normals.iter().flatten().chain(g.uvs.iter().flatten()).all(|v| v.is_finite()), "{what}: {} normals/uvs", g.name);
        for s in &g.skin {
            let total: f32 = s.iter().map(|x| x.1).sum();
            assert!((total - 1.0).abs() < 1e-3, "{what}: {} weights sum to {total}", g.name);
        }
        let low = g.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        assert!(low > -1e-4, "{what}: {} goes {low} below the floor", g.name);
    }
    assert!(d.hidden.is_empty() || d.hidden.len() == body.len());
}

#[test]
fn every_designed_kind_fits_every_body() {
    for &(name, body) in BODIES {
        for kind in GarmentKind::DESIGNED {
            let (_, base, d) = wear(body, vec![Garment::designed(kind)]);
            let what = format!("{name}/{kind:?}");
            assert_eq!(d.garments.len(), 1, "{what}");
            check_mesh(&what, &d, &base);
            assert!(if kind.is_footwear() { d.lift > 0.01 } else { d.lift < 0.0101 }, "{what}: lift {}", d.lift);
        }
    }
}

#[test]
fn garments_stay_outside_the_body() {
    // Each outer-shell point of a tight garment lies outside the skin it follows.
    for &(name, body) in BODIES {
        for kind in [GarmentKind::TShirt, GarmentKind::Leggings, GarmentKind::Trousers, GarmentKind::Bra, GarmentKind::Gloves] {
            let (_, base, d) = wear(body, vec![Garment::designed(kind)]);
            let normals = body_normals(model(), &base);
            let g = &d.garments[0];
            let mut inside = 0;
            let mut n = 0;
            for (p, s) in g.positions.iter().zip(&g.sources) {
                let w: f32 = s.iter().map(|x| x.1).sum();
                let flat = model().clothing_template().smoothed_under_cloth();
                if w < 0.5 || s.iter().any(|x| x.1 > 0.0 && flat.contains(&x.0)) {
                    continue;
                }
                let at = |a: &[[f32; 3]]| -> [f32; 3] { std::array::from_fn(|k| s.iter().map(|&(v, w)| a[v as usize][k] * w).sum()) };
                let (b, nn) = (at(&base), at(&normals));
                let off = (0..3).map(|k| (p[k] - b[k]) * nn[k]).sum::<f32>();
                n += 1;
                if off < 0.0002 {
                    inside += 1;
                }
            }
            assert!(n > 100, "{name}/{kind:?}");
            assert_eq!(inside, 0, "{name}/{kind:?}: {inside} of {n} points inside the body");
        }
    }
}

#[test]
fn layers_stack_outward_whatever_the_list_order() {
    // Sweater listed first still goes over the T-shirt.
    let (_, base, d) = wear(|_| {}, vec![Garment::designed(GarmentKind::Coat), Garment::designed(GarmentKind::TShirt), Garment::designed(GarmentKind::Bra)]);
    let layers: Vec<Layer> = d.garments.iter().map(|g| g.layer).collect();
    assert_eq!(layers, [Layer::Underwear, Layer::Base, Layer::Coat]);
    // Mean distance from the body grows with each layer, over chest points all three cover.
    let normals = body_normals(model(), &base);
    let mean = |i: usize| {
        let g = &d.garments[i];
        let (mut t, mut n) = (0.0, 0);
        for (p, s) in g.positions.iter().zip(&g.sources) {
            let v = s[0].0 as usize;
            if s[0].1 > 0.99 && (1.2..1.3).contains(&base[v][1]) && base[v][2] > 0.05 {
                t += (0..3).map(|k| (p[k] - base[v][k]) * normals[v][k]).sum::<f32>();
                n += 1;
            }
        }
        (n > 0).then(|| t / n as f32).unwrap_or(f32::NAN)
    };
    let m = [mean(0), mean(1), mean(2)];
    assert!(m[0] < m[1] && m[1] < m[2], "{m:?}");
}

#[test]
fn soles_lift_but_height_stays_barefoot() {
    let (sp, base, d) = wear(|s| s.global.height_cm = 170.0, vec![Garment::designed(GarmentKind::Shoes)]);
    assert!((measure_height_m(&base, Some(model().body_mask())).unwrap() - 1.7).abs() < 0.001, "{}", sp.spec().global.height_cm);
    assert!((0.015..0.05).contains(&d.lift), "lift {}", d.lift);
    let mut lifted = base.clone();
    d.lift_body(&mut lifted);
    let low = d.garments[0].positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    assert!(low.abs() < 1e-4, "soles at {low}");
    assert!((lifted[0][1] - base[0][1] - d.lift).abs() < 1e-6);
}

#[test]
fn covered_skin_is_hidden_and_the_rest_shows() {
    let r = &model().pack().render;
    let ix = model().group_indices("body").unwrap();
    let (_, _, naked) = wear(|_| {}, vec![]);
    assert_eq!(naked.visible(ix, &r.source_vertex).len(), ix.len());
    let (_, base, d) = wear(|_| {}, vec![Garment::designed(GarmentKind::Bodysuit)]);
    let left = d.visible(ix, &r.source_vertex);
    assert!(left.len() < ix.len() * 8 / 10 && !left.is_empty(), "{} of {}", left.len(), ix.len());
    // Head stays.
    for (v, &h) in d.hidden.iter().enumerate() {
        assert!(!h || base[v][1] < 1.55, "head vertex {v} hidden at {}", base[v][1]);
    }
    let mut g = Garment::designed(GarmentKind::Bodysuit);
    g.hide_body = false;
    // Only the privates (not part of the body group) and skin flatter cloth covers stay hidden.
    assert!(wear(|_| {}, vec![g]).2.visible(ix, &r.source_vertex).len() * 100 > ix.len() * 98);
}

#[test]
fn settings_change_the_cut() {
    let area = |g: Garment| wear(|_| {}, vec![g]).2.garments[0].positions.iter().fold([f32::MAX, f32::MIN], |a, p| [a[0].min(p[1]), a[1].max(p[0].abs())]);
    let with = |kind, f: fn(&mut Design)| {
        let mut g = Garment::designed(kind);
        f(&mut g.design);
        g
    };
    // Longer dress reaches lower, longer sleeves reach further out.
    let short = area(with(GarmentKind::Dress, |d| d.length = Some(0.5)));
    let long = area(with(GarmentKind::Dress, |d| d.length = Some(1.0)));
    assert!(long[0] < 0.2 && short[0] > 0.4, "{short:?} {long:?}");
    let ts = area(with(GarmentKind::Shirt, |d| d.sleeve_length = Some(0.2)));
    let ls = area(with(GarmentKind::Shirt, |d| d.sleeve_length = Some(1.0)));
    assert!(ls[1] > ts[1] + 0.15, "{ts:?} {ls:?}");
}

#[test]
fn makehuman_clothes_fit_every_body() {
    let ids: Vec<(String, bool)> = model().pack().parts.iter().filter(|p| p.kind == PartKind::Clothing).map(|p| (p.id.clone(), p.tags.iter().any(|t| t == "shoes"))).collect();
    assert_eq!(ids.len(), 20);
    for &(name, body) in BODIES {
        for (id, shoes) in &ids {
            let g = Garment { kind: GarmentKind::Asset, asset: Some(format!("builtin:{id}")), ..Garment::default() };
            let (_, base, d) = wear(body, vec![g]);
            assert!(d.missing.is_empty() && d.garments.len() == 1, "{id}");
            check_mesh(&format!("{name}/{id}"), &d, &base);
            assert!(!shoes || d.lift > 0.0, "{name}/{id} should lift");
            let maps = garment_maps(model().pack(), &d.garments[0].look, 256);
            assert!(maps.color.is_some_and(|c| c.starts_with(b"\x89PNG")), "{id} colour map");
        }
    }
    let (_, _, d) = wear(|_| {}, vec![Garment { kind: GarmentKind::Asset, asset: Some("builtin:nope".into()), ..Garment::default() }]);
    assert_eq!(d.missing, ["builtin:nope"]);
}

#[test]
fn an_imported_garment_follows_another_body() {
    // A band around the waist of the default body, bound, then worn by a heavy one.
    let sp = spec(|_| {});
    let e = model().evaluate(&sp);
    let n = 48;
    let mut mesh = ImportedMesh { positions: vec![], uvs: vec![], indices: vec![], texture_png: None, notes: vec![] };
    for r in 0..2 {
        for k in 0..n {
            let t = std::f32::consts::TAU * k as f32 / n as f32;
            mesh.positions.push([0.17 * t.sin(), 1.02 + 0.08 * r as f32, 0.14 * t.cos()]);
            mesh.uvs.push([k as f32 / n as f32, r as f32]);
        }
    }
    for k in 0..n as u32 {
        let k2 = (k + 1) % n as u32;
        let m = n as u32;
        mesh.indices.extend_from_slice(&[k, k2, m + k2, k, m + k2, m + k]);
    }
    let normals = body_normals(model(), &e.positions);
    let original = mesh.positions.clone();
    let (file, notes) = garment::bind(mesh, &bind_body(model(), &e.positions, &normals), "My belt", Layer::Accessory, false).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let file = GarmentFile::from_json(&file.to_json()).unwrap();
    let file = Arc::new(file);
    let worn = |body: Edit| {
        let sp = spec(|s| {
            body(s);
            s.clothing.garments = vec![Garment { kind: GarmentKind::Asset, asset: Some(format!("user:{}", file.id)), ..Garment::default() }];
        });
        let e = model().evaluate(&sp);
        dress(model(), sp.spec(), &e.positions, &|id| (id == file.id).then(|| file.clone()))
    };
    let same = worn(|_| {});
    let err = same.garments[0].positions.iter().zip(&original).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(err < 0.002, "on the body it was made for, it moved {err} m");
    let width = |d: &Dressed| d.garments[0].positions.iter().map(|p| p[0].abs()).fold(0.0, f32::max);
    let heavy = worn(|s| {
        s.global.sex = 1.0;
        s.global.body_fat = 1.0;
    });
    assert!(width(&heavy) > width(&same) + 0.02, "{} {}", width(&heavy), width(&same));
}

#[test]
fn dressing_speed() {
    let outfit = vec![Garment::designed(GarmentKind::Briefs), Garment::designed(GarmentKind::Shirt), Garment::designed(GarmentKind::Trousers), Garment::designed(GarmentKind::Coat), Garment::designed(GarmentKind::Shoes)];
    wear(|_| {}, outfit.clone());
    let sp = spec(|s| s.clothing.garments = outfit);
    let e = model().evaluate(&sp);
    let t = Instant::now();
    for _ in 0..5 {
        dress(model(), sp.spec(), &e.positions, &|_| None);
    }
    let ms = t.elapsed().as_secs_f64() * 200.0;
    println!("full outfit: {ms:.1} ms");
    assert!(cfg!(debug_assertions) || ms < 120.0, "{ms} ms");
}

#[test]
fn built_in_outfits_dress_every_body() {
    let outfits: Vec<_> = hyuu_core::library::builtin_presets().into_iter().filter(|p| p.category == hyuu_core::preset::PresetCategory::Outfit).collect();
    assert!(outfits.len() >= 14);
    for p in &outfits {
        let (dressed, _) = hyuu_core::preset::apply_preset(&spec(|_| {}), p, hyuu_core::preset::Side::Both).unwrap();
        let garments = dressed.spec().clothing.garments.clone();
        for &(name, body) in BODIES {
            let (_, base, d) = wear(body, garments.clone());
            let what = format!("{}/{name}", p.name);
            assert!(d.missing.is_empty(), "{what}: {:?}", d.missing);
            assert_eq!(d.garments.len(), garments.len(), "{what}");
            check_mesh(&what, &d, &base);
        }
    }
}

/// Widest reach round an axis per 30 degrees, for points in a height band.
fn reach(g: &hyuu_core::dress::GarmentMesh, y: [f32; 2], c: [f32; 2]) -> [f32; 12] {
    let mut out = [0f32; 12];
    for p in g.positions.iter().filter(|p| p[1] > y[0] && p[1] < y[1] && p[0] > 0.0) {
        let (dx, dz) = (p[0] - c[0], p[2] - c[1]);
        let k = (dx.atan2(dz).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * 12.0) as usize % 12;
        out[k] = out[k].max((dx * dx + dz * dz).sqrt());
    }
    out
}

#[test]
fn tall_boots_go_over_trousers() {
    for &(name, body) in &BODIES[..3] {
        let (_, _, d) = wear(body, vec![Garment::designed(GarmentKind::Trousers), Garment::designed(GarmentKind::Boots)]);
        let (trousers, boots) = (&d.garments[0], &d.garments[1]);
        let top = boots.positions.iter().map(|p| p[1]).fold(0.0, f32::max);
        for i in 0..8 {
            let y = top - 0.03 - 0.025 * i as f32;
            let ring: Vec<_> = boots.positions.iter().filter(|p| p[0] > 0.0 && (p[1] - y).abs() < 0.01).collect();
            let c = [ring.iter().map(|p| p[0]).sum::<f32>() / ring.len() as f32, ring.iter().map(|p| p[2]).sum::<f32>() / ring.len() as f32];
            let (t, b) = (reach(trousers, [y - 0.006, y + 0.006], c), reach(boots, [y - 0.012, y + 0.012], c));
            for k in 0..12 {
                assert!(t[k] < b[k] + 0.001, "{name}: trousers through the boot at {y} ({} > {})", t[k], b[k]);
            }
        }
    }
}

#[test]
fn shirts_tuck_into_trousers() {
    let low = |g: Vec<Garment>| wear(|_| {}, g).2.garments[0].positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    let mut shirt = Garment::designed(GarmentKind::Shirt);
    shirt.design.length = Some(0.5);
    let loose = low(vec![shirt.clone()]);
    let tucked = low(vec![shirt.clone(), Garment::designed(GarmentKind::Trousers)]);
    let under_skirt = low(vec![shirt, Garment::designed(GarmentKind::Skirt)]);
    assert!(tucked > loose + 0.1 && (under_skirt - loose).abs() < 1e-4, "{loose} {tucked} {under_skirt}");
}

/// Seen from the front, no skin is in front of a top, however it fits and
/// whatever the shape under it.
#[test]
fn skin_never_shows_through_a_top() {
    use hyuu_core::preset::{apply_preset, PresetCategory, Side};
    let m = model();
    let r = &m.pack().render;
    let chests: Vec<_> = hyuu_core::library::builtin_presets().into_iter().filter(|p| p.category == PresetCategory::Chest).collect();
    for kind in ["tank_top", "t_shirt", "dress"] {
        for fit in [0.08, 0.2, 0.5] {
            for (i, height) in [(0, 165.0), (1, 60.0), (2, 420.0), (3, 180.0), (4, 150.0)] {
                let mut s = CharacterSpec::default();
                s.global.sex = 0.0;
                s.global.bust_size = 0.4 + 0.2 * i as f32;
                s.global.height_cm = height;
                s.clothing = serde_json::from_str(&format!(r##"{{"garments":[{{"kind":"{kind}","design":{{"fit":{fit}}}}}]}}"##)).unwrap();
                let v = apply_preset(&s.validate().unwrap().0, &chests[i], Side::Both).unwrap().0;
                let e = m.evaluate(&v).positions;
                let d = dress(m, v.spec(), &e, &|_| None);
                let sk = hyuu_core::rig::ue_skeleton(m.pack(), &e);
                let at = |n: &str| sk.bones[sk.index(n).unwrap()].head[1];
                let k = height as f32 / 170.0;
                let (lo, hi) = (at("spine_03") - 0.05 * k, at("spine_05"));
                let mut grid = std::collections::HashMap::<(i32, i32), (f32, f32)>::new();
                let mut splat = |q: [[f32; 3]; 3], cloth: bool| {
                    for a in 0..=8 {
                        for b in 0..=8 - a {
                            let (a, b) = (a as f32 / 8.0, b as f32 / 8.0);
                            let p: [f32; 3] = std::array::from_fn(|j| q[0][j] * (1.0 - a - b) + q[1][j] * a + q[2][j] * b);
                            if p[1] > lo && p[1] < hi && p[0].abs() < 0.1 * k {
                                let c = grid.entry(((p[0] / k * 400.0).floor() as i32, (p[1] / k * 400.0).floor() as i32)).or_insert((-1e3, -1e3));
                                if cloth { c.0 = c.0.max(p[2]) } else { c.1 = c.1.max(p[2]) }
                            }
                        }
                    }
                };
                for t in d.garments[0].indices.chunks_exact(3) {
                    splat([0, 1, 2].map(|j| d.garments[0].positions[t[j] as usize]), true);
                }
                for t in d.visible(m.group_indices("body").unwrap(), &r.source_vertex).chunks_exact(3) {
                    splat([0, 1, 2].map(|j| e[r.source_vertex[t[j] as usize] as usize]), false);
                }
                // Where only the back of the garment is behind it, it's the neckline.
                let middle = sk.bones[sk.index("spine_03").unwrap()].head[2] + 0.03 * k;
                let through = grid.values().filter(|(c, s)| *c > middle && *s > *c + 0.0005 * k).count();
                assert_eq!(through, 0, "{kind} fit {fit} {height} cm, {}", chests[i].id);
            }
        }
    }
}

/// Hair is pressed in under hats and hoods.
#[test]
fn hair_stays_under_hats() {
    let m = model();
    for hat in [r#"{"kind":"beanie"}"#, r#"{"kind":"hoodie","design":{"hood":true}}"#] {
        let mut s = CharacterSpec::default();
        s.hair.scalp.style = Some("builtin:short02".into());
        s.clothing = serde_json::from_str(&format!(r#"{{"garments":[{hat}]}}"#)).unwrap();
        let v = s.validate().unwrap().0;
        let e = m.evaluate(&v).positions;
        let d = dress(m, v.spec(), &e, &|_| None);
        let part = m.pack().part(PartKind::Hair, "short02").unwrap();
        let mut hair = hyuu_core::parts::fit_part(part, &e);
        let free = hair.iter().map(|p| p[1]).fold(0.0, f32::max);
        d.tuck_hair(&mut hair);
        let (tucked, top) = (hair.iter().map(|p| p[1]).fold(0.0, f32::max), d.garments[0].positions.iter().map(|p| p[1]).fold(0.0, f32::max));
        assert!(tucked < top && tucked < free, "{hat}: hair {tucked}, hat {top}, untucked {free}");
    }
}

/// A dress worn with leggings keeps its skirt, whichever was put on first.
#[test]
fn a_dress_is_not_tucked_into_leggings() {
    let low = |json: &str| {
        let mut s = CharacterSpec::default();
        s.clothing = serde_json::from_str(json).unwrap();
        let v = s.validate().unwrap().0;
        let e = model().evaluate(&v).positions;
        let d = dress(model(), v.spec(), &e, &|_| None);
        let g = d.garments.iter().find(|g| g.name == "Dress").unwrap();
        g.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min)
    };
    let a = low(r#"{"garments":[{"kind":"leggings"},{"kind":"dress"}]}"#);
    let b = low(r#"{"garments":[{"kind":"dress"},{"kind":"leggings"}]}"#);
    assert!((a - b).abs() < 1e-4 && a < 0.8, "{a} {b}");
}
