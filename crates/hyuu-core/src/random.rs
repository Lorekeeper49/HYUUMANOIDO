//! The seeded randomizer: a new character from a seed, for the parts of the
//! character the user picks. The same seed and options always give the same
//! character. The result goes through validation like anything else, so the
//! hard rules (privates on adults only) still apply; privates are never
//! touched here.

use serde::{Deserialize, Serialize};

use crate::assets::AssetPack;
use crate::catalog::{Sidedness, REGIONS};
use crate::color::Rgb;
use crate::fantasy::{AnimalEars, Crest, CrestStyle, EarStyle, FantasyParts, Fins, HornStyle, Horns, Tail, TailStyle, Tusks, WingStyle, Wings};
use crate::preset::{apply_preset, Preset, PresetCategory, Side};
use crate::spec::{CharacterSpec, Generator};

/// What to randomize.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RandomizeOptions {
    pub seed: u32,
    /// Sex, age, height, build, proportions, frame and body regions.
    pub body: bool,
    /// Head and face regions.
    pub face: bool,
    /// Skin tone and details, eye colour.
    pub skin: bool,
    /// Hair styles and colour.
    pub hair: bool,
    /// Add, change or remove fantasy parts.
    pub fantasy: bool,
    /// Dress the character in an outfit preset.
    pub outfit: bool,
    /// Draw shapes, skin, hair and fantasy parts from the presets given.
    pub from_presets: bool,
    pub keep_sex: bool,
    pub keep_age: bool,
    pub keep_height: bool,
    /// How far from average, 0..1 (1 = the usual spread of people; more is wilder).
    pub amount: f32,
}

impl Default for RandomizeOptions {
    fn default() -> Self {
        Self { seed: 1, body: true, face: true, skin: true, hair: true, fantasy: false, outfit: false, from_presets: false, keep_sex: false, keep_age: false, keep_height: false, amount: 1.0 }
    }
}

/// SplitMix64: small, fast and the same on every platform.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(0x9E37_79B9_7F4A_7C15 ^ ((seed as u64) << 17 | seed as u64))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in 0..1.
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }

    /// Normal with mean 0 and standard deviation `sd`.
    pub fn normal(&mut self, sd: f32) -> f32 {
        let u = self.unit().max(1e-7);
        let v = self.unit();
        sd * (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            Some(&items[(self.next_u64() % items.len() as u64) as usize])
        }
    }
}

const EYES: &[u32] = &[0x5A3B22, 0x3B2414, 0x7A5230, 0x4F6B8A, 0x6E8FAE, 0x5E7A4A, 0x7F8A5A, 0x8A7550, 0x4A4E57, 0x2E1D12];
const HAIR: &[u32] = &[0x14100E, 0x2A1E17, 0x3B2A1E, 0x5A3E2B, 0x7B5A3C, 0xA07850, 0xC9A26B, 0xE2C895, 0x8C3B1E, 0xB0552A, 0x5C2A1C];
const GREY: &[u32] = &[0x8A8580, 0xB5B0AA, 0xD8D4CF];

fn hex(c: u32) -> Rgb {
    Rgb([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}

/// A new character from `base` with the chosen parts randomized. `presets`
/// are what [`RandomizeOptions::outfit`] and `from_presets` choose from.
pub fn randomize(base: &CharacterSpec, o: &RandomizeOptions, pack: Option<&AssetPack>, presets: &[Preset]) -> CharacterSpec {
    let mut s = base.clone();
    let mut rng = Rng::new(o.seed);
    let k = o.amount.max(0.0);
    s.seed = o.seed;
    if o.body {
        let g = &mut s.global;
        if !o.keep_sex {
            g.sex = if rng.chance(0.15) { rng.unit() } else if rng.chance(0.5) { rng.range(0.0, 0.15) } else { rng.range(0.85, 1.0) };
        }
        if !o.keep_age {
            g.age_years = (18.0 + rng.unit().powf(1.4) * 62.0).round();
        }
        if !o.keep_height {
            let mean = 162.0 + 14.0 * g.sex as f64;
            g.height_cm = ((mean + (rng.normal(7.0 * k.max(0.05)) as f64)).clamp(120.0, 230.0) * 10.0).round() / 10.0;
        }
        g.body_fat = (0.45 + rng.normal(0.18 * k)).clamp(0.0, 1.0);
        g.muscle = (0.5 + rng.normal(0.18 * k)).clamp(0.0, 1.0);
        g.bust_size = (0.5 + rng.normal(0.2 * k)).clamp(0.0, 1.5);
        g.asymmetry = rng.range(0.03, 0.2);
        let p = &mut g.proportions;
        p.head_size = rng.normal(0.25 * k).clamp(-1.0, 1.0);
        p.torso_length = rng.normal(0.25 * k).clamp(-1.0, 1.0);
        p.arm_length = rng.normal(0.25 * k).clamp(-1.0, 1.0);
        p.leg_length = rng.normal(0.25 * k).clamp(-1.0, 1.0);
        // Ancestry: random blend of the same names.
        let keys: Vec<String> = g.ancestry.keys().cloned().collect();
        let raw: Vec<f32> = keys.iter().map(|_| -rng.unit().max(1e-6).ln()).collect();
        let total: f32 = raw.iter().sum();
        for (key, w) in keys.into_iter().zip(raw) {
            g.ancestry.insert(key, w / total);
        }
        let f = &mut s.frame;
        for v in [&mut f.neck_length, &mut f.neck_thickness, &mut f.shoulder_width, &mut f.hip_width, &mut f.glutes, &mut f.posture] {
            *v = rng.normal(0.25 * k).clamp(-1.0, 1.0);
        }
        if s.generator == Generator::Procedural {
            let p = &mut s.procedural;
            for v in [
                &mut p.head_size, &mut p.neck_length, &mut p.neck_thickness, &mut p.torso_length, &mut p.chest_size, &mut p.waist_size, &mut p.hip_size,
                &mut p.upper_arm_length, &mut p.upper_arm_thickness, &mut p.forearm_length, &mut p.forearm_thickness, &mut p.hand_size,
                &mut p.thigh_length, &mut p.thigh_thickness, &mut p.shin_length, &mut p.shin_thickness, &mut p.foot_size,
            ] {
                *v = rng.normal(0.2 * k);
            }
        }
    }
    const FACE: &[&str] = &["head", "eyes", "ears", "nose", "mouth", "jaw", "cheeks"];
    for region in REGIONS {
        let face = FACE.contains(&region.key);
        if (face && !o.face) || (!face && !o.body) {
            continue;
        }
        let sd = if face { 0.3 } else { 0.2 } * k;
        let mut values = std::collections::BTreeMap::new();
        for c in region.controls() {
            let v = if c.min < 0.0 { rng.normal(sd).clamp(-1.0, 1.0) } else if rng.chance(0.4) { (rng.normal(sd).abs()).min(1.0) } else { 0.0 };
            if v.abs() > 0.02 {
                values.insert(c.key.to_string(), (v * 100.0).round() / 100.0);
            }
        }
        let parts: Vec<String> = match region.sidedness {
            Sidedness::LeftRight => vec![format!("{}_l", region.key), format!("{}_r", region.key)],
            _ => vec![region.key.to_string()],
        };
        for name in parts {
            if let Some(part) = s.regions.part_mut(&name) {
                part.preset = None;
                part.values = values.clone();
            }
        }
    }
    if o.skin {
        let sk = &mut s.surface.skin;
        sk.melanin = rng.unit();
        sk.hemoglobin = rng.range(0.3, 0.7);
        sk.custom_color = None;
        let d = &mut s.surface.details;
        d.freckles = if rng.chance(0.25) { rng.range(0.1, 0.7) } else { 0.0 };
        d.moles = rng.range(0.0, 0.4);
        d.wrinkles = rng.range(0.0, 0.2);
        d.pores = rng.range(0.3, 0.7);
        d.vitiligo = if rng.chance(0.03) { rng.range(0.2, 0.6) } else { 0.0 };
        s.surface.eye_color = hex(*rng.pick(EYES).unwrap());
        s.surface.eye_color_right = None;
    }
    if o.hair {
        let old = s.global.age_years > 50.0 && rng.chance((s.global.age_years - 50.0) / 30.0);
        s.surface.hair_color = hex(*rng.pick(if old { GREY } else { HAIR }).unwrap());
        if let Some(pack) = pack {
            let opts = crate::parts::style_options(pack);
            let slot = |name: &str| opts.iter().find(|(n, _)| *n == name).map(|(_, v)| v.iter().map(|o| o.id.clone()).collect::<Vec<_>>()).unwrap_or_default();
            let scalp = slot("scalp");
            s.hair.scalp.style = if rng.chance(0.06) { None } else { rng.pick(&scalp).cloned() };
            let brows = slot("eyebrows");
            if let Some(b) = rng.pick(&brows) {
                s.hair.eyebrows.style = Some(b.clone());
            }
            let facial = slot("facial");
            s.hair.facial.style = if s.global.sex > 0.6 && rng.chance(0.4) { rng.pick(&facial).cloned() } else { None };
            s.hair.facial.density = rng.range(0.4, 1.0);
            s.hair.facial.length = rng.range(0.1, 0.6);
            s.hair.body.style = if rng.chance(0.4) { slot("body").first().cloned() } else { None };
            s.hair.body.density = rng.range(0.1, 0.7);
        }
    }
    if o.fantasy {
        s.fantasy = random_fantasy(&mut rng, k);
        // From their own numbers, so older seeds keep everything else.
        s.fantasy.wings = random_wings(&mut Rng::new(o.seed ^ 0x3176_5), k);
    }
    // After everything above, so seeds without presets keep their characters.
    if o.from_presets {
        draw_from_presets(&mut s, o, &mut rng, k, presets);
    }
    if o.outfit {
        draw(&mut s, &mut rng, presets, PresetCategory::Outfit, |p| !tagged(p, "beach"));
    }
    s
}

fn tagged(p: &Preset, tag: &str) -> bool {
    p.tags.iter().any(|t| t == tag)
}

/// Applies a random preset of a category; leaves the character alone if there is none.
fn draw(s: &mut CharacterSpec, rng: &mut Rng, presets: &[Preset], category: PresetCategory, fits: impl Fn(&Preset) -> bool) {
    let of: Vec<&Preset> = presets.iter().filter(|p| p.category == category && fits(p)).collect();
    let Some(&p) = rng.pick(&of) else { return };
    let applied = s.clone().validate().ok().and_then(|(v, _)| apply_preset(&v, p, Side::Both).ok());
    if let Some((v, _)) = applied {
        *s = v.spec().clone();
    }
}

fn draw_from_presets(s: &mut CharacterSpec, o: &RandomizeOptions, rng: &mut Rng, k: f32, presets: &[Preset]) {
    use PresetCategory as C;
    // Presets show a feature clearly; people have it to some degree, on top
    // of a little of everything else.
    let degree = |rng: &mut Rng| rng.range(0.35, 1.0) * k.min(2.0);
    let round = |v: f32| (v * 100.0).round() / 100.0;
    if o.body && rng.chance(0.75) {
        let was = s.frame.clone();
        draw(s, rng, presets, C::Frame, |p| !tagged(p, "elderly"));
        let d = degree(rng);
        let f = &mut s.frame;
        for (v, w) in [
            (&mut f.neck_length, was.neck_length), (&mut f.neck_thickness, was.neck_thickness), (&mut f.shoulder_width, was.shoulder_width),
            (&mut f.hip_width, was.hip_width), (&mut f.glutes, was.glutes), (&mut f.posture, was.posture),
        ] {
            *v = round(*v * d + w * 0.4);
        }
    }
    let regions: &[(C, &str, bool)] = &[
        (C::Head, "head", true), (C::Eyes, "eyes", true), (C::Ears, "ears", true), (C::Nose, "nose", true), (C::Mouth, "mouth", true), (C::Jaw, "jaw", true), (C::Cheeks, "cheeks", true),
        (C::Torso, "torso", false), (C::Chest, "chest", false), (C::Abdomen, "abdomen", false), (C::Arm, "arm", false), (C::Hand, "hand", false), (C::Leg, "leg", false), (C::Foot, "foot", false),
    ];
    for &(category, key, face) in regions {
        if (if face { !o.face } else { !o.body }) || !rng.chance(if face { 0.8 } else { 0.55 }) {
            continue;
        }
        let sided = matches!(category, C::Arm | C::Hand | C::Leg | C::Foot);
        let names: Vec<String> = if sided { vec![format!("{key}_l"), format!("{key}_r")] } else { vec![key.to_string()] };
        let was = s.regions.part_mut(&names[0]).map(|p| p.values.clone()).unwrap_or_default();
        draw(s, rng, presets, category, |p| o.fantasy || !tagged(p, "fantasy"));
        let d = degree(rng);
        let mut values = s.regions.part_mut(&names[0]).map(|p| p.values.clone()).unwrap_or_default();
        values.values_mut().for_each(|v| *v *= d);
        for (control, w) in was {
            *values.entry(control).or_insert(0.0) += w * 0.4;
        }
        values.values_mut().for_each(|v| *v = round(*v));
        values.retain(|_, v| v.abs() > 0.02);
        for n in &names {
            if let Some(part) = s.regions.part_mut(n) {
                part.preset = None;
                part.values = values.clone();
            }
        }
    }
    let old = s.global.age_years > 55.0;
    if o.skin {
        draw(s, rng, presets, C::Skin, |p| o.fantasy || !tagged(p, "fantasy"));
        if rng.chance(0.5) {
            draw(s, rng, presets, C::SkinDetails, |p| !tagged(p, "patches") && if old { !tagged(p, "young") } else { !tagged(p, "elderly") });
        }
    }
    if o.hair {
        let wild = o.fantasy;
        draw(s, rng, presets, C::ScalpHair, |p| (old || !tagged(p, "grey")) && (wild || !(tagged(p, "colorful") || tagged(p, "fantasy"))));
        draw(s, rng, presets, C::Eyebrows, |p| !tagged(p, "none"));
        let bearded = s.global.sex > 0.6 && rng.chance(0.4);
        draw(s, rng, presets, C::FacialHair, |p| tagged(p, "none") != bearded);
        if crate::constraints::is_adult(&s.global) {
            draw(s, rng, presets, C::BodyHair, |p| wild || !tagged(p, "fantasy"));
        }
    }
    if o.fantasy && rng.chance(0.7) {
        draw(s, rng, presets, C::FantasyParts, |_| true);
    }
}

fn random_wings(rng: &mut Rng, k: f32) -> Option<Wings> {
    let vary = |rng: &mut Rng, sd: f32| (1.0 + rng.normal(sd * k.max(0.1))).clamp(0.4, 2.0);
    rng.chance(0.2).then(|| Wings {
        style: *rng.pick(&[WingStyle::Feathered, WingStyle::Bat, WingStyle::Butterfly, WingStyle::Dragonfly]).unwrap(),
        size: vary(rng, 0.2),
        length: vary(rng, 0.15),
        width: vary(rng, 0.15),
        spread: rng.range(0.3, 1.0),
        lift: rng.normal(0.25).clamp(-0.8, 0.8),
        placement: rng.range(0.4, 0.8),
        color: None,
    })
}

fn random_fantasy(rng: &mut Rng, k: f32) -> FantasyParts {
    let mut f = FantasyParts::default();
    let vary = |rng: &mut Rng, sd: f32| (1.0 + rng.normal(sd * k.max(0.1))).clamp(0.3, 3.0);
    if rng.chance(0.3) {
        f.horns = Some(Horns {
            style: *rng.pick(&[HornStyle::Straight, HornStyle::Curved, HornStyle::Ram, HornStyle::Antlers]).unwrap(),
            size: vary(rng, 0.2),
            length: vary(rng, 0.3),
            thickness: vary(rng, 0.2),
            curve: rng.range(0.0, 1.0),
            spread: rng.range(-0.2, 0.8),
            tilt: rng.normal(0.3),
            placement: rng.range(0.1, 0.6),
            color: None,
        });
    }
    if rng.chance(0.25) {
        f.ears = Some(AnimalEars {
            style: *rng.pick(&[EarStyle::Cat, EarStyle::Fox, EarStyle::Wolf, EarStyle::Rabbit]).unwrap(),
            size: vary(rng, 0.2),
            length: vary(rng, 0.2),
            spread: rng.range(0.0, 0.6),
            droop: rng.normal(0.25),
            placement: rng.range(0.1, 0.5),
            color: None,
        });
    }
    if rng.chance(0.3) {
        f.tail = Some(Tail {
            style: *rng.pick(&[TailStyle::Cat, TailStyle::Fox, TailStyle::Reptile, TailStyle::Demon]).unwrap(),
            length: vary(rng, 0.3),
            thickness: vary(rng, 0.2),
            curl: rng.range(-0.2, 1.0),
            lift: rng.normal(0.4),
            color: None,
        });
    }
    if rng.chance(0.12) {
        f.fins = Some(Fins {
            back: if rng.chance(0.7) { vary(rng, 0.3) } else { 0.0 },
            forearms: if rng.chance(0.5) { vary(rng, 0.3) } else { 0.0 },
            calves: if rng.chance(0.3) { vary(rng, 0.3) } else { 0.0 },
            head: if rng.chance(0.4) { vary(rng, 0.3) } else { 0.0 },
            color: None,
        });
    }
    if rng.chance(0.12) {
        f.crest = Some(Crest {
            style: *rng.pick(&[CrestStyle::Spikes, CrestStyle::Ridge, CrestStyle::Feathers]).unwrap(),
            height: vary(rng, 0.3),
            count: 3 + (rng.unit() * 9.0) as u32,
            extent: rng.range(0.2, 1.0),
            color: None,
        });
    }
    if rng.chance(0.12) {
        f.tusks = Some(Tusks { length: vary(rng, 0.3), thickness: vary(rng, 0.2), curve: rng.range(0.0, 0.7), spread: rng.normal(0.2), color: None });
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_character_and_always_valid() {
        let base = CharacterSpec::default();
        let o = RandomizeOptions { fantasy: true, ..Default::default() };
        assert_eq!(randomize(&base, &o, None, &[]), randomize(&base, &o, None, &[]));
        let other = RandomizeOptions { seed: 2, ..o.clone() };
        assert_ne!(randomize(&base, &o, None, &[]), randomize(&base, &other, None, &[]));
        for seed in 0..300 {
            let s = randomize(&base, &RandomizeOptions { seed, fantasy: true, amount: 1.5, ..Default::default() }, None, &[]);
            s.validate().unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        }
    }

    #[test]
    fn keeps_what_it_is_told_to_and_never_touches_privates() {
        let mut base = CharacterSpec::default();
        base.global.height_cm = 201.0;
        base.global.age_years = 40.0;
        base.privates.enabled = true;
        let s = randomize(&base, &RandomizeOptions { seed: 9, keep_height: true, keep_age: true, ..Default::default() }, None, &[]);
        assert_eq!(s.global.height_cm, 201.0);
        assert_eq!(s.global.age_years, 40.0);
        assert_eq!(s.privates, base.privates);
        let s = randomize(&base, &RandomizeOptions { seed: 9, body: false, face: false, skin: false, hair: false, ..Default::default() }, None, &[]);
        assert_eq!(s.global, base.global);
        assert_eq!(s.regions, base.regions);
    }

    #[test]
    fn drawing_from_presets_is_repeatable_valid_and_leaves_privates_alone() {
        let presets = crate::library::builtin_presets();
        let mut base = CharacterSpec::default();
        base.privates.enabled = true;
        let mut outfits = std::collections::HashSet::new();
        for seed in 0..60 {
            let o = RandomizeOptions { seed, from_presets: true, outfit: true, fantasy: seed % 2 == 0, amount: 1.5, ..Default::default() };
            let s = randomize(&base, &o, None, &presets);
            assert_eq!(s, randomize(&base, &o, None, &presets), "seed {seed}");
            assert_eq!(s.privates, base.privates);
            assert!(!s.clothing.garments.is_empty());
            outfits.insert(serde_json::to_string(&s.clothing).unwrap());
            if !o.fantasy {
                assert_eq!(s.surface.skin.custom_color, None, "seed {seed}: natural skin only");
            }
            s.validate().unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        }
        assert!(outfits.len() > 8, "{}", outfits.len());
        // Without presets nothing is lost: the plain random character.
        let o = RandomizeOptions { seed: 3, ..Default::default() };
        let with = RandomizeOptions { from_presets: true, ..o.clone() };
        assert_ne!(randomize(&base, &o, None, &presets), randomize(&base, &with, None, &presets));
        assert_eq!(randomize(&base, &o, None, &presets), randomize(&base, &o, None, &[]));
    }

    #[test]
    fn rng_is_uniform_enough() {
        let mut r = Rng::new(5);
        let mean: f32 = (0..10000).map(|_| r.unit()).sum::<f32>() / 10000.0;
        assert!((mean - 0.5).abs() < 0.02, "{mean}");
    }
}
