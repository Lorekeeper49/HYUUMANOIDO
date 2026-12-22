//! Rules every built-in preset follows.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use hyuu_core::library::{builtin_presets, thumbnail_name, BUILTIN_PRESETS};
use hyuu_core::preset::{apply_preset, Preset, PresetCategory, Side};
use hyuu_core::{CharacterSpec, ValidatedSpec};

/// Fewest presets each category ships with.
fn minimum(c: PresetCategory) -> usize {
    use PresetCategory::*;
    match c {
        FullBody => 30,
        Skin | Outfit => 20,
        FantasyRace => 15,
        ScalpHair => 14,
        FantasyParts => 10,
        Eyes | Nose => 10,
        Head | Mouth | Jaw => 8,
        Frame | Global | Ears | Cheeks | SkinDetails | Style | Eyebrows | FacialHair | Torso | Abdomen | Arm | Leg | Procedural => 6,
        Chest | Hand | Foot | BodyHair | Output => 5,
        Eyelashes | Privates => 4,
    }
}

fn character(edit: impl FnOnce(&mut CharacterSpec)) -> ValidatedSpec {
    let mut s = CharacterSpec::default();
    edit(&mut s);
    s.validate().expect("valid character").0
}

/// Very different characters presets get applied to; the last is a minor.
fn characters() -> Vec<ValidatedSpec> {
    let preset = |id: &str| builtin_presets().into_iter().find(|p| p.id == id).unwrap_or_else(|| panic!("no {id}"));
    vec![
        character(|s| s.output.lod_count = 1),
        apply_preset(&character(|_| {}), &preset("builtin:heavy_woman"), Side::Both).unwrap().0,
        apply_preset(&character(|s| s.global.sex = 1.0), &preset("builtin:troll"), Side::Both).unwrap().0,
        apply_preset(&character(|_| {}), &preset("builtin:child_boy"), Side::Both).unwrap().0,
    ]
}

/// Presets that mean "nothing special": they change a character that has
/// something there, not the default one.
fn is_neutral(p: &Preset) -> bool {
    ["average", "off", "clean", "none", "bald", "natural", "proportions_realistic", "realistic"].iter().any(|n| p.id.ends_with(n))
}

#[test]
fn every_file_loads_and_sits_in_its_category_folder() {
    let mut ids = HashSet::new();
    for (path, text) in BUILTIN_PRESETS {
        let p = Preset::from_json(text).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(path.split_once('/').unwrap().0, p.category.key(), "{path} is in the wrong folder");
        assert!(ids.insert(p.id.clone()), "{path}: the id {} is used twice", p.id);
        assert_eq!(p.namespace(), "builtin", "{path}");
    }
}

#[test]
fn every_category_is_stocked() {
    let mut count: HashMap<PresetCategory, usize> = HashMap::new();
    for p in builtin_presets() {
        *count.entry(p.category).or_default() += 1;
    }
    for c in PresetCategory::ALL {
        let n = count.get(&c).copied().unwrap_or(0);
        assert!(n >= minimum(c), "{}: {n} presets, wanted {}", c.key(), minimum(c));
    }
}

#[test]
fn every_preset_is_described_and_tagged() {
    let mut names = HashSet::new();
    for p in builtin_presets() {
        assert!(p.description.as_deref().is_some_and(|d| d.trim().len() > 8), "{} has no description", p.id);
        assert!(!p.tags.is_empty(), "{} has no tags", p.id);
        assert!(p.tags.iter().all(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')), "{}: {:?}", p.id, p.tags);
        assert!(names.insert((p.category, p.name.to_lowercase())), "{}: two presets in this category are called {:?}", p.id, p.name);
    }
}

#[test]
fn every_preset_applies_cleanly_and_does_something() {
    let characters = characters();
    for p in builtin_presets() {
        let mut changed = false;
        for (i, c) in characters.iter().enumerate() {
            let minor = !c.is_adult();
            if p.category == PresetCategory::Privates && minor {
                let (out, _) = match apply_preset(c, &p, Side::Both) {
                    Ok(done) => done,
                    Err(_) => continue,
                };
                assert!(!out.spec().privates.enabled, "{} on a minor", p.id);
                continue;
            }
            let (out, adjusted) = apply_preset(c, &p, Side::Both).unwrap_or_else(|e| panic!("{} on character {i}: {e}", p.id));
            assert!(adjusted.is_empty(), "{} on character {i} had to be corrected: {adjusted:?}", p.id);
            changed |= out.spec() != c.spec();
            if p.category != PresetCategory::Privates {
                assert_eq!(out.spec().privates.enabled, p.category != PresetCategory::FullBody && c.spec().privates.enabled, "{} touches privates", p.id);
            }
        }
        assert!(changed || is_neutral(&p), "{} changes nothing", p.id);
    }
}

/// A look applied over another one replaces it: what is left doesn't depend
/// on what was there before.
#[test]
fn presets_of_a_category_replace_each_other() {
    use PresetCategory::*;
    let base = character(|_| {});
    let all = builtin_presets();
    for c in [Global, Frame, Head, Eyes, Ears, Nose, Mouth, Jaw, Cheeks, Torso, Chest, Abdomen, Arm, Hand, Leg, Foot, Skin, SkinDetails, ScalpHair, FacialHair, Eyebrows, Eyelashes, BodyHair, Style, Procedural, FantasyParts, Outfit, Output, FantasyRace] {
        let of: Vec<&Preset> = all.iter().filter(|p| p.category == c).collect();
        let last = of[of.len() - 1];
        let direct = apply_preset(&base, last, Side::Both).unwrap().0;
        for p in &of {
            let first = apply_preset(&base, p, Side::Both).unwrap().0;
            let then = apply_preset(&first, last, Side::Both).unwrap().0;
            assert!(then.spec() == direct.spec(), "{} is still there after {}", p.id, last.id);
        }
    }
}

#[test]
fn whole_characters_come_dressed() {
    for p in builtin_presets().iter().filter(|p| p.category == PresetCategory::FullBody) {
        let (out, _) = apply_preset(&character(|_| {}), p, Side::Both).unwrap();
        assert!(!out.spec().clothing.garments.is_empty(), "{} has no clothes", p.id);
    }
}

/// Every preset with a picture has one, and there are none left over.
/// Redraw them with: cargo run --release -p render-thumbnails
#[test]
fn every_preset_has_its_thumbnail() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/public/thumbnails");
    let mut files: HashSet<String> = std::fs::read_dir(&dir).expect("app/public/thumbnails exists").flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    for p in builtin_presets() {
        let name = thumbnail_name(&p.id);
        let wanted = !matches!(p.category, PresetCategory::Privates | PresetCategory::Output);
        assert_eq!(files.remove(&name), wanted, "{name} (run render-thumbnails)");
    }
    assert!(files.is_empty(), "pictures without a preset: {files:?}");
}
