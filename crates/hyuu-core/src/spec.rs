//! The character spec: every option a user can set, as stored in a `.hyuu` file.
//!
//! Conventions:
//! - Blend values are `f32`. The documented ranges are the editor's slider
//!   ranges: `0..1` for amounts, `-1..1` for "less / more than average"
//!   offsets where 0 is average. Values past them are allowed (they carry the
//!   shape further) up to [`VALUE_LIMIT`] either way; [`CharacterSpec::validate`]
//!   enforces that and the few hard ranges (height, age, decal placement).
//! - Every struct has `deny_unknown_fields`, so a typo in a hand-edited file is
//!   an error instead of a silently ignored option.
//! - Every struct has defaults, so a file only needs the options it changes.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::color::Rgb;
pub use crate::style::StyleOptions;
pub use crate::procedural::ProceduralShape;
pub use crate::fantasy::FantasyParts;
pub use crate::clothing::Clothing;
use crate::constraints::{self, Adjustment, ValidatedSpec};
use crate::units::{MAX_HEIGHT_CM, MIN_HEIGHT_CM};

/// Version written to new `.hyuu` files. Files from a newer version are refused.
pub const FORMAT_VERSION: u32 = 1;

/// Accepted ages. The editor's slider covers 1..120; typed values may go
/// past it (very long-lived fantasy folk), and the body stops ageing at 90.
pub const MIN_AGE_YEARS: f32 = 0.0;
pub const MAX_AGE_YEARS: f32 = 100_000.0;

/// Limit for every slider-style value (0..1 or -1..1 on the slider). Typed
/// values may go far past the slider's ends, so shapes can be pushed further
/// than the presets go; this only keeps them finite and sane.
pub const VALUE_LIMIT: f32 = 100.0;

/// A complete character.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct CharacterSpec {
    /// Optional editor hint pointing at `character.schema.json`; ignored.
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub format_version: u32,
    pub name: String,
    pub generator: Generator,
    /// Segment lengths and thicknesses for the procedural generator (used
    /// when `generator` is `procedural`; see [`crate::procedural`]).
    pub procedural: ProceduralShape,
    /// Horns, animal ears, tails, fins, crests, tusks and wings (see [`crate::fantasy`]).
    pub fantasy: FantasyParts,
    /// What the character wears (empty = naked; see [`crate::clothing`]).
    pub clothing: Clothing,
    /// Art style: shape offsets and look, at a strength (see [`crate::style`]).
    pub style: StyleOptions,
    /// Files from before styles were data said `"art_style": "anime"`; read
    /// and turned into the built-in style, never written.
    #[serde(rename = "art_style", skip_serializing)]
    #[schemars(skip)]
    pub legacy_art_style: Option<ArtStyle>,
    /// Seed for every random choice (randomize, procedural noise, skin detail scatter).
    pub seed: u32,
    pub global: GlobalOptions,
    pub frame: FrameOptions,
    pub regions: Regions,
    pub surface: SurfaceOptions,
    pub hair: HairOptions,
    pub privates: PrivatesOptions,
    pub output: OutputOptions,
}

impl Default for CharacterSpec {
    fn default() -> Self {
        Self {
            schema: None,
            format_version: FORMAT_VERSION,
            name: "Untitled".into(),
            generator: Generator::default(),
            procedural: ProceduralShape::default(),
            fantasy: FantasyParts::default(),
            clothing: Clothing::default(),
            style: StyleOptions::default(),
            legacy_art_style: None,
            seed: 1,
            global: GlobalOptions::default(),
            frame: FrameOptions::default(),
            regions: Regions::default(),
            surface: SurfaceOptions::default(),
            hair: HairOptions::default(),
            privates: PrivatesOptions::default(),
            output: OutputOptions::default(),
        }
    }
}

/// How the body shape is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Generator {
    /// MakeHuman-derived base mesh plus morph targets.
    #[default]
    Morph,
    /// The morph body rebuilt segment by segment around its skeleton, with
    /// lengths and thicknesses far past what the morphs reach.
    Procedural,
}

/// The old fixed art styles (only read from old files; see [`StyleOptions`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArtStyle {
    #[default]
    Realistic,
    Anime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct GlobalOptions {
    /// 0 = female, 1 = male; values between blend the two.
    pub sex: f32,
    /// Age in years, 1..120. Drives proportions, skin ageing and the adult-only rules.
    pub age_years: f32,
    /// Exact standing height in cm (sole to top of head, excluding hair, horns
    /// and crests). The finished body is scaled to match it exactly.
    pub height_cm: f64,
    pub proportions: Proportions,
    /// Real-world ancestry blend: named weights (for example `african`, `asian`,
    /// `european`). Weights are normalised to sum to 1.
    pub ancestry: BTreeMap<String, f32>,
    pub fantasy_race: Option<FantasyRace>,
    /// Body fat, 0..1 (0.5 = average).
    pub body_fat: f32,
    /// Muscle definition and mass, 0..1 (0.5 = average).
    pub muscle: f32,
    /// Bust size, 0..1 (0.5 = average; the editor's slider goes to 1.5 and
    /// shows the cup and bust measured on the body). Applies to any sex: on
    /// male bodies it works on chest size.
    pub bust_size: f32,
    /// Natural left/right difference, 0..1.
    pub asymmetry: f32,
}

impl Default for GlobalOptions {
    fn default() -> Self {
        let third = 1.0 / 3.0;
        Self {
            sex: 0.5,
            age_years: 25.0,
            height_cm: 170.0,
            proportions: Proportions::default(),
            ancestry: BTreeMap::from([
                ("african".to_string(), third),
                ("asian".to_string(), third),
                ("european".to_string(), third),
            ]),
            fantasy_race: None,
            body_fat: 0.5,
            muscle: 0.5,
            bust_size: 0.5,
            asymmetry: 0.1,
        }
    }
}

/// Offsets from average proportions, each -1..1. They change the body's
/// shape only; the final height always comes from `height_cm`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Proportions {
    /// Head size relative to the body (+ = larger head, more stylised / younger look).
    pub head_size: f32,
    pub torso_length: f32,
    pub arm_length: f32,
    pub leg_length: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FantasyRace {
    /// Preset id of the race, for example `builtin:elf` or `mypack:orc`.
    pub preset: String,
    /// How strongly the race's traits apply, 0..1.
    #[serde(default = "one")]
    pub strength: f32,
    /// What the character had before the race was applied, for the options the
    /// race changed (a partial `.hyuu` file). Put back when the race is
    /// removed or another one is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<serde_json::Value>,
}

fn one() -> f32 {
    1.0
}

/// Skeletal frame offsets, each -1..1.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct FrameOptions {
    pub neck_length: f32,
    pub neck_thickness: f32,
    pub shoulder_width: f32,
    pub hip_width: f32,
    pub glutes: f32,
    /// Spine curve: - = upright / swayback, + = hunched.
    pub posture: f32,
}

/// Settings for one body part: an optional preset plus individual shape values.
///
/// `values` holds named shape controls for that part (for example a nose's
/// `bridge_height`), each -1..1. The names come from the part's asset catalog.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PartSettings {
    /// Id of the preset this part started from, if any.
    pub preset: Option<String>,
    pub values: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Regions {
    pub head: PartSettings,
    pub eyes: PartSettings,
    pub ears: PartSettings,
    pub nose: PartSettings,
    pub mouth: PartSettings,
    pub jaw: PartSettings,
    pub cheeks: PartSettings,
    pub torso: PartSettings,
    /// Breast and nipple shape. Takes effect gradually from age 10 to 18.
    pub chest: PartSettings,
    pub abdomen: PartSettings,
    pub arm_l: PartSettings,
    pub arm_r: PartSettings,
    pub hand_l: PartSettings,
    pub hand_r: PartSettings,
    pub leg_l: PartSettings,
    pub leg_r: PartSettings,
    pub foot_l: PartSettings,
    pub foot_r: PartSettings,
    /// When on, the right side copies the left side on every change.
    pub mirror: MirrorOptions,
}

impl Default for Regions {
    fn default() -> Self {
        Self {
            head: PartSettings::default(),
            eyes: PartSettings::default(),
            ears: PartSettings::default(),
            nose: PartSettings::default(),
            mouth: PartSettings::default(),
            jaw: PartSettings::default(),
            cheeks: PartSettings::default(),
            torso: PartSettings::default(),
            chest: PartSettings::default(),
            abdomen: PartSettings::default(),
            arm_l: PartSettings::default(),
            arm_r: PartSettings::default(),
            hand_l: PartSettings::default(),
            hand_r: PartSettings::default(),
            leg_l: PartSettings::default(),
            leg_r: PartSettings::default(),
            foot_l: PartSettings::default(),
            foot_r: PartSettings::default(),
            mirror: MirrorOptions::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct MirrorOptions {
    pub arms: bool,
    pub hands: bool,
    pub legs: bool,
    pub feet: bool,
}

impl Default for MirrorOptions {
    fn default() -> Self {
        Self { arms: true, hands: true, legs: true, feet: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct SurfaceOptions {
    pub skin: SkinTone,
    pub eye_color: Rgb,
    /// Set for heterochromia; otherwise both eyes use `eye_color`.
    pub eye_color_right: Option<Rgb>,
    pub hair_color: Rgb,
    pub details: SkinDetails,
}

impl Default for SurfaceOptions {
    fn default() -> Self {
        Self {
            skin: SkinTone::default(),
            eye_color: Rgb::new(0x5A, 0x3B, 0x22),
            eye_color_right: None,
            hair_color: Rgb::new(0x3B, 0x2A, 0x1E),
            details: SkinDetails::default(),
        }
    }
}

/// Skin colour. Natural tones come from melanin and hemoglobin amounts;
/// `custom_color` overrides them (blue, green, grey skin for fantasy races).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct SkinTone {
    /// 0..1, light to dark.
    pub melanin: f32,
    /// 0..1, how much red shows through.
    pub hemoglobin: f32,
    pub custom_color: Option<Rgb>,
}

impl Default for SkinTone {
    fn default() -> Self {
        Self { melanin: 0.35, hemoglobin: 0.5, custom_color: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct SkinDetails {
    /// Amounts, 0..1.
    pub freckles: f32,
    pub moles: f32,
    /// Extra wrinkles on top of what age adds.
    pub wrinkles: f32,
    pub pores: f32,
    pub vitiligo: f32,
    pub scars: Vec<Decal>,
    pub birthmarks: Vec<Decal>,
    pub tattoos: Vec<Decal>,
}

/// Longest embedded decal picture, in characters of its data URI.
pub const MAX_EMBEDDED_IMAGE_CHARS: usize = 8 * 1024 * 1024;

/// A picture on the skin: a scar, birthmark or tattoo. It is projected onto
/// the body around its centre, so it wraps over seams.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Decal {
    /// A built-in id (`builtin:scar_line`), an embedded PNG
    /// (`data:image/png;base64,...`), or a path relative to the character or
    /// preset file.
    pub image: String,
    /// Centre, as a point of the body's UV layout (each 0..1, v up).
    pub uv_center: [f32; 2],
    /// Width on the body, in metres (height follows the picture's shape).
    #[serde(default = "default_decal_scale")]
    pub scale: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default = "one")]
    pub opacity: f32,
}

fn default_decal_scale() -> f32 {
    0.1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct HairOptions {
    pub scalp: HairPart,
    pub facial: HairPart,
    pub eyebrows: HairPart,
    pub eyelashes: HairPart,
    pub body: HairPart,
}

impl Default for HairOptions {
    fn default() -> Self {
        Self {
            scalp: HairPart { style: Some("builtin:short02".into()), density: 1.0, length: 0.3 },
            facial: HairPart { style: None, density: 0.6, length: 0.2 },
            eyebrows: HairPart { style: Some("builtin:eyebrow001".into()), density: 1.0, length: 0.3 },
            eyelashes: HairPart { style: Some("builtin:eyelashes01".into()), density: 1.0, length: 0.3 },
            body: HairPart { style: None, density: 0.4, length: 0.3 },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct HairPart {
    /// Style id: a hair mesh (`builtin:short02`), a beard (`builtin:full_beard`)
    /// or a painted style (`builtin:stubble`, `builtin:buzz`, `builtin:natural`).
    /// `None` means no hair of this kind.
    pub style: Option<String>,
    /// 0..1. Applies to beards and painted styles.
    pub density: f32,
    /// 0..1. Applies to beards and painted styles.
    pub length: f32,
}

/// Off by default. Only allowed on adult bodies: see [`crate::constraints`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct PrivatesOptions {
    pub enabled: bool,
    /// Type preset id.
    pub kind: Option<String>,
    pub values: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct OutputOptions {
    pub rig: bool,
    pub face_blendshapes: bool,
    /// Extra lower-detail meshes, 0..4.
    pub lod_count: u8,
    pub texture_resolution: TextureResolution,
    pub formats: Vec<ExportFormat>,
    /// Author name written into formats that record one (VRM).
    pub author: String,
}

impl Default for OutputOptions {
    fn default() -> Self {
        Self {
            rig: true,
            face_blendshapes: true,
            lod_count: 3,
            texture_resolution: TextureResolution::K2,
            formats: vec![ExportFormat::Glb],
            author: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TextureResolution {
    #[serde(rename = "1k")]
    K1,
    #[serde(rename = "2k")]
    K2,
    #[serde(rename = "4k")]
    K4,
}

impl TextureResolution {
    pub fn pixels(self) -> u32 {
        match self {
            TextureResolution::K1 => 1024,
            TextureResolution::K2 => 2048,
            TextureResolution::K4 => 4096,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Glb,
    Gltf,
    Obj,
    Usd,
    Vrm,
    /// Needs Blender installed (headless bridge).
    Fbx,
    /// Needs Blender installed (headless bridge).
    Blend,
}

/// Why a spec was refused. Each problem names the option it is about.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SpecError {
    #[error("this file is not a valid character: {0}")]
    Parse(String),
    #[error("this file was made by a newer version of HYUUMANOIDO (format {found}, this version reads up to {supported}); update the program to open it")]
    TooNew { found: u32, supported: u32 },
    #[error("invalid options:\n{}", .0.iter().map(|p| format!("  - {p}")).collect::<Vec<_>>().join("\n"))]
    Invalid(Vec<String>),
}

impl CharacterSpec {
    /// Parses a `.hyuu` file and validates it.
    pub fn from_json(json: &str) -> Result<(ValidatedSpec, Vec<Adjustment>), SpecError> {
        let spec: CharacterSpec = serde_json::from_str(crate::strip_bom(json)).map_err(|e| SpecError::Parse(e.to_string()))?;
        spec.validate()
    }

    /// Rejects out-of-range or malformed values, then applies the hard
    /// constraints. This is the only way to obtain a [`ValidatedSpec`].
    pub fn validate(mut self) -> Result<(ValidatedSpec, Vec<Adjustment>), SpecError> {
        if let Some(old) = self.legacy_art_style.take() {
            if old == ArtStyle::Anime && self.style == StyleOptions::default() {
                self.style = crate::style::builtin(crate::style::ANIME_PRESET).unwrap_or_default();
            }
        }
        if self.format_version > FORMAT_VERSION {
            return Err(SpecError::TooNew { found: self.format_version, supported: FORMAT_VERSION });
        }
        let mut problems = Vec::new();
        self.check_ranges(&mut problems);
        if !problems.is_empty() {
            return Err(SpecError::Invalid(problems));
        }
        Ok(constraints::apply(self))
    }

    fn check_ranges(&self, p: &mut Vec<String>) {
        if self.format_version == 0 {
            p.push("format_version must be 1 or higher".into());
        }
        crate::style::check(&self.style, p, slider, range);
        for (name, v) in self.procedural.values() {
            slider(p, &format!("procedural.{name}"), v);
        }
        crate::fantasy::check(&self.fantasy, p);
        crate::clothing::check(&self.clothing, p);
        let g = &self.global;
        slider(p, "global.sex", g.sex);
        range(p, "global.age_years", g.age_years as f64, MIN_AGE_YEARS as f64, MAX_AGE_YEARS as f64);
        range(p, "global.height_cm", g.height_cm, MIN_HEIGHT_CM, MAX_HEIGHT_CM);
        slider(p, "global.proportions.head_size", g.proportions.head_size);
        slider(p, "global.proportions.torso_length", g.proportions.torso_length);
        slider(p, "global.proportions.arm_length", g.proportions.arm_length);
        slider(p, "global.proportions.leg_length", g.proportions.leg_length);
        for (k, w) in &g.ancestry {
            ident(p, "global.ancestry", k);
            range(p, &format!("global.ancestry.{k}"), *w as f64, 0.0, f64::MAX);
        }
        if let Some(r) = &g.fantasy_race {
            preset_id(p, "global.fantasy_race.preset", &r.preset);
            slider(p, "global.fantasy_race.strength", r.strength);
        }
        slider(p, "global.body_fat", g.body_fat);
        slider(p, "global.muscle", g.muscle);
        slider(p, "global.bust_size", g.bust_size);
        slider(p, "global.asymmetry", g.asymmetry);

        let f = &self.frame;
        for (name, v) in [
            ("neck_length", f.neck_length),
            ("neck_thickness", f.neck_thickness),
            ("shoulder_width", f.shoulder_width),
            ("hip_width", f.hip_width),
            ("glutes", f.glutes),
            ("posture", f.posture),
        ] {
            slider(p, &format!("frame.{name}"), v);
        }

        for (name, part) in self.regions.parts() {
            part_settings(p, name, part);
        }

        let s = &self.surface;
        slider(p, "surface.skin.melanin", s.skin.melanin);
        slider(p, "surface.skin.hemoglobin", s.skin.hemoglobin);
        let d = &s.details;
        for (name, v) in [
            ("freckles", d.freckles),
            ("moles", d.moles),
            ("wrinkles", d.wrinkles),
            ("pores", d.pores),
            ("vitiligo", d.vitiligo),
        ] {
            slider(p, &format!("surface.details.{name}"), v);
        }
        for (list, decals) in [("scars", &d.scars), ("birthmarks", &d.birthmarks), ("tattoos", &d.tattoos)] {
            for (i, dec) in decals.iter().enumerate() {
                let path = format!("surface.details.{list}[{i}]");
                if dec.image.trim().is_empty() {
                    p.push(format!("{path}.image is empty"));
                }
                let embedded = dec.image.starts_with(crate::decals::DATA_URI_PREFIX);
                if embedded {
                    if dec.image.len() > MAX_EMBEDDED_IMAGE_CHARS {
                        p.push(format!("{path}.image is too large (pictures are limited to about 6 MB)"));
                    }
                } else if dec.image.starts_with("builtin:") {
                    if crate::decals::builtin(&dec.image).is_none() {
                        p.push(format!("{path}.image: unknown built-in decal {}", dec.image));
                    }
                } else if dec.image.contains("..") || dec.image.starts_with('/') || dec.image.starts_with('\\') || dec.image.contains(':') {
                    p.push(format!("{path}.image must be a built-in id, an embedded PNG (data URI) or a path inside the character's folder"));
                }
                range(p, &format!("{path}.uv_center[0]"), dec.uv_center[0] as f64, 0.0, 1.0);
                range(p, &format!("{path}.uv_center[1]"), dec.uv_center[1] as f64, 0.0, 1.0);
                range(p, &format!("{path}.scale"), dec.scale as f64, 0.0001, 100.0);
                range(p, &format!("{path}.rotation_deg"), dec.rotation_deg as f64, -100_000.0, 100_000.0);
                slider(p, &format!("{path}.opacity"), dec.opacity);
            }
        }

        let h = &self.hair;
        for (name, part) in [
            ("scalp", &h.scalp),
            ("facial", &h.facial),
            ("eyebrows", &h.eyebrows),
            ("eyelashes", &h.eyelashes),
            ("body", &h.body),
        ] {
            if let Some(id) = &part.style {
                preset_id(p, &format!("hair.{name}.style"), id);
            }
            slider(p, &format!("hair.{name}.density"), part.density);
            slider(p, &format!("hair.{name}.length"), part.length);
        }

        if let Some(id) = &self.privates.kind {
            preset_id(p, "privates.kind", id);
        }
        catalog_values(p, "privates", "privates", &self.privates.values);

        if self.output.lod_count > 4 {
            p.push(format!("output.lod_count must be 0..4 (got {})", self.output.lod_count));
        }
        if self.output.author.chars().count() > 200 {
            p.push("output.author is longer than 200 characters".into());
        }
        if self.name.chars().count() > 200 {
            p.push("name is longer than 200 characters".into());
        }
    }
}

impl Regions {
    /// A part by its spec name (`nose`, `arm_l`...).
    pub fn part_mut(&mut self, name: &str) -> Option<&mut PartSettings> {
        Some(match name {
            "head" => &mut self.head,
            "eyes" => &mut self.eyes,
            "ears" => &mut self.ears,
            "nose" => &mut self.nose,
            "mouth" => &mut self.mouth,
            "jaw" => &mut self.jaw,
            "cheeks" => &mut self.cheeks,
            "torso" => &mut self.torso,
            "chest" => &mut self.chest,
            "abdomen" => &mut self.abdomen,
            "arm_l" => &mut self.arm_l,
            "arm_r" => &mut self.arm_r,
            "hand_l" => &mut self.hand_l,
            "hand_r" => &mut self.hand_r,
            "leg_l" => &mut self.leg_l,
            "leg_r" => &mut self.leg_r,
            "foot_l" => &mut self.foot_l,
            "foot_r" => &mut self.foot_r,
            _ => return None,
        })
    }

    /// Every part with its name, in a fixed order.
    pub fn parts(&self) -> [(&'static str, &PartSettings); 18] {
        [
            ("head", &self.head),
            ("eyes", &self.eyes),
            ("ears", &self.ears),
            ("nose", &self.nose),
            ("mouth", &self.mouth),
            ("jaw", &self.jaw),
            ("cheeks", &self.cheeks),
            ("torso", &self.torso),
            ("chest", &self.chest),
            ("abdomen", &self.abdomen),
            ("arm_l", &self.arm_l),
            ("arm_r", &self.arm_r),
            ("hand_l", &self.hand_l),
            ("hand_r", &self.hand_r),
            ("leg_l", &self.leg_l),
            ("leg_r", &self.leg_r),
            ("foot_l", &self.foot_l),
            ("foot_r", &self.foot_r),
        ]
    }
}

fn range(p: &mut Vec<String>, path: &str, v: f64, min: f64, max: f64) {
    if !v.is_finite() || v < min || v > max {
        if max == f64::MAX {
            p.push(format!("{path} must be {min} or more (got {v})"));
        } else {
            p.push(format!("{path} must be between {min} and {max} (got {v})"));
        }
    }
}

/// A slider-style value: anything finite within [`VALUE_LIMIT`].
fn slider(p: &mut Vec<String>, path: &str, v: f32) {
    range(p, path, v as f64, -VALUE_LIMIT as f64, VALUE_LIMIT as f64);
}

/// Value names: lowercase letters, digits and underscores.
fn ident(p: &mut Vec<String>, path: &str, k: &str) {
    let ok = !k.is_empty() && k.len() <= 64 && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !ok {
        p.push(format!("{path}: \"{k}\" is not a valid name (use lowercase letters, digits and _)"));
    }
}

/// Preset ids: `namespace:name`, each part an identifier (hyphens allowed).
pub fn is_valid_preset_id(id: &str) -> bool {
    let part_ok = |s: &str| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    match id.split_once(':') {
        Some((ns, name)) => part_ok(ns) && part_ok(name),
        None => false,
    }
}

fn preset_id(p: &mut Vec<String>, path: &str, id: &str) {
    if !is_valid_preset_id(id) {
        p.push(format!("{path}: \"{id}\" is not a valid preset id (expected \"pack:name\", lowercase)"));
    }
}

fn part_settings(p: &mut Vec<String>, name: &str, part: &PartSettings) {
    let path = format!("regions.{name}");
    if let Some(id) = &part.preset {
        preset_id(p, &format!("{path}.preset"), id);
    }
    catalog_values(p, &path, name, &part.values);
}

/// Values must be controls the part's catalog region knows (any value within [`VALUE_LIMIT`]).
fn catalog_values(p: &mut Vec<String>, path: &str, part: &str, values: &BTreeMap<String, f32>) {
    let Some(region) = crate::catalog::region_for_part(part) else {
        p.push(format!("{path}: no such body part"));
        return;
    };
    for (k, v) in values {
        match region.control(k) {
            Some(_) => slider(p, &format!("{path}.values.{k}"), *v),
            None => p.push(format!("{path}.values.{k}: \"{k}\" is not a {} control", region.label.to_lowercase())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_spec_is_valid_and_round_trips() {
        let (v, adj) = CharacterSpec::default().validate().unwrap();
        assert!(adj.is_empty(), "{adj:?}");
        let json = serde_json::to_string_pretty(v.spec()).unwrap();
        let (back, _) = CharacterSpec::from_json(&json).unwrap();
        assert_eq!(back.spec(), v.spec());
    }

    #[test]
    fn minimal_file_uses_defaults() {
        let (v, _) = CharacterSpec::from_json(r#"{ "global": { "height_cm": 182.88 } }"#).unwrap();
        assert_eq!(v.spec().global.height_cm, 182.88);
        assert_eq!(v.spec().global.age_years, 25.0);
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let err = CharacterSpec::from_json(r#"{ "global": { "heigth_cm": 180 } }"#).unwrap_err();
        assert!(matches!(err, SpecError::Parse(m) if m.contains("heigth_cm")));
    }

    #[test]
    fn out_of_range_values_are_listed_by_path() {
        let err = CharacterSpec::from_json(
            r#"{ "global": { "height_cm": 900000, "muscle": 200 }, "regions": { "nose": { "values": { "bridge_hump": -300, "bridge_heigth": 0.2 } }, "head": { "values": { "shape_oval": 101 } } } }"#,
        )
        .unwrap_err();
        let SpecError::Invalid(problems) = err else { panic!("{err:?}") };
        assert_eq!(problems.len(), 5, "{problems:?}");
        assert!(problems.iter().any(|m| m.starts_with("global.height_cm")));
        assert!(problems.iter().any(|m| m.starts_with("global.muscle")));
        assert!(problems.iter().any(|m| m.starts_with("regions.nose.values.bridge_hump")));
        assert!(problems.iter().any(|m| m.starts_with("regions.nose.values.bridge_heigth") && m.contains("not a nose control")));
        assert!(problems.iter().any(|m| m.starts_with("regions.head.values.shape_oval")));
    }

    #[test]
    fn typed_values_may_go_past_the_sliders() {
        let json = r#"{ "global": { "height_cm": 2500, "muscle": 2.5, "bust_size": 3, "body_fat": -0.4, "age_years": 600 },
                        "frame": { "glutes": -4 }, "regions": { "head": { "values": { "shape_oval": -0.5 } } } }"#;
        let (v, _) = CharacterSpec::from_json(json).unwrap();
        assert_eq!(v.spec().global.bust_size, 3.0);
        assert_eq!(v.spec().frame.glutes, -4.0);
    }

    #[test]
    fn left_right_parts_use_their_region_controls() {
        let ok = r#"{ "regions": { "mirror": { "hands": false }, "hand_r": { "values": { "finger_length": 0.4 } } } }"#;
        assert!(CharacterSpec::from_json(ok).is_ok());
        let bad = r#"{ "regions": { "hand_r": { "values": { "upper_length": 0.4 } } } }"#;
        assert!(CharacterSpec::from_json(bad).is_err());
    }

    #[test]
    fn newer_files_are_refused() {
        let err = CharacterSpec::from_json(r#"{ "format_version": 99 }"#).unwrap_err();
        assert_eq!(err, SpecError::TooNew { found: 99, supported: FORMAT_VERSION });
    }

    #[test]
    fn decal_paths_cannot_escape_the_folder() {
        for bad in ["../../secret.png", "C:/x.png", "/etc/x.png"] {
            let json = format!(
                r#"{{ "surface": {{ "details": {{ "tattoos": [ {{ "image": "{bad}", "uv_center": [0.5, 0.5] }} ] }} }} }}"#
            );
            assert!(CharacterSpec::from_json(&json).is_err(), "{bad} was accepted");
        }
        let ok = r#"{ "surface": { "details": { "tattoos": [ { "image": "tattoos/rose.png", "uv_center": [0.5, 0.5] } ] } } }"#;
        assert!(CharacterSpec::from_json(ok).is_ok());
        let embedded = r#"{ "surface": { "details": { "tattoos": [ { "image": "data:image/png;base64,iVBORw0KGgo=", "uv_center": [0.5, 0.5] } ] } } }"#;
        assert!(CharacterSpec::from_json(embedded).is_ok());
        let other_type = r#"{ "surface": { "details": { "tattoos": [ { "image": "data:text/html;base64,PGI+", "uv_center": [0.5, 0.5] } ] } } }"#;
        assert!(CharacterSpec::from_json(other_type).is_err());
        let builtin = r#"{ "surface": { "details": { "scars": [ { "image": "builtin:scar_line", "uv_center": [0.5, 0.5] } ] } } }"#;
        assert!(CharacterSpec::from_json(builtin).is_ok());
        let unknown = r#"{ "surface": { "details": { "scars": [ { "image": "builtin:nope", "uv_center": [0.5, 0.5] } ] } } }"#;
        assert!(CharacterSpec::from_json(unknown).is_err());
    }

    #[test]
    fn colors_are_hex() {
        let (v, _) = CharacterSpec::from_json(r##"{ "surface": { "eye_color": "#2E8B57" } }"##).unwrap();
        assert_eq!(v.spec().surface.eye_color, Rgb::new(0x2E, 0x8B, 0x57));
        assert!(CharacterSpec::from_json(r#"{ "surface": { "eye_color": "green" } }"#).is_err());
    }
}
