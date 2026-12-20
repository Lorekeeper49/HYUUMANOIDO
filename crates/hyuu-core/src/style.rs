//! Art styles on the shared base mesh.
//!
//! A style is data, not a mode: shape offsets for the same controls the editor
//! has (proportions, frame, region controls), added on top of the character's
//! own values, plus a look for skin, eyes, hair and shading. Styles are saved
//! and shared as presets of category `style`; Realistic and Anime are the
//! built-in ones (`assets/presets/style/`). A `.hyuu` file holds the full
//! style values, so it doesn't depend on the style's preset file.

use std::borrow::Cow;
use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::color::Rgb;
use crate::spec::{CharacterSpec, FrameOptions, Proportions};

/// Id of the built-in anime style preset.
pub const ANIME_PRESET: &str = "builtin:style_anime";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct StyleOptions {
    /// Id of the style preset this style started from, if any.
    pub preset: Option<String>,
    /// How strongly the style applies, 0..1 (0 looks realistic). Typed values
    /// may go past 1 for the shape; the look stops at 1.
    pub strength: f32,
    pub shape: StyleShape,
    pub look: StyleLook,
}

impl Default for StyleOptions {
    fn default() -> Self {
        Self { preset: None, strength: 1.0, shape: StyleShape::default(), look: StyleLook::default() }
    }
}

/// Offsets added to the character's own values (same meaning and limits).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct StyleShape {
    pub proportions: Proportions,
    pub frame: FrameOptions,
    /// Control offsets per catalog region (`eyes`, `nose`, `arm`...). Left and
    /// right regions (`arm`, `hand`, `leg`, `foot`) apply to both sides.
    /// Privates are never part of a style.
    pub regions: BTreeMap<String, BTreeMap<String, f32>>,
}

impl StyleShape {
    pub fn is_empty(&self) -> bool {
        self.proportions == Proportions::default() && self.frame == FrameOptions::default() && self.regions.values().all(|m| m.values().all(|v| *v == 0.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Shading {
    /// Physically based materials (skin subsurface, sheen, normal maps).
    #[default]
    Realistic,
    /// Cel shading in light and shadow steps (MToon in VRM).
    Toon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EyeLook {
    #[default]
    Realistic,
    /// A large drawn iris: dark rim, gradient, big pupil, highlights.
    Anime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct StyleLook {
    pub shading: Shading,
    /// Toon only: brightness of the shadow step, 0..1 (1 = no shadow).
    pub shadow_tone: f32,
    /// Toon only: how soft the light/shadow edge is, 0..1.
    pub shadow_softness: f32,
    /// Ink outline width in millimetres (at 170 cm tall; scales with the
    /// body). 0 = no outline.
    pub outline_mm: f32,
    pub outline_color: Rgb,
    /// Skin detail: 1 = full pores, bumps and wrinkles, 0 = flat colour.
    pub skin_detail: f32,
    /// Cheek blush, 0..1.
    pub blush: f32,
    /// Extra lip colour, 0..1.
    pub lip_tint: f32,
    pub eyes: EyeLook,
    /// Anime eyes: iris size (1 = default).
    pub iris_size: f32,
    /// Anime eyes: highlight strength, 0..1.
    pub eye_highlights: f32,
    /// Hair: 1 = full strand texture and soft edges, 0 = flat colour with
    /// crisp cut-out edges.
    pub hair_detail: f32,
}

impl Default for StyleLook {
    fn default() -> Self {
        Self {
            shading: Shading::Realistic,
            shadow_tone: 0.72,
            shadow_softness: 0.1,
            outline_mm: 0.0,
            outline_color: Rgb::new(0x3A, 0x26, 0x22),
            skin_detail: 1.0,
            blush: 0.0,
            lip_tint: 0.0,
            eyes: EyeLook::Realistic,
            iris_size: 1.0,
            eye_highlights: 1.0,
            hair_detail: 1.0,
        }
    }
}

/// The look after strength: what the bakers, the viewport and exports use.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedLook {
    pub toon: bool,
    pub shadow_tone: f32,
    pub shadow_softness: f32,
    pub outline_mm: f32,
    /// sRGB, 0..1.
    pub outline_color: [f32; 3],
    pub skin_detail: f32,
    pub blush: f32,
    pub lip_tint: f32,
    /// How much of the drawn anime eye shows, 0..1.
    pub anime_eyes: f32,
    pub iris_size: f32,
    pub eye_highlights: f32,
    pub hair_detail: f32,
}

impl ResolvedLook {
    /// Whether everything matches the realistic look.
    pub fn is_realistic(&self) -> bool {
        !self.toon && self.skin_detail >= 1.0 && self.blush <= 0.0 && self.lip_tint <= 0.0 && self.anime_eyes <= 0.0 && self.hair_detail >= 1.0 && self.outline_mm <= 0.0
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The spec's style look at its strength.
pub fn look(spec: &CharacterSpec) -> ResolvedLook {
    let s = &spec.style;
    let l = &s.look;
    let k = s.strength.clamp(0.0, 1.0);
    let c = l.outline_color;
    ResolvedLook {
        toon: l.shading == Shading::Toon && k > 0.0,
        shadow_tone: l.shadow_tone.clamp(0.0, 1.0),
        shadow_softness: l.shadow_softness.clamp(0.0, 1.0),
        outline_mm: l.outline_mm.max(0.0) * k,
        outline_color: c.0.map(|v| v as f32 / 255.0),
        skin_detail: lerp(1.0, l.skin_detail.max(0.0), k),
        blush: l.blush.max(0.0) * k,
        lip_tint: l.lip_tint.max(0.0) * k,
        anime_eyes: if l.eyes == EyeLook::Anime { k } else { 0.0 },
        iris_size: l.iris_size.max(0.05),
        eye_highlights: l.eye_highlights.max(0.0),
        hair_detail: lerp(1.0, l.hair_detail.max(0.0), k).clamp(0.0, 1.0),
    }
}

/// The spec with its style's shape offsets added (borrowed when there are none).
pub fn styled(spec: &CharacterSpec) -> Cow<'_, CharacterSpec> {
    let st = &spec.style;
    let k = st.strength;
    if k == 0.0 || st.shape.is_empty() {
        return Cow::Borrowed(spec);
    }
    let mut out = spec.clone();
    let (sp, op) = (&st.shape.proportions, &mut out.global.proportions);
    op.head_size += sp.head_size * k;
    op.torso_length += sp.torso_length * k;
    op.arm_length += sp.arm_length * k;
    op.leg_length += sp.leg_length * k;
    let (sf, of) = (&st.shape.frame, &mut out.frame);
    of.neck_length += sf.neck_length * k;
    of.neck_thickness += sf.neck_thickness * k;
    of.shoulder_width += sf.shoulder_width * k;
    of.hip_width += sf.hip_width * k;
    of.glutes += sf.glutes * k;
    of.posture += sf.posture * k;
    for (region, values) in &st.shape.regions {
        let Some(r) = catalog::REGIONS.iter().find(|r| r.key == *region) else { continue };
        let parts: Vec<String> = if r.sidedness == catalog::Sidedness::LeftRight {
            vec![format!("{region}_l"), format!("{region}_r")]
        } else {
            vec![region.clone()]
        };
        for part in parts {
            let Some(settings) = out.regions.part_mut(&part) else { continue };
            for (key, v) in values {
                if r.control(key).is_some() && *v != 0.0 {
                    *settings.values.entry(key.clone()).or_insert(0.0) += v * k;
                }
            }
        }
    }
    Cow::Owned(out)
}

/// Problems with a style's values (paths start with `style`).
pub fn check(style: &StyleOptions, p: &mut Vec<String>, slider: impl Fn(&mut Vec<String>, &str, f32), range: impl Fn(&mut Vec<String>, &str, f64, f64, f64)) {
    if let Some(id) = &style.preset {
        if !crate::spec::is_valid_preset_id(id) {
            p.push(format!("style.preset: \"{id}\" is not a valid preset id (expected \"pack:name\", lowercase)"));
        }
    }
    slider(p, "style.strength", style.strength);
    let sp = &style.shape.proportions;
    for (n, v) in [("head_size", sp.head_size), ("torso_length", sp.torso_length), ("arm_length", sp.arm_length), ("leg_length", sp.leg_length)] {
        slider(p, &format!("style.shape.proportions.{n}"), v);
    }
    let f = &style.shape.frame;
    for (n, v) in [
        ("neck_length", f.neck_length),
        ("neck_thickness", f.neck_thickness),
        ("shoulder_width", f.shoulder_width),
        ("hip_width", f.hip_width),
        ("glutes", f.glutes),
        ("posture", f.posture),
    ] {
        slider(p, &format!("style.shape.frame.{n}"), v);
    }
    for (region, values) in &style.shape.regions {
        let path = format!("style.shape.regions.{region}");
        let Some(r) = catalog::REGIONS.iter().find(|r| r.key == *region) else {
            p.push(format!("{path}: no such region (use head, eyes, ears, nose, mouth, jaw, cheeks, torso, chest, abdomen, arm, hand, leg or foot)"));
            continue;
        };
        for (k, v) in values {
            match r.control(k) {
                Some(_) => slider(p, &format!("{path}.{k}"), *v),
                None => p.push(format!("{path}.{k}: \"{k}\" is not a {} control", r.label.to_lowercase())),
            }
        }
    }
    let l = &style.look;
    range(p, "style.look.shadow_tone", l.shadow_tone as f64, 0.0, 1.0);
    range(p, "style.look.shadow_softness", l.shadow_softness as f64, 0.0, 1.0);
    range(p, "style.look.outline_mm", l.outline_mm as f64, 0.0, 1000.0);
    range(p, "style.look.iris_size", l.iris_size as f64, 0.05, 100.0);
    for (n, v) in [("skin_detail", l.skin_detail), ("blush", l.blush), ("lip_tint", l.lip_tint), ("eye_highlights", l.eye_highlights), ("hair_detail", l.hair_detail)] {
        range(p, &format!("style.look.{n}"), v as f64, 0.0, crate::spec::VALUE_LIMIT as f64);
    }
}

/// A built-in style by preset id (for files saved before styles were data).
pub fn builtin(id: &str) -> Option<StyleOptions> {
    let preset = crate::library::builtin_presets().into_iter().find(|p| p.id == id)?;
    let mut style: StyleOptions = serde_json::from_value(preset.values).ok()?;
    style.preset = Some(id.to_string());
    Some(style)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anime() -> CharacterSpec {
        CharacterSpec { style: builtin(ANIME_PRESET).expect("built-in anime style"), ..CharacterSpec::default() }
    }

    #[test]
    fn realistic_changes_nothing() {
        let s = CharacterSpec::default();
        assert!(matches!(styled(&s), Cow::Borrowed(_)));
        assert!(look(&s).is_realistic());
    }

    #[test]
    fn anime_offsets_scale_with_strength() {
        let mut s = anime();
        let full = styled(&s).regions.eyes.values["size"];
        s.style.strength = 0.5;
        let half = styled(&s).regions.eyes.values["size"];
        assert!(full > 0.5 && (full - 2.0 * half).abs() < 1e-5, "{full} {half}");
        assert!(!look(&s).is_realistic());
        s.style.strength = 0.0;
        assert!(matches!(styled(&s), Cow::Borrowed(_)));
        assert!(look(&s).is_realistic());
    }

    #[test]
    fn left_right_regions_apply_to_both_sides() {
        let leg = catalog::REGIONS.iter().find(|r| r.key == "leg").unwrap();
        let key = leg.controls().next().unwrap().key;
        let mut s = CharacterSpec::default();
        s.style.shape.regions.insert("leg".into(), [(key.to_string(), 0.5)].into());
        let out = styled(&s);
        assert_eq!(out.regions.leg_l.values[key], 0.5);
        assert_eq!(out.regions.leg_r.values[key], 0.5);
    }

    #[test]
    fn styles_cannot_touch_privates_or_unknown_controls() {
        let mut s = CharacterSpec::default();
        s.style.shape.regions.insert("privates".into(), [("length".to_string(), 1.0)].into());
        s.style.shape.regions.insert("nose".into(), [("wobble".to_string(), 1.0)].into());
        let Err(crate::spec::SpecError::Invalid(problems)) = s.validate() else { panic!("should be invalid") };
        assert!(problems.iter().any(|p| p.contains("style.shape.regions.privates")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("wobble")), "{problems:?}");
    }

    #[test]
    fn old_art_style_field_still_loads() {
        let (v, _) = CharacterSpec::from_json(r#"{ "art_style": "anime" }"#).unwrap();
        assert_eq!(v.spec().style, builtin(ANIME_PRESET).unwrap());
        let (v, _) = CharacterSpec::from_json(r#"{ "art_style": "realistic" }"#).unwrap();
        assert_eq!(v.spec().style, StyleOptions::default());
        assert!(!serde_json::to_string(v.spec()).unwrap().contains("art_style"));
    }
}
