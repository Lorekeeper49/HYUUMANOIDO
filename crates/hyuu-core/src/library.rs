//! The preset library: built-in presets, presets saved by the user, and
//! presets from installed packs.
//!
//! File access stays outside the core (the desktop app reads folders and zip
//! files); this module holds the rules: what a valid pack is, which ids a
//! source may use, and how a preset is cut out of a character.

use serde::Serialize;
use serde_json::Value;

use crate::constraints::ValidatedSpec;
use crate::preset::{is_safe_relative_path, PackManifest, Preset, PresetCategory, Side, PRESET_FORMAT_VERSION};

include!(concat!(env!("OUT_DIR"), "/builtin_presets.rs"));

/// Namespace for presets the user saves themselves.
pub const USER_NAMESPACE: &str = "user";
/// Namespace for presets that ship with the program.
pub const BUILTIN_NAMESPACE: &str = "builtin";

/// Limits for a pack, so a broken or hostile file can't exhaust memory.
pub const MAX_PACK_PRESETS: usize = 2000;
/// (Roomy, because fabric and tattoo pictures are stored inside.)
pub const MAX_PRESET_BYTES: usize = 32 << 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Builtin,
    User,
    Pack { id: String, name: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub preset: Preset,
    pub source: Source,
}

/// Every built-in preset. They are checked by the test suite, so a broken one
/// never ships; at runtime a broken one is skipped.
pub fn builtin_presets() -> Vec<Preset> {
    BUILTIN_PRESETS.iter().filter_map(|(_, text)| Preset::from_json(text).ok()).collect()
}

pub fn builtin_entries() -> Vec<Entry> {
    builtin_presets().into_iter().map(|preset| Entry { preset, source: Source::Builtin }).collect()
}

/// File name of a built-in preset's thumbnail in `app/public/thumbnails`.
pub fn thumbnail_name(id: &str) -> String {
    format!("{}.jpg", id.split_once(':').map_or(id, |(_, name)| name))
}

/// Checks a user preset file: it must parse and use the `user` namespace.
pub fn load_user_preset(text: &str) -> Result<Preset, String> {
    if text.len() > MAX_PRESET_BYTES {
        return Err(format!("preset file is larger than {} MB", MAX_PRESET_BYTES >> 20));
    }
    let p = Preset::from_json(text).map_err(|e| e.to_string())?;
    if p.namespace() != USER_NAMESPACE {
        return Err(format!("\"{}\" is not a user preset id (expected \"user:...\")", p.id));
    }
    Ok(p)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoadedPack {
    pub manifest: PackManifest,
    pub presets: Vec<Preset>,
    /// Presets that were skipped, and why.
    pub warnings: Vec<String>,
}

/// Loads a pack from its manifest and a way to read the files it lists.
/// Presets that fail to load, or that use another pack's namespace, are
/// skipped with a warning rather than failing the whole pack.
pub fn load_pack(manifest_json: &str, mut read: impl FnMut(&str) -> Option<String>) -> Result<LoadedPack, String> {
    let manifest = PackManifest::from_json(manifest_json)?;
    if manifest.id == USER_NAMESPACE {
        return Err("a pack can't use the id \"user\"".into());
    }
    if manifest.presets.len() > MAX_PACK_PRESETS {
        return Err(format!("pack lists {} presets; the limit is {MAX_PACK_PRESETS}", manifest.presets.len()));
    }
    let mut presets = Vec::new();
    let mut warnings = Vec::new();
    for path in &manifest.presets {
        let Some(text) = read(path) else {
            warnings.push(format!("{path}: listed in the manifest but missing from the pack"));
            continue;
        };
        if text.len() > MAX_PRESET_BYTES {
            warnings.push(format!("{path}: larger than {} MB, skipped", MAX_PRESET_BYTES >> 20));
            continue;
        }
        match Preset::from_json(&text) {
            Ok(p) if manifest.owns(&p) => presets.push(p),
            Ok(p) => warnings.push(format!("{path}: id \"{}\" is outside this pack's namespace \"{}:\"", p.id, manifest.id)),
            Err(e) => warnings.push(format!("{path}: {e}")),
        }
    }
    Ok(LoadedPack { manifest, presets, warnings })
}

/// Builds a pack manifest and file list from user presets, renaming their ids
/// into the pack's namespace. Returns `(manifest JSON, [(path, preset JSON)])`.
pub fn build_pack(mut manifest: PackManifest, presets: &[Preset]) -> Result<(String, Vec<(String, String)>), String> {
    if presets.is_empty() {
        return Err("choose at least one preset for the pack".into());
    }
    manifest.presets.clear();
    let mut files = Vec::new();
    for p in presets {
        let name = p.id.split_once(':').map_or(p.id.as_str(), |(_, n)| n);
        let mut q = p.clone();
        q.id = format!("{}:{name}", manifest.id);
        q.schema = None;
        let path = format!("presets/{}/{name}.hyuupreset", category_folder(q.category));
        if !is_safe_relative_path(&path) {
            return Err(format!("can't build a file name for {}", p.id));
        }
        if files.iter().any(|(existing, _)| existing == &path) {
            return Err(format!("two presets would both be saved as {path}"));
        }
        manifest.presets.push(path.clone());
        files.push((path, serde_json::to_string_pretty(&q).expect("preset serializes")));
    }
    let manifest_json = serde_json::to_string_pretty(&manifest).expect("manifest serializes");
    // Round-trip through the loader, so we never write a pack we can't read back.
    let check = load_pack(&manifest_json, |path| files.iter().find(|(p, _)| p == path).map(|(_, t)| t.clone()))?;
    if !check.warnings.is_empty() {
        return Err(check.warnings.join("; "));
    }
    Ok((manifest_json, files))
}

fn category_folder(c: PresetCategory) -> String {
    serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_else(|| "other".into())
}

/// Turns a display name into an id part: `"Sharp Nose #2"` -> `sharp_nose_2`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_end_matches('_').chars().take(64).collect::<String>();
    if out.is_empty() { "preset".into() } else { out }
}

/// Cuts a preset for one category out of a character.
pub fn preset_from_spec(spec: &ValidatedSpec, category: PresetCategory, side: Side, name: &str, author: Option<String>, description: Option<String>) -> Result<Preset, String> {
    use PresetCategory::*;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("preset name must be 1 to 100 characters".into());
    }
    let doc = serde_json::to_value(spec.spec()).expect("spec serializes");
    let sided = |l: &str, r: &str| if side == Side::Right { r.to_string() } else { l.to_string() };
    let path: Vec<String> = match category {
        FullBody | FantasyRace => vec![],
        Global => vec!["global".into()],
        Frame => vec!["frame".into()],
        Head | Eyes | Ears | Nose | Mouth | Jaw | Cheeks | Torso | Chest | Abdomen => {
            vec!["regions".into(), category_folder(category)]
        }
        Arm => vec!["regions".into(), sided("arm_l", "arm_r")],
        Hand => vec!["regions".into(), sided("hand_l", "hand_r")],
        Leg => vec!["regions".into(), sided("leg_l", "leg_r")],
        Foot => vec!["regions".into(), sided("foot_l", "foot_r")],
        Skin => vec!["surface".into(), "skin".into()],
        SkinDetails => vec!["surface".into(), "details".into()],
        ScalpHair => vec!["hair".into(), "scalp".into()],
        FacialHair => vec!["hair".into(), "facial".into()],
        Eyebrows => vec!["hair".into(), "eyebrows".into()],
        Eyelashes => vec!["hair".into(), "eyelashes".into()],
        BodyHair => vec!["hair".into(), "body".into()],
        Privates => vec!["privates".into()],
        Style => vec!["style".into()],
        Procedural => vec!["procedural".into()],
        FantasyParts => vec!["fantasy".into()],
        Outfit => vec!["clothing".into()],
        Output => vec!["output".into()],
    };
    let mut values = path.iter().fold(Some(&doc), |node, key| node.and_then(|n| n.get(key))).cloned().unwrap_or(Value::Null);
    if let Value::Object(obj) = &mut values {
        match category {
            FullBody | FantasyRace => {
                for k in ["$schema", "format_version", "name"] {
                    obj.remove(k);
                }
                if category == FantasyRace {
                    if let Some(Value::Object(g)) = obj.get_mut("global") {
                        g.remove("fantasy_race");
                    }
                } else if let Some(Value::Object(r)) = obj.get_mut("global").and_then(|g| g.get_mut("fantasy_race")) {
                    r.remove("before");
                }
            }
            Head | Eyes | Ears | Nose | Mouth | Jaw | Cheeks | Torso | Chest | Abdomen | Arm | Hand | Leg | Foot => {
                obj.remove("preset");
            }
            Style => {
                obj.remove("preset");
                obj.remove("strength");
            }
            ScalpHair => {
                obj.insert("color".into(), doc["surface"]["hair_color"].clone());
            }
            _ => {}
        }
    } else {
        return Err("nothing to save for that category".into());
    }
    tidy_numbers(&mut values);
    let preset = Preset {
        schema: None,
        format_version: PRESET_FORMAT_VERSION,
        id: format!("{USER_NAMESPACE}:{}", slug(name)),
        name: name.to_string(),
        category,
        author: author.filter(|a| !a.trim().is_empty()),
        description: description.filter(|d| !d.trim().is_empty()),
        tags: vec![],
        values,
    };
    // Must load back cleanly.
    Preset::from_json(&serde_json::to_string(&preset).expect("preset serializes")).map_err(|e| e.to_string())
}

/// Options are `f32`; through `serde_json::Value` they widen to f64 and print
/// as `0.699999988079071`. Round to 6 decimals so saved files read `0.7`.
pub(crate) fn tidy_numbers(v: &mut Value) {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap();
            if let Some(t) = serde_json::Number::from_f64((x * 1e6).round() / 1e6) {
                *n = t;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(tidy_numbers),
        Value::Object(o) => o.values_mut().for_each(tidy_numbers),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::apply_preset;
    use crate::CharacterSpec;

    fn base() -> ValidatedSpec {
        CharacterSpec::default().validate().unwrap().0
    }

    #[test]
    fn builtin_presets_are_all_valid_and_apply() {
        assert!(!BUILTIN_PRESETS.is_empty(), "no built-in presets embedded");
        for (path, text) in BUILTIN_PRESETS {
            let p = Preset::from_json(text).unwrap_or_else(|e| panic!("{path}: {e}"));
            assert_eq!(p.namespace(), BUILTIN_NAMESPACE, "{path}");
            apply_preset(&base(), &p, Side::Both).unwrap_or_else(|e| panic!("{path}: {e}"));
        }
        assert_eq!(builtin_presets().len(), BUILTIN_PRESETS.len());
    }

    #[test]
    fn saved_preset_round_trips() {
        let (spec, _) = base()
            .edit(|s| {
                s.regions.mirror.hands = false;
                s.regions.nose.values.insert("bridge_hump".into(), 0.7);
                s.regions.hand_r.values.insert("finger_length".into(), 0.5);
            })
            .unwrap();
        let nose = preset_from_spec(&spec, PresetCategory::Nose, Side::Both, "My Nose!", None, None).unwrap();
        assert_eq!(nose.id, "user:my_nose");
        assert_eq!(nose.values["values"]["bridge_hump"], 0.7);
        assert!(nose.values.get("preset").is_none());

        let hand = preset_from_spec(&spec, PresetCategory::Hand, Side::Right, "Long", None, None).unwrap();
        let (applied, _) = apply_preset(&base().edit(|s| s.regions.mirror.hands = false).unwrap().0, &hand, Side::Left).unwrap();
        assert_eq!(applied.spec().regions.hand_l.values["finger_length"], 0.5);

        let body = preset_from_spec(&spec, PresetCategory::FullBody, Side::Both, "Body", None, None).unwrap();
        assert!(body.values.get("format_version").is_none());
        let (applied, _) = apply_preset(&base(), &body, Side::Both).unwrap();
        assert_eq!(applied.spec().regions.nose.values["bridge_hump"], 0.7);
    }

    #[test]
    fn user_presets_must_use_user_namespace() {
        let ok = r#"{ "format_version": 1, "id": "user:x", "name": "X", "category": "nose", "values": {} }"#;
        assert!(load_user_preset(ok).is_ok());
        assert!(load_user_preset(&ok.replace("user:x", "builtin:x")).is_err());
    }

    #[test]
    fn packs_build_and_load_back() {
        let (spec, _) = base().edit(|s| { s.regions.nose.values.insert("length".into(), 0.3); }).unwrap();
        let p1 = preset_from_spec(&spec, PresetCategory::Nose, Side::Both, "Long nose", None, None).unwrap();
        let p2 = preset_from_spec(&spec, PresetCategory::FullBody, Side::Both, "Whole", None, None).unwrap();
        let manifest = PackManifest::from_json(
            r#"{ "format_version": 1, "id": "noses", "name": "Noses", "author": "Me", "version": "1.0.0", "license": "CC0-1.0", "presets": [] }"#,
        )
        .unwrap();
        let (mjson, files) = build_pack(manifest, &[p1, p2]).unwrap();
        let pack = load_pack(&mjson, |path| files.iter().find(|(p, _)| p == path).map(|(_, t)| t.clone())).unwrap();
        assert_eq!(pack.presets.len(), 2);
        assert!(pack.presets.iter().all(|p| p.id.starts_with("noses:")));
        assert!(pack.warnings.is_empty());
    }

    #[test]
    fn pack_skips_foreign_and_broken_presets() {
        let manifest = r#"{ "format_version": 1, "id": "mine", "name": "Mine", "author": "Me", "version": "1", "license": "CC0-1.0",
            "presets": ["a.hyuupreset", "b.hyuupreset", "c.hyuupreset", "missing.hyuupreset"] }"#;
        let pack = load_pack(manifest, |path| match path {
            "a.hyuupreset" => Some(r#"{ "format_version": 1, "id": "mine:a", "name": "A", "category": "nose", "values": {} }"#.into()),
            "b.hyuupreset" => Some(r#"{ "format_version": 1, "id": "builtin:elf", "name": "Fake", "category": "nose", "values": {} }"#.into()),
            "c.hyuupreset" => Some("not json".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(pack.presets.len(), 1);
        assert_eq!(pack.warnings.len(), 3, "{:?}", pack.warnings);
        assert!(load_pack(&manifest.replace("\"mine\"", "\"user\""), |_| None).is_err());
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Sharp Nose #2"), "sharp_nose_2");
        assert_eq!(slug("  ---  "), "preset");
        assert_eq!(slug("Ünïcode Élf"), "n_code_lf");
    }
}
