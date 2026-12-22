//! Random characters and pictures of them, for training and testing the
//! reader. Everyone is an ordinary dressed character.

use std::collections::HashMap;

use hyuu_core::clothing::{Garment, GarmentKind, Layer, Pattern};
use hyuu_core::color::Rgb;
use hyuu_core::morph::{typical_height_cm, MorphModel};
use hyuu_core::preset::{apply_preset, Preset, PresetCategory, Side};
use hyuu_core::random::{randomize, RandomizeOptions, Rng};
use hyuu_core::{CharacterSpec, ValidatedSpec};
use hyuu_export::thumbnail::{dress_decently, Lights};

use crate::labels::{keypoint, set_design, Slot, STYLES};
use crate::picture::{head_box, Camera, Figure};
use crate::posing;

/// Presets by what they are for.
pub struct Library {
    all: Vec<Preset>,
    styles: HashMap<String, Preset>,
}

impl Library {
    pub fn builtin() -> Library {
        let all = hyuu_core::library::builtin_presets();
        let styles = all.iter().filter(|p| STYLES.contains(&p.id.as_str())).map(|p| (p.id.clone(), p.clone())).collect();
        Library { all, styles }
    }

    fn of(&self, c: PresetCategory) -> Vec<&Preset> {
        self.all.iter().filter(|p| p.category == c).collect()
    }
}

fn random_color(rng: &mut Rng) -> Rgb {
    if rng.chance(0.35) {
        let v = rng.range(0.03, 0.97);
        let t = rng.normal(0.03);
        return Rgb([v + t, v, v - t].map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
    }
    // Hue, saturation, value.
    let (h, s, v) = (rng.unit() * 6.0, rng.range(0.15, 0.95), rng.range(0.15, 0.98));
    let f = |n: f32| {
        let k = (n + h) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    Rgb([f(5.0), f(3.0), f(1.0)].map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8))
}

fn random_garment(rng: &mut Rng, slot: Slot) -> Garment {
    let mut g = Garment::designed(*rng.pick(slot.kinds()).expect("a slot has kinds"));
    vary(rng, &mut g);
    g
}

/// Different cut and colours for a garment.
fn vary(rng: &mut Rng, g: &mut Garment) {
    let usual = g.design.resolve(g.kind);
    for key in g.kind.settings() {
        if !rng.chance(0.6) {
            continue;
        }
        let v = match *key {
            "sleeve_length" => {
                if rng.chance(0.5) { rng.range(0.0, 1.0) } else { usual.sleeve_length }
            }
            "length" => match g.kind {
                GarmentKind::Shorts => rng.range(0.15, 0.5),
                GarmentKind::Trousers | GarmentKind::Leggings => rng.range(0.6, 1.0),
                GarmentKind::Skirt | GarmentKind::Dress => rng.range(0.4, 1.0),
                GarmentKind::Swimsuit | GarmentKind::Shoes | GarmentKind::Beanie | GarmentKind::Cap | GarmentKind::Gloves => continue,
                _ => (usual.length + rng.normal(0.1)).clamp(0.22, 1.0),
            },
            "neckline" => (usual.neckline + rng.normal(0.08)).clamp(0.0, 0.32),
            "fit" => (usual.fit + rng.normal(0.18)).clamp(0.0, 1.0),
            "flare" => (usual.flare + rng.normal(0.25).abs()).clamp(0.0, 1.0),
            "open_front" => if rng.chance(0.4) { 0.0 } else { rng.range(0.05, 0.7) },
            "hood" => rng.chance(0.5) as u8 as f32,
            _ => continue,
        };
        set_design(&mut g.design, key, v);
    }
    g.fabric.color = Some(random_color(rng));
    if rng.chance(0.18) {
        g.fabric.pattern = *rng.pick(&[Pattern::Stripes, Pattern::VerticalStripes, Pattern::Checks, Pattern::Plaid, Pattern::PolkaDots]).unwrap();
        g.fabric.pattern_color = random_color(rng);
        g.fabric.pattern_scale_cm = rng.range(2.0, 14.0);
    }
}

fn random_outfit(rng: &mut Rng) -> Vec<Garment> {
    let mut out = vec![Garment::designed(GarmentKind::Briefs)];
    if rng.chance(0.2) {
        out.push(random_garment(rng, Slot::OnePiece));
    } else {
        out.push(random_garment(rng, Slot::Bottom));
        out.push(random_garment(rng, Slot::Top));
        // A coat over a sweater is fine; both go by their usual layers.
    }
    if rng.chance(0.25) {
        out.push(random_garment(rng, Slot::Over));
    }
    if rng.chance(0.7) {
        out.push(random_garment(rng, Slot::Feet));
    }
    if rng.chance(0.12) {
        out.push(random_garment(rng, Slot::Hands));
    }
    if rng.chance(0.12) {
        out.push(random_garment(rng, Slot::Hat));
    }
    out
}

/// A random dressed character. Same seed, same character.
pub fn character(seed: u32, model: &MorphModel, library: &Library) -> Result<ValidatedSpec, String> {
    let mut rng = Rng::new(seed ^ 0x51AD_17E5);
    let fantasy = rng.chance(0.25);
    let o = RandomizeOptions {
        seed,
        fantasy,
        outfit: true,
        from_presets: rng.chance(0.5),
        amount: rng.range(0.7, 1.6),
        ..Default::default()
    };
    let mut s = randomize(&CharacterSpec::default(), &o, Some(model.pack()), &library.all);
    // The reader has to tell ages, so there are some young people too.
    if rng.chance(0.24) {
        s.global.age_years = rng.range(5.0, 18.0).round();
        s.global.height_cm = typical_height_cm(s.global.age_years, s.global.sex) as f64 * rng.range(0.94, 1.06) as f64;
        s.hair.facial.style = None;
    }
    if rng.chance(0.12) {
        s.surface.skin.custom_color = Some(random_color(&mut rng));
    }
    if rng.chance(0.25) {
        s.surface.hair_color = random_color(&mut rng);
    }
    if rng.chance(0.3) {
        s.surface.eye_color = random_color(&mut rng);
    }
    let minor = s.global.age_years < 18.0;
    if minor || rng.chance(0.65) {
        s.clothing.garments = random_outfit(&mut rng);
    } else {
        for g in &mut s.clothing.garments {
            if g.kind != GarmentKind::Asset && rng.chance(0.5) {
                vary(&mut rng, g);
            }
        }
    }
    if minor {
        // Everyday clothes only.
        let plain = |g: &Garment| !matches!(g.kind, GarmentKind::Swimsuit | GarmentKind::Bodysuit | GarmentKind::Bra);
        s.clothing.garments.retain(plain);
    }
    s.privates = Default::default();
    dress_decently(&mut s);
    let (mut v, _) = s.validate().map_err(|e| e.to_string())?;
    if fantasy && rng.chance(0.35) {
        if let Some(p) = rng.pick(&library.of(PresetCategory::FantasyRace)) {
            let clothes = v.spec().clothing.clone();
            v = apply_preset(&v, p, Side::Both).map_err(|e| e.to_string())?.0;
            v = v.edit(|s| s.clothing = clothes).map_err(|e| e.to_string())?.0;
        }
    }
    // Half realistic, the rest over the drawn styles.
    if rng.chance(0.6) {
        let id = *rng.pick(&STYLES).unwrap();
        if let Some(p) = library.styles.get(id) {
            v = apply_preset(&v, p, Side::Both).map_err(|e| e.to_string())?.0;
        }
    }
    Ok(v.edit(|s| {
        s.privates = Default::default();
        dress_decently(s);
        // Garments sit where they usually do.
        s.clothing.garments.iter_mut().for_each(|g| g.layer = g.layer.filter(|l| *l != Layer::Underwear));
    })
    .map_err(|e| e.to_string())?
    .0)
}

/// How one picture is taken.
pub struct Setup {
    pub camera: Camera,
    pub lights: Lights,
    /// The close-up of the head: middle and side in the picture.
    pub head: ([f32; 2], f32),
}

/// Poses the figure and picks a camera and light.
pub fn setup(rng: &mut Rng, figure: &mut Figure) -> Setup {
    figure.pose(&posing::random(rng));
    // From the front mostly, then half turned, from the side and from behind.
    let yaw = match (rng.unit() * 100.0) as u32 {
        0..=39 => rng.normal(9.0),
        40..=74 => rng.range(-65.0, 65.0),
        75..=87 => rng.range(65.0, 115.0) * if rng.chance(0.5) { 1.0 } else { -1.0 },
        _ => 180.0 + rng.normal(35.0),
    };
    let pelvis = figure.joints[keypoint("pelvis")];
    let top = figure.joints[keypoint("head_top")];
    let tan_half = rng.range(0.07, 0.42);
    let tall = top[1].max(0.3);
    let mut cam = Camera {
        yaw,
        pitch: rng.normal(6.0) + rng.range(-4.0, 10.0),
        roll: if rng.chance(0.25) { rng.normal(6.0) } else { 0.0 },
        target: [pelvis[0], tall * 0.52, pelvis[2]],
        distance: tall * 0.62 / tan_half,
        tan_half,
        center: [0.0; 2],
        zoom: 1.0,
    };
    // Big wings may leave the picture.
    let all = rng.chance(0.5);
    let (lo, hi) = figure.bounds(&cam, |p| all || p != crate::labels::Part::Fantasy);
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(0.01);
    let mut middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut zoom = 2.0 / size * rng.range(0.62, 1.03);
    if rng.chance(0.2) {
        // A portrait: down to the chest, waist or knees.
        let head = cam.project(top);
        let zoomed = rng.range(1.25, 3.2);
        middle = [head[0], hi[1] - size / zoomed / 2.0 * 0.9];
        zoom *= zoomed;
    }
    // The rest of the room is on any side.
    let room = (1.0 - zoom * size / 2.0).max(0.0);
    cam.center = [middle[0] + rng.range(-room, room) / zoom, middle[1] + rng.range(-room, room) / zoom];
    cam.zoom = zoom;
    let points: Vec<[f32; 2]> = figure.joints.iter().map(|p| cam.place(*p)).collect();
    let (mid, side) = head_box(&points);
    let side = side * rng.range(0.85, 1.25);
    let head = ([mid[0] + rng.normal(0.05) * side, mid[1] + rng.normal(0.05) * side], side);
    let lights = Lights {
        key: [rng.range(-1.0, 1.0), rng.range(-0.1, 1.0), rng.range(0.25, 1.0)],
        key_power: rng.range(0.9, 2.1),
        fill_power: rng.range(0.1, 0.7),
        rim_power: rng.range(0.0, 0.8),
        sky: rng.range(0.2, 0.75),
    };
    Setup { camera: cam, lights, head }
}
