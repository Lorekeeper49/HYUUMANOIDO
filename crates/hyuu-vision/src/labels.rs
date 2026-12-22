//! What the picture reader reports, in a fixed order.

use hyuu_core::assets::AssetPack;
use hyuu_core::catalog::REGIONS;
use hyuu_core::clothing::{Design, Garment, GarmentKind};
use hyuu_core::fantasy::{CrestStyle, EarStyle, HornStyle, TailStyle, WingStyle};
use hyuu_core::surface::skin_tone;
use hyuu_core::CharacterSpec;
use serde::{Deserialize, Serialize};

/// Side of the square pictures the reader looks at, pixels.
pub const INPUT: usize = 256;
/// Side of its part masks and key point maps.
pub const MASK: usize = 128;

/// Points on the figure: name and the bone (and which end) it sits on.
pub const KEYPOINTS: [(&str, &str, bool); 23] = [
    ("head_top", "head", true),
    ("chin", "jaw", true),
    ("neck", "neck_01", false),
    ("eye_l", "eye_l", false),
    ("eye_r", "eye_r", false),
    ("chest", "spine_05", false),
    ("pelvis", "pelvis", false),
    ("shoulder_l", "upperarm_l", false),
    ("shoulder_r", "upperarm_r", false),
    ("elbow_l", "lowerarm_l", false),
    ("elbow_r", "lowerarm_r", false),
    ("wrist_l", "hand_l", false),
    ("wrist_r", "hand_r", false),
    ("knuckles_l", "middle_01_l", false),
    ("knuckles_r", "middle_01_r", false),
    ("hip_l", "thigh_l", false),
    ("hip_r", "thigh_r", false),
    ("knee_l", "calf_l", false),
    ("knee_r", "calf_r", false),
    ("ankle_l", "foot_l", false),
    ("ankle_r", "foot_r", false),
    ("toes_l", "ball_l", true),
    ("toes_r", "ball_r", true),
];

pub fn keypoint(name: &str) -> usize {
    KEYPOINTS.iter().position(|k| k.0 == name).expect("a known key point")
}

/// What a pixel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Part {
    Background,
    Skin,
    Hair,
    Beard,
    Eyes,
    Top,
    Over,
    Bottom,
    OnePiece,
    Feet,
    Hands,
    Hat,
    /// Horns, animal ears, tails, wings, fins, crests, tusks.
    Fantasy,
}

impl Part {
    pub const ALL: [Part; 13] = [
        Part::Background,
        Part::Skin,
        Part::Hair,
        Part::Beard,
        Part::Eyes,
        Part::Top,
        Part::Over,
        Part::Bottom,
        Part::OnePiece,
        Part::Feet,
        Part::Hands,
        Part::Hat,
        Part::Fantasy,
    ];
}

/// Places on the body a garment can be read at. Underwear isn't read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Top,
    Over,
    Bottom,
    OnePiece,
    Feet,
    Hands,
    Hat,
}

impl Slot {
    pub const ALL: [Slot; 7] = [Slot::Top, Slot::Over, Slot::Bottom, Slot::OnePiece, Slot::Feet, Slot::Hands, Slot::Hat];

    pub fn key(self) -> &'static str {
        match self {
            Slot::Top => "top",
            Slot::Over => "over",
            Slot::Bottom => "bottom",
            Slot::OnePiece => "one_piece",
            Slot::Feet => "feet",
            Slot::Hands => "hands",
            Slot::Hat => "hat",
        }
    }

    pub fn part(self) -> Part {
        match self {
            Slot::Top => Part::Top,
            Slot::Over => Part::Over,
            Slot::Bottom => Part::Bottom,
            Slot::OnePiece => Part::OnePiece,
            Slot::Feet => Part::Feet,
            Slot::Hands => Part::Hands,
            Slot::Hat => Part::Hat,
        }
    }

    pub fn kinds(self) -> &'static [GarmentKind] {
        use GarmentKind::*;
        match self {
            Slot::Top => &[TShirt, Shirt, TankTop, Sweater, Hoodie],
            Slot::Over => &[Jacket, Coat, Robe],
            Slot::Bottom => &[Trousers, Shorts, Leggings, Skirt],
            Slot::OnePiece => &[Dress, Bodysuit, Swimsuit],
            Slot::Feet => &[Shoes, Boots, Socks],
            Slot::Hands => &[Gloves],
            Slot::Hat => &[Beanie, Cap],
        }
    }

    pub fn of(g: &Garment) -> Option<Slot> {
        if g.kind == GarmentKind::Asset {
            let id = g.asset.as_deref().unwrap_or("");
            return if id.contains("shoes") {
                Some(Slot::Feet)
            } else if id.contains("suit") {
                Some(Slot::OnePiece)
            } else {
                None
            };
        }
        Slot::ALL.into_iter().find(|s| s.kinds().contains(&g.kind))
    }

    fn from_key(key: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// The garment seen in a slot: the last one put on (shoes before socks).
pub fn worn(spec: &CharacterSpec, slot: Slot) -> Option<&Garment> {
    let in_slot = |g: &&Garment| Slot::of(g) == Some(slot);
    spec.clothing.garments.iter().rev().filter(in_slot).max_by_key(|g| g.kind != GarmentKind::Socks)
}

/// A number the reader reports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Number {
    /// `global.x`, `proportions.x`, `frame.x`, `ancestry.x`, `region.<part>.x`,
    /// `skin.x`, `details.x`, `facial.x`, `cloth.<slot>.x`, `tone.r` (skin
    /// colour), `hair.r`, `eyes.r`, `view.sin`/`view.cos` (which way it faces).
    pub key: &'static str,
    /// The network's -1..1 covers this range.
    pub lo: f32,
    pub hi: f32,
}

const fn n(key: &'static str, lo: f32, hi: f32) -> Number {
    Number { key, lo, hi }
}

pub const NUMBERS: &[Number] = &[
    n("view.sin", -1.0, 1.0),
    n("view.cos", -1.0, 1.0),
    n("global.sex", 0.0, 1.0),
    n("global.age_years", 0.0, 90.0),
    n("global.body_fat", 0.0, 1.0),
    n("global.muscle", 0.0, 1.0),
    n("global.bust_size", 0.0, 1.2),
    n("proportions.head_size", -1.0, 1.0),
    n("proportions.torso_length", -1.0, 1.0),
    n("proportions.arm_length", -1.0, 1.0),
    n("proportions.leg_length", -1.0, 1.0),
    n("frame.neck_length", -1.0, 1.0),
    n("frame.neck_thickness", -1.0, 1.0),
    n("frame.shoulder_width", -1.0, 1.0),
    n("frame.hip_width", -1.0, 1.0),
    n("frame.glutes", -1.0, 1.0),
    n("frame.posture", -1.0, 1.0),
    n("ancestry.african", 0.0, 1.0),
    n("ancestry.asian", 0.0, 1.0),
    n("ancestry.european", 0.0, 1.0),
    n("region.torso.width", -1.0, 1.0),
    n("region.torso.v_shape", -1.0, 1.0),
    n("region.abdomen.belly", -1.0, 1.0),
    n("region.arm.upper_muscle", -1.0, 1.0),
    n("region.leg.upper_fat", -1.0, 1.0),
    n("region.head.shape_oval", 0.0, 1.0),
    n("region.head.shape_round", 0.0, 1.0),
    n("region.head.shape_rectangular", 0.0, 1.0),
    n("region.head.shape_square", 0.0, 1.0),
    n("region.head.shape_triangular", 0.0, 1.0),
    n("region.head.shape_inverted_triangular", 0.0, 1.0),
    n("region.head.shape_diamond", 0.0, 1.0),
    n("region.head.width", -1.0, 1.0),
    n("region.head.height", -1.0, 1.0),
    n("region.head.fat", -1.0, 1.0),
    n("region.head.forehead_height", -1.0, 1.0),
    n("region.head.brow_ridge", -1.0, 1.0),
    n("region.head.brow_height", -1.0, 1.0),
    n("region.head.brow_angle", -1.0, 1.0),
    n("region.eyes.size", -1.0, 1.0),
    n("region.eyes.height", -1.0, 1.0),
    n("region.eyes.spacing", -1.0, 1.0),
    n("region.eyes.corner_outer", -1.0, 1.0),
    n("region.eyes.corner_inner", -1.0, 1.0),
    n("region.eyes.lid_middle", -1.0, 1.0),
    n("region.eyes.epicanthus", -1.0, 1.0),
    n("region.ears.size", -1.0, 1.0),
    n("region.ears.point", -1.0, 1.0),
    n("region.ears.wing", -1.0, 1.0),
    n("region.nose.length", -1.0, 1.0),
    n("region.nose.width", -1.0, 1.0),
    n("region.nose.projection", -1.0, 1.0),
    n("region.nose.volume", -1.0, 1.0),
    n("region.nose.bridge_hump", -1.0, 1.0),
    n("region.nose.bridge_curve", -1.0, 1.0),
    n("region.nose.tip_angle", -1.0, 1.0),
    n("region.nose.nostril_width", -1.0, 1.0),
    n("region.mouth.width", -1.0, 1.0),
    n("region.mouth.corners", -1.0, 1.0),
    n("region.mouth.position_height", -1.0, 1.0),
    n("region.mouth.upper_lip_volume", -1.0, 1.0),
    n("region.mouth.lower_lip_volume", -1.0, 1.0),
    n("region.jaw.width", -1.0, 1.0),
    n("region.jaw.height", -1.0, 1.0),
    n("region.jaw.prominence", -1.0, 1.0),
    n("region.jaw.jawbone", -1.0, 1.0),
    n("region.jaw.jaw_angle", -1.0, 1.0),
    n("region.jaw.triangle", 0.0, 1.0),
    n("region.cheeks.volume", -1.0, 1.0),
    n("region.cheeks.bone_prominence", -1.0, 1.0),
    n("skin.melanin", 0.0, 1.0),
    n("skin.hemoglobin", 0.0, 1.0),
    n("details.freckles", 0.0, 1.0),
    n("details.wrinkles", 0.0, 1.0),
    n("facial.length", 0.0, 1.0),
    n("facial.density", 0.0, 1.0),
    n("tone.r", 0.0, 1.0),
    n("tone.g", 0.0, 1.0),
    n("tone.b", 0.0, 1.0),
    n("hair.r", 0.0, 1.0),
    n("hair.g", 0.0, 1.0),
    n("hair.b", 0.0, 1.0),
    n("eyes.r", 0.0, 1.0),
    n("eyes.g", 0.0, 1.0),
    n("eyes.b", 0.0, 1.0),
    n("cloth.top.sleeve_length", 0.0, 1.0),
    n("cloth.top.length", 0.0, 0.8),
    n("cloth.top.neckline", 0.0, 0.6),
    n("cloth.top.fit", 0.0, 1.0),
    n("cloth.over.sleeve_length", 0.0, 1.0),
    n("cloth.over.length", 0.0, 1.0),
    n("cloth.over.open_front", 0.0, 1.0),
    n("cloth.over.hood", 0.0, 1.0),
    n("cloth.bottom.length", 0.0, 1.0),
    n("cloth.bottom.fit", 0.0, 1.0),
    n("cloth.bottom.flare", 0.0, 1.0),
    n("cloth.one_piece.length", 0.0, 1.0),
    n("cloth.one_piece.sleeve_length", 0.0, 1.0),
    n("cloth.one_piece.flare", 0.0, 1.0),
    n("cloth.one_piece.neckline", 0.0, 0.6),
    n("cloth.feet.length", 0.0, 1.0),
];

/// Whether a number is one of the face's, which only a close look can tell.
pub fn is_face(key: &str) -> bool {
    ["region.head.", "region.eyes.", "region.ears.", "region.nose.", "region.mouth.", "region.jaw.", "region.cheeks.", "eyes.", "details."].iter().any(|p| key.starts_with(p))
}

impl Number {
    /// The value in the network's units (about -1..1).
    pub fn encode(&self, v: f32) -> f32 {
        // Years matter more in youth.
        let f = |v: f32| if self.key == "global.age_years" { v.max(0.0).sqrt() } else { v };
        (f(v) - f(self.lo)) / (f(self.hi) - f(self.lo)) * 2.0 - 1.0
    }

    pub fn decode(&self, u: f32) -> f32 {
        let t = (u.clamp(-1.15, 1.15) + 1.0) / 2.0;
        if self.key == "global.age_years" {
            let (a, b) = (self.lo.sqrt(), self.hi.sqrt());
            return (a + t * (b - a)).max(1.0).powi(2);
        }
        let v = self.lo + t * (self.hi - self.lo);
        if self.lo < 0.0 { v } else { v.max(0.0) }
    }

    /// The character's value; `None` when it doesn't apply (no such garment,
    /// no beard) or isn't part of the character (`view`).
    pub fn get(&self, s: &CharacterSpec) -> Option<f32> {
        let (group, rest) = self.key.split_once('.')?;
        let g = &s.global;
        Some(match group {
            "global" => match rest {
                "sex" => g.sex,
                "age_years" => g.age_years,
                "body_fat" => g.body_fat,
                "muscle" => g.muscle,
                "bust_size" => g.bust_size,
                _ => return None,
            },
            "proportions" => match rest {
                "head_size" => g.proportions.head_size,
                "torso_length" => g.proportions.torso_length,
                "arm_length" => g.proportions.arm_length,
                "leg_length" => g.proportions.leg_length,
                _ => return None,
            },
            "frame" => match rest {
                "neck_length" => s.frame.neck_length,
                "neck_thickness" => s.frame.neck_thickness,
                "shoulder_width" => s.frame.shoulder_width,
                "hip_width" => s.frame.hip_width,
                "glutes" => s.frame.glutes,
                "posture" => s.frame.posture,
                _ => return None,
            },
            "ancestry" => g.ancestry.get(rest).copied().unwrap_or(0.0),
            "region" => {
                let (part, control) = rest.split_once('.')?;
                let name = spec_part(part);
                let (_, settings) = s.regions.parts().into_iter().find(|(p, _)| *p == name)?;
                settings.values.get(control).copied().unwrap_or(0.0)
            }
            "skin" | "tone" => {
                let sk = &s.surface.skin;
                match rest {
                    "melanin" | "hemoglobin" if sk.custom_color.is_some() => return None,
                    "melanin" => sk.melanin,
                    "hemoglobin" => sk.hemoglobin,
                    _ => skin_tone(sk)[channel(rest)?],
                }
            }
            "details" => match rest {
                "freckles" => s.surface.details.freckles,
                "wrinkles" => s.surface.details.wrinkles,
                _ => return None,
            },
            "facial" => {
                s.hair.facial.style.as_ref()?;
                match rest {
                    "length" => s.hair.facial.length,
                    "density" => s.hair.facial.density,
                    _ => return None,
                }
            }
            "hair" => s.surface.hair_color.0[channel(rest)?] as f32 / 255.0,
            "eyes" => s.surface.eye_color.0[channel(rest)?] as f32 / 255.0,
            "cloth" => {
                let (slot, key) = rest.split_once('.')?;
                let g = worn(s, Slot::from_key(slot)?)?;
                if g.kind == GarmentKind::Asset || !g.kind.settings().contains(&key) {
                    return None;
                }
                let d = g.design.resolve(g.kind);
                match key {
                    "sleeve_length" => d.sleeve_length,
                    "length" => d.length,
                    "neckline" => d.neckline,
                    "fit" => d.fit,
                    "open_front" => d.open_front,
                    "flare" => d.flare,
                    "hood" => d.hood as u8 as f32,
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    /// Sets the character's own value. Colours, clothes and the view are left
    /// to the importer.
    pub fn set(&self, s: &mut CharacterSpec, v: f32) -> bool {
        let Some((group, rest)) = self.key.split_once('.') else { return false };
        let slot: &mut f32 = match (group, rest) {
            ("global", "sex") => &mut s.global.sex,
            ("global", "age_years") => &mut s.global.age_years,
            ("global", "body_fat") => &mut s.global.body_fat,
            ("global", "muscle") => &mut s.global.muscle,
            ("global", "bust_size") => &mut s.global.bust_size,
            ("proportions", "head_size") => &mut s.global.proportions.head_size,
            ("proportions", "torso_length") => &mut s.global.proportions.torso_length,
            ("proportions", "arm_length") => &mut s.global.proportions.arm_length,
            ("proportions", "leg_length") => &mut s.global.proportions.leg_length,
            ("frame", "neck_length") => &mut s.frame.neck_length,
            ("frame", "neck_thickness") => &mut s.frame.neck_thickness,
            ("frame", "shoulder_width") => &mut s.frame.shoulder_width,
            ("frame", "hip_width") => &mut s.frame.hip_width,
            ("frame", "glutes") => &mut s.frame.glutes,
            ("frame", "posture") => &mut s.frame.posture,
            ("details", "freckles") => &mut s.surface.details.freckles,
            ("details", "wrinkles") => &mut s.surface.details.wrinkles,
            ("facial", "length") => &mut s.hair.facial.length,
            ("facial", "density") => &mut s.hair.facial.density,
            ("ancestry", name) => s.global.ancestry.entry(name.to_string()).or_insert(0.0),
            ("region", rest) => {
                let Some((part, control)) = rest.split_once('.') else { return false };
                let sides: Vec<String> = if spec_part(part) == part { vec![part.to_string()] } else { vec![format!("{part}_l"), format!("{part}_r")] };
                for name in sides {
                    let Some(p) = s.regions.part_mut(&name) else { return false };
                    if v == 0.0 {
                        p.values.remove(control);
                    } else {
                        p.values.insert(control.to_string(), v);
                    }
                }
                return true;
            }
            _ => return false,
        };
        *slot = v;
        true
    }

    /// The option's name for people.
    pub fn label(&self) -> String {
        let (group, rest) = self.key.split_once('.').unwrap_or(("", self.key));
        if let ("region", Some((part, control))) = (group, rest.split_once('.')) {
            if let Some(r) = REGIONS.iter().find(|r| r.key == part) {
                return format!("{}: {}", r.label, r.control(control).map_or(control, |c| c.label).to_lowercase());
            }
        }
        let plain = rest.replace(['_', '.'], " ");
        let text = match (group, rest) {
            ("global", "age_years") => "age".to_string(),
            ("ancestry", _) => format!("ancestry: {plain}"),
            ("facial", _) => format!("facial hair: {plain}"),
            _ => plain,
        };
        let mut c = text.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }
}

fn channel(k: &str) -> Option<usize> {
    ["r", "g", "b"].iter().position(|c| *c == k)
}

/// The spec's name for a region (left side for paired limbs).
fn spec_part(part: &str) -> String {
    if matches!(part, "arm" | "hand" | "leg" | "foot") { format!("{part}_l") } else { part.to_string() }
}

/// A choice the reader makes; the first option is "none" unless noted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub key: String,
    pub options: Vec<String>,
}

const NONE: &str = "none";

fn name_of<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

/// Every choice. Hair styles come from the asset pack.
pub fn choices(pack: &AssetPack) -> Vec<Choice> {
    let styles = hyuu_core::parts::style_options(pack);
    let with_none = |items: Vec<String>| std::iter::once(NONE.to_string()).chain(items).collect::<Vec<_>>();
    let hair = |slot: &str| with_none(styles.iter().find(|(n, _)| *n == slot).map(|(_, v)| v.iter().map(|o| o.id.clone()).collect()).unwrap_or_default());
    let mut out = vec![
        Choice { key: "style".into(), options: STYLES.iter().map(|s| s.to_string()).collect() },
        Choice { key: "skin".into(), options: vec!["natural".into(), "custom".into()] },
        Choice { key: "scalp".into(), options: hair("scalp") },
        Choice { key: "facial".into(), options: hair("facial") },
        Choice { key: "eyebrows".into(), options: hair("eyebrows") },
        Choice { key: "horns".into(), options: with_none([HornStyle::Straight, HornStyle::Curved, HornStyle::Ram, HornStyle::Antlers].iter().map(name_of).collect()) },
        Choice { key: "ears".into(), options: with_none([EarStyle::Cat, EarStyle::Fox, EarStyle::Wolf, EarStyle::Rabbit].iter().map(name_of).collect()) },
        Choice { key: "tail".into(), options: with_none([TailStyle::Cat, TailStyle::Fox, TailStyle::Reptile, TailStyle::Demon].iter().map(name_of).collect()) },
        Choice { key: "crest".into(), options: with_none([CrestStyle::Spikes, CrestStyle::Ridge, CrestStyle::Feathers].iter().map(name_of).collect()) },
        Choice { key: "wings".into(), options: with_none([WingStyle::Feathered, WingStyle::Bat, WingStyle::Butterfly, WingStyle::Dragonfly].iter().map(name_of).collect()) },
        Choice { key: "tusks".into(), options: with_none(vec!["tusks".into()]) },
        Choice { key: "fins".into(), options: with_none(vec!["fins".into()]) },
    ];
    for slot in Slot::ALL {
        out.push(Choice { key: slot.key().into(), options: with_none(slot.kinds().iter().map(name_of).collect()) });
    }
    out
}

/// Art styles the reader tells apart (built-in style presets).
pub const STYLES: [&str; 7] = [
    "builtin:style_realistic",
    "builtin:style_semi_realistic",
    "builtin:style_anime",
    "builtin:style_cartoon",
    "builtin:style_chibi",
    "builtin:style_comic",
    "builtin:style_painterly",
];

/// Which option of a choice the character has; `None` = can't be told
/// (a modelled garment, a style of the user's own).
pub fn chosen(c: &Choice, s: &CharacterSpec) -> Option<usize> {
    let f = &s.fantasy;
    let find = |v: Option<String>| c.options.iter().position(|o| *o == v.as_deref().unwrap_or(NONE));
    match c.key.as_str() {
        "style" => find(Some(s.style.preset.clone().unwrap_or(STYLES[0].into()))),
        "skin" => Some(s.surface.skin.custom_color.is_some() as usize),
        "scalp" => find(s.hair.scalp.style.clone()),
        "facial" => find(s.hair.facial.style.clone()),
        "eyebrows" => find(s.hair.eyebrows.style.clone()),
        "horns" => find(f.horns.as_ref().map(|v| name_of(&v.style))),
        "ears" => find(f.ears.as_ref().map(|v| name_of(&v.style))),
        "tail" => find(f.tail.as_ref().map(|v| name_of(&v.style))),
        "crest" => find(f.crest.as_ref().map(|v| name_of(&v.style))),
        "wings" => find(f.wings.as_ref().map(|v| name_of(&v.style))),
        "tusks" => Some(f.tusks.is_some() as usize),
        "fins" => Some(f.fins.is_some() as usize),
        key => {
            let worn = worn(s, Slot::from_key(key)?);
            if worn.is_some_and(|g| g.kind == GarmentKind::Asset) {
                return None;
            }
            find(worn.map(|g| name_of(&g.kind)))
        }
    }
}

/// Sets a design value by its key.
pub fn set_design(d: &mut Design, key: &str, v: f32) {
    let v2 = Some((v * 100.0).round() / 100.0);
    match key {
        "sleeve_length" => d.sleeve_length = v2,
        "length" => d.length = v2,
        "neckline" => d.neckline = v2,
        "fit" => d.fit = v2,
        "open_front" => d.open_front = v2,
        "flare" => d.flare = v2,
        "hood" => d.hood = Some(v > 0.5),
        _ => {}
    }
}

/// The layout of the network's inputs and outputs, saved next to the model
/// and checked when it is loaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub input: usize,
    pub mask: usize,
    pub keypoints: Vec<String>,
    pub parts: Vec<Part>,
    pub numbers: Vec<String>,
    /// Which numbers only the close-up of the head can tell.
    pub face: Vec<bool>,
    pub choices: Vec<Choice>,
}

pub fn layout(pack: &AssetPack) -> Layout {
    Layout {
        input: INPUT,
        mask: MASK,
        keypoints: KEYPOINTS.iter().map(|k| k.0.to_string()).collect(),
        parts: Part::ALL.to_vec(),
        numbers: NUMBERS.iter().map(|n| n.key.to_string()).collect(),
        face: NUMBERS.iter().map(|n| is_face(n.key)).collect(),
        choices: choices(pack),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip() {
        for n in NUMBERS {
            for t in [0.02, 0.3, 0.7, 1.0] {
                let v = n.lo + (n.hi - n.lo) * t;
                assert!((n.decode(n.encode(v)) - v).abs() < 1e-3 * (n.hi - n.lo) + if n.key == "global.age_years" { 0.01 } else { 0.0 }, "{} {v}", n.key);
            }
            let mut s = CharacterSpec::default();
            let v = n.lo + (n.hi - n.lo) * 0.8;
            if n.set(&mut s, v) {
                s.hair.facial.style = Some("builtin:goatee".into());
                assert!((n.get(&s).unwrap() - v).abs() < 1e-5, "{}", n.key);
                s.validate().unwrap_or_else(|e| panic!("{}: {e}", n.key));
            }
        }
    }

    #[test]
    fn every_region_control_exists() {
        for n in NUMBERS {
            if let Some((part, control)) = n.key.strip_prefix("region.").and_then(|r| r.split_once('.')) {
                let r = REGIONS.iter().find(|r| r.key == part).expect(part);
                assert!(r.control(control).is_some(), "{}", n.key);
            }
        }
    }

    #[test]
    fn privates_are_never_read_or_set() {
        assert!(NUMBERS.iter().all(|n| !n.key.contains("privates") && !n.key.contains("nipple")));
    }
}
