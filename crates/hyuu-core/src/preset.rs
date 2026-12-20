//! Presets (`.hyuupreset`) and preset packs (`.hyuupack` manifests).
//!
//! A preset is data only: a category plus a partial set of option values for
//! that category, merged onto the character with JSON Merge Patch (RFC 7386).
//! Applying one always goes back through [`CharacterSpec::validate`], so a
//! preset can never break a constraint (a privates preset does nothing on a
//! minor's body) or slip in an unknown or out-of-range value.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::constraints::{Adjustment, ValidatedSpec};
use crate::spec::{is_valid_preset_id, CharacterSpec, SpecError};

pub const PRESET_FORMAT_VERSION: u32 = 1;
pub const PACK_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PresetCategory {
    /// A whole character; `values` is a partial `.hyuu` file.
    FullBody,
    Global,
    /// A fantasy race; `values` is a partial `.hyuu` file holding the race's traits.
    FantasyRace,
    Frame,
    Head,
    Eyes,
    Ears,
    Nose,
    Mouth,
    Jaw,
    Cheeks,
    Torso,
    Chest,
    Abdomen,
    /// Applies to the left arm, right arm or both.
    Arm,
    Hand,
    Leg,
    Foot,
    Skin,
    SkinDetails,
    ScalpHair,
    FacialHair,
    Eyebrows,
    Eyelashes,
    BodyHair,
    Privates,
    /// An art style: `values` is a `style` section (shape offsets and look).
    Style,
    /// Procedural segment lengths and thicknesses (`procedural` section).
    Procedural,
    /// A set of fantasy parts (`fantasy` section); parts it doesn't have are removed.
    FantasyParts,
    Output,
}

/// Which side a left/right preset (arm, hand, leg, foot) goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    /// Optional editor hint pointing at `preset.schema.json`; ignored.
    #[serde(default, rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub format_version: u32,
    /// `pack:name`, lowercase; built-in presets use the `builtin` pack.
    pub id: String,
    /// Name shown in the preset picker.
    pub name: String,
    pub category: PresetCategory,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Option values, shaped like the matching part of a `.hyuu` file.
    pub values: Value,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PresetError {
    #[error("not a valid preset file: {0}")]
    Parse(String),
    #[error("preset made by a newer version of HYUUMANOIDO (format {found}, this version reads up to {supported})")]
    TooNew { found: u32, supported: u32 },
    #[error("preset \"{name}\": {problem}")]
    Invalid { name: String, problem: String },
    #[error("preset \"{name}\" can't be applied: {source}")]
    Apply { name: String, source: SpecError },
}

impl Preset {
    pub fn from_json(json: &str) -> Result<Preset, PresetError> {
        let p: Preset = serde_json::from_str(crate::strip_bom(json)).map_err(|e| PresetError::Parse(e.to_string()))?;
        p.check()?;
        Ok(p)
    }

    fn check(&self) -> Result<(), PresetError> {
        if self.format_version > PRESET_FORMAT_VERSION {
            return Err(PresetError::TooNew { found: self.format_version, supported: PRESET_FORMAT_VERSION });
        }
        let invalid = |problem: &str| PresetError::Invalid { name: self.name.clone(), problem: problem.into() };
        if !is_valid_preset_id(&self.id) {
            return Err(invalid("id must look like \"pack:name\" (lowercase letters, digits, _ and -)"));
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 100 {
            return Err(invalid("name must be 1 to 100 characters"));
        }
        if !self.values.is_object() {
            return Err(invalid("values must be an object"));
        }
        Ok(())
    }

    /// The pack namespace of this preset's id (`"builtin"` for `builtin:elf`).
    pub fn namespace(&self) -> &str {
        self.id.split_once(':').map_or("", |(ns, _)| ns)
    }
}

/// Where in a `.hyuu` file each category's values go. Paths are JSON keys from
/// the root; an empty path is the root itself.
fn target_paths(category: PresetCategory, side: Side, spec: &CharacterSpec) -> Vec<Vec<&'static str>> {
    use PresetCategory::*;
    let sided = |l: &'static str, r: &'static str, mirrored: bool| -> Vec<Vec<&'static str>> {
        // With mirroring on, the right side always copies the left, so a
        // one-side preset goes on both or it would be overwritten.
        match (side, mirrored) {
            (Side::Left, false) => vec![vec!["regions", l]],
            (Side::Right, false) => vec![vec!["regions", r]],
            _ => vec![vec!["regions", l], vec!["regions", r]],
        }
    };
    let m = &spec.regions.mirror;
    match category {
        FullBody | FantasyRace => vec![vec![]],
        Global => vec![vec!["global"]],
        Frame => vec![vec!["frame"]],
        Head => vec![vec!["regions", "head"]],
        Eyes => vec![vec!["regions", "eyes"]],
        Ears => vec![vec!["regions", "ears"]],
        Nose => vec![vec!["regions", "nose"]],
        Mouth => vec![vec!["regions", "mouth"]],
        Jaw => vec![vec!["regions", "jaw"]],
        Cheeks => vec![vec!["regions", "cheeks"]],
        Torso => vec![vec!["regions", "torso"]],
        Chest => vec![vec!["regions", "chest"]],
        Abdomen => vec![vec!["regions", "abdomen"]],
        Arm => sided("arm_l", "arm_r", m.arms),
        Hand => sided("hand_l", "hand_r", m.hands),
        Leg => sided("leg_l", "leg_r", m.legs),
        Foot => sided("foot_l", "foot_r", m.feet),
        Skin => vec![vec!["surface", "skin"]],
        SkinDetails => vec![vec!["surface", "details"]],
        ScalpHair => vec![vec!["hair", "scalp"]],
        FacialHair => vec![vec!["hair", "facial"]],
        Eyebrows => vec![vec!["hair", "eyebrows"]],
        Eyelashes => vec![vec!["hair", "eyelashes"]],
        BodyHair => vec![vec!["hair", "body"]],
        Privates => vec![vec!["privates"]],
        Style => vec![vec!["style"]],
        Procedural => vec![vec!["procedural"]],
        FantasyParts => vec![vec!["fantasy"]],
        Output => vec![vec!["output"]],
    }
}

fn is_part_category(c: PresetCategory) -> bool {
    use PresetCategory::*;
    matches!(c, Head | Eyes | Ears | Nose | Mouth | Jaw | Cheeks | Torso | Chest | Abdomen | Arm | Hand | Leg | Foot)
}

/// Applies a preset and re-validates. `side` only matters for arm, hand, leg
/// and foot presets.
pub fn apply_preset(base: &ValidatedSpec, preset: &Preset, side: Side) -> Result<(ValidatedSpec, Vec<Adjustment>), PresetError> {
    preset.check()?;
    let mut doc = serde_json::to_value(base.spec()).expect("spec serializes");

    let mut patch = preset.values.clone();
    if let Value::Object(obj) = &mut patch {
        // A preset never changes the file's format version.
        obj.remove("format_version");
    }
    if is_part_category(preset.category) {
        if let Value::Object(obj) = &mut patch {
            obj.insert("preset".into(), Value::String(preset.id.clone()));
        }
    }

    if preset.category == PresetCategory::Style {
        // A style replaces the whole style (offsets from the old one must not
        // linger), keeping the character's strength.
        let strength = doc["style"]["strength"].clone();
        let mut fresh = serde_json::to_value(crate::style::StyleOptions::default()).expect("style serializes");
        fresh["strength"] = strength;
        doc["style"] = fresh;
        if let Value::Object(obj) = &mut patch {
            obj.remove("strength");
            obj.insert("preset".into(), Value::String(preset.id.clone()));
        }
    }

    for path in target_paths(preset.category, side, base.spec()) {
        let target = path.iter().fold(&mut doc, |node, key| {
            let obj = node.as_object_mut().expect("spec sections are objects");
            obj.entry(*key).or_insert_with(|| Value::Object(Map::new()))
        });
        merge_patch(target, &patch);
    }

    if preset.category == PresetCategory::Procedural {
        // A procedural shape only shows with the procedural generator.
        doc["generator"] = Value::String("procedural".into());
    }

    if preset.category == PresetCategory::FantasyRace {
        doc["global"]["fantasy_race"] = serde_json::json!({ "preset": preset.id, "strength": 1.0 });
    }

    let spec: CharacterSpec = serde_json::from_value(doc)
        .map_err(|e| PresetError::Apply { name: preset.name.clone(), source: SpecError::Parse(e.to_string()) })?;
    spec.validate().map_err(|source| PresetError::Apply { name: preset.name.clone(), source })
}

/// JSON Merge Patch (RFC 7386).
fn merge_patch(target: &mut Value, patch: &Value) {
    match patch {
        Value::Object(p) => {
            if !target.is_object() {
                *target = Value::Object(Map::new());
            }
            let t = target.as_object_mut().unwrap();
            for (k, v) in p {
                if v.is_null() {
                    t.remove(k);
                } else {
                    merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
        _ => *target = patch.clone(),
    }
}

/// `manifest.json` at the root of a `.hyuupack` zip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    /// Optional editor hint pointing at `pack.schema.json`; ignored.
    #[serde(default, rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub format_version: u32,
    /// Namespace for every preset in the pack (`mypack` -> `mypack:elf_ears`).
    pub id: String,
    pub name: String,
    pub author: String,
    /// The pack's own version, for example `1.2.0`.
    pub version: String,
    /// Licence for the pack's contents, for example `CC0-1.0` or `CC-BY-4.0`.
    pub license: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    /// Paths of `.hyuupreset` files inside the pack.
    pub presets: Vec<String>,
}

impl PackManifest {
    pub fn from_json(json: &str) -> Result<PackManifest, String> {
        let m: PackManifest = serde_json::from_str(crate::strip_bom(json)).map_err(|e| format!("not a valid pack manifest: {e}"))?;
        if m.format_version > PACK_FORMAT_VERSION {
            return Err(format!("pack made by a newer version of HYUUMANOIDO (format {})", m.format_version));
        }
        if !is_valid_preset_id(&format!("{}:x", m.id)) || m.id == "builtin" {
            return Err(format!("pack id \"{}\" must be lowercase letters, digits, _ or -, and not \"builtin\"", m.id));
        }
        for p in &m.presets {
            if !is_safe_relative_path(p) {
                return Err(format!("preset path \"{p}\" must be a relative path inside the pack"));
            }
        }
        Ok(m)
    }

    /// A pack may only contain presets in its own namespace.
    pub fn owns(&self, preset: &Preset) -> bool {
        preset.namespace() == self.id
    }
}

/// True for paths like `presets/elf.hyuupreset`: relative, no `..`, no drive.
pub fn is_safe_relative_path(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.starts_with('\\')
        && !p.contains(':')
        && p.split(['/', '\\']).all(|seg| !seg.is_empty() && seg != ".." && seg != ".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::PrivatesOptions;

    fn base() -> ValidatedSpec {
        CharacterSpec::default().validate().unwrap().0
    }

    fn preset(category: &str, values: &str) -> Preset {
        Preset::from_json(&format!(
            r#"{{ "format_version": 1, "id": "test:p", "name": "Test", "category": "{category}", "values": {values} }}"#
        ))
        .unwrap()
    }

    #[test]
    fn part_preset_sets_values_and_records_its_id() {
        let (v, _) = apply_preset(&base(), &preset("nose", r#"{ "values": { "bridge_hump": 0.4 } }"#), Side::Both).unwrap();
        assert_eq!(v.spec().regions.nose.values["bridge_hump"], 0.4);
        assert_eq!(v.spec().regions.nose.preset.as_deref(), Some("test:p"));
    }

    #[test]
    fn one_side_preset_with_mirror_on_goes_on_both_sides() {
        let p = preset("hand", r#"{ "values": { "finger_length": 0.3 } }"#);
        let (v, _) = apply_preset(&base(), &p, Side::Right).unwrap();
        assert_eq!(v.spec().regions.hand_l.values["finger_length"], 0.3);
        assert_eq!(v.spec().regions.hand_r.values["finger_length"], 0.3);

        let (unmirrored, _) = base().edit(|s| s.regions.mirror.hands = false).unwrap();
        let (v, _) = apply_preset(&unmirrored, &p, Side::Right).unwrap();
        assert!(v.spec().regions.hand_l.values.is_empty());
        assert_eq!(v.spec().regions.hand_r.values["finger_length"], 0.3);
    }

    #[test]
    fn privates_preset_does_nothing_on_a_minor() {
        let p = preset("privates", r#"{ "enabled": true, "kind": "test:type_a" }"#);
        let (child, _) = base().edit(|s| s.global.age_years = 14.0).unwrap();
        let (v, adj) = apply_preset(&child, &p, Side::Both).unwrap();
        assert_eq!(v.spec().privates, PrivatesOptions::default());
        assert!(adj.contains(&Adjustment::PrivatesRemovedForMinor));

        let (adult, _) = apply_preset(&base(), &p, Side::Both).unwrap();
        assert!(adult.spec().privates.enabled);
    }

    #[test]
    fn full_body_preset_that_enables_privates_on_a_child_is_neutralised() {
        let p = preset("full_body", r#"{ "global": { "age_years": 10 }, "privates": { "enabled": true } }"#);
        let (v, _) = apply_preset(&base(), &p, Side::Both).unwrap();
        assert!(!v.spec().privates.enabled);
    }

    #[test]
    fn bad_preset_values_are_rejected() {
        let unknown = preset("frame", r#"{ "shoulder_wdith": 0.5 }"#);
        assert!(matches!(apply_preset(&base(), &unknown, Side::Both), Err(PresetError::Apply { .. })));
        let out_of_range = preset("global", r#"{ "height_cm": 500000 }"#);
        assert!(matches!(apply_preset(&base(), &out_of_range, Side::Both), Err(PresetError::Apply { .. })));
    }

    #[test]
    fn procedural_preset_turns_the_generator_on() {
        let p = preset("procedural", r#"{ "thigh_length": 0.5 }"#);
        let (v, _) = apply_preset(&base(), &p, Side::Both).unwrap();
        assert_eq!(v.spec().generator, crate::spec::Generator::Procedural);
        assert_eq!(v.spec().procedural.thigh_length, 0.5);
    }

    #[test]
    fn fantasy_parts_preset_replaces_the_parts() {
        let mut s = CharacterSpec::default();
        s.fantasy.tusks = Some(Default::default());
        let start = s.validate().unwrap().0;
        let p = preset("fantasy_parts", r#"{ "horns": { "style": "ram" }, "tusks": null }"#);
        let (v, _) = apply_preset(&start, &p, Side::Both).unwrap();
        assert_eq!(v.spec().fantasy.horns.as_ref().unwrap().style, crate::fantasy::HornStyle::Ram);
        assert!(v.spec().fantasy.tusks.is_none());
    }

    #[test]
    fn fantasy_race_preset_records_the_race() {
        let p = preset("fantasy_race", r##"{ "surface": { "skin": { "custom_color": "#5B7F4A" } }, "regions": { "ears": { "values": { "point": 1.0 } } } }"##);
        let (v, _) = apply_preset(&base(), &p, Side::Both).unwrap();
        assert_eq!(v.spec().global.fantasy_race.as_ref().unwrap().preset, "test:p");
        assert_eq!(v.spec().regions.ears.values["point"], 1.0);
    }

    #[test]
    fn preset_cannot_change_format_version() {
        let p = preset("full_body", r#"{ "format_version": 99, "name": "X" }"#);
        let (v, _) = apply_preset(&base(), &p, Side::Both).unwrap();
        assert_eq!(v.spec().format_version, crate::spec::FORMAT_VERSION);
    }

    #[test]
    fn pack_manifest_checks() {
        let ok = r#"{ "format_version": 1, "id": "orcs", "name": "Orcs", "author": "A", "version": "1.0.0", "license": "CC0-1.0", "presets": ["races/orc.hyuupreset"] }"#;
        let m = PackManifest::from_json(ok).unwrap();
        assert!(m.owns(&Preset { id: "orcs:orc".into(), ..preset("global", "{}") }));
        assert!(!m.owns(&preset("global", "{}")));
        for bad_path in ["../x.hyuupreset", "C:/x.hyuupreset", "/x", "a//b"] {
            let json = ok.replace("races/orc.hyuupreset", bad_path);
            assert!(PackManifest::from_json(&json).is_err(), "{bad_path}");
        }
        assert!(PackManifest::from_json(&ok.replace("\"orcs\"", "\"builtin\"")).is_err());
    }

}
