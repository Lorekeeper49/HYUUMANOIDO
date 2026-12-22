//! Damaged or hand-edited character, preset and pack files: they may be
//! refused, but must never crash, get round the adult-only rule, or build a
//! body with broken vertices. Repeatable: the "random" changes are seeded.

use hyuu_core::constraints::ADULT_AGE_YEARS;
use hyuu_core::library::{builtin_presets, load_pack};
use hyuu_core::morph::MorphModel;
use hyuu_core::preset::{apply_preset, PackManifest, Preset, Side};
use hyuu_core::spec::{Generator, PrivatesOptions};
use hyuu_core::{CharacterSpec, ValidatedSpec};
use serde_json::{json, Value};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n
    }
}

/// Paths of every value in a document.
fn paths(v: &Value, at: String, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => o.iter().for_each(|(k, v)| paths(v, format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")), out)),
        Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| paths(v, format!("{at}/{i}"), out)),
        _ => {}
    }
    out.push(at);
}

fn damage(doc: &mut Value, rng: &mut Rng) {
    let mut all = Vec::new();
    paths(doc, String::new(), &mut all);
    let path = &all[rng.below(all.len())];
    let v = doc.pointer_mut(path).unwrap();
    // Mostly other numbers for numbers, so many files still load.
    if v.is_number() && rng.below(4) > 0 {
        *v = [json!(0), json!(-1), json!(1), json!(2), json!(-0.5), json!(17.99), json!(18), json!(1e30), json!(1e-30)][rng.below(9)].clone();
        return;
    }
    *v = [json!(null), json!(true), json!(""), json!("builtin:x"), json!("../../x"), json!([]), json!({}), json!([1, 2, 3]), json!(-1e300), json!("é\u{0}🙂")][rng.below(10)].clone();
}

/// What must hold for every character that loads.
fn sound(s: &ValidatedSpec) {
    let g = &s.spec().global;
    assert!(g.age_years >= ADULT_AGE_YEARS || s.spec().privates == PrivatesOptions::default(), "privates on a minor (age {})", g.age_years);
    let total: f64 = g.ancestry.values().map(|&w| w as f64).sum();
    assert!((total - 1.0).abs() < 1e-3, "ancestry adds up to {total}");
    // It loads again, unchanged.
    let text = serde_json::to_string(s.spec()).unwrap();
    let (again, _) = CharacterSpec::from_json(&text).unwrap();
    assert_eq!(again.spec(), s.spec());
}

fn full_character() -> Value {
    let mut c = CharacterSpec::default();
    c.privates.enabled = true;
    let mut s = c.validate().unwrap().0;
    for p in builtin_presets().iter().step_by(5) {
        s = apply_preset(&s, p, Side::Both).unwrap().0;
    }
    serde_json::to_value(s.spec()).unwrap()
}

#[test]
fn damaged_characters_load_soundly_or_not_at_all() {
    let good = full_character();
    let mut rng = Rng(0x5EED);
    let mut loaded = 0;
    for _ in 0..3000 {
        let mut doc = good.clone();
        for _ in 0..1 + rng.below(3) {
            damage(&mut doc, &mut rng);
        }
        if let Ok((s, _)) = CharacterSpec::from_json(&doc.to_string()) {
            sound(&s);
            loaded += 1;
        }
    }
    println!("{loaded} of 3000 loaded");
    assert!(loaded > 200, "only {loaded} of 3000 loaded: the test checks too little");
    let text = good.to_string();
    for n in (0..text.len()).step_by(97).filter(|&n| text.is_char_boundary(n)) {
        assert!(CharacterSpec::from_json(&text[..n]).is_err());
    }
    assert!(CharacterSpec::from_json(&"[".repeat(200_000)).is_err());
}

#[test]
fn huge_ancestry_weights_keep_their_balance() {
    let mut s = CharacterSpec::default();
    let keys: Vec<String> = s.global.ancestry.keys().cloned().collect();
    for k in &keys {
        s.global.ancestry.insert(k.clone(), f32::MAX);
    }
    let (v, _) = s.validate().unwrap();
    for k in &keys {
        assert!((v.spec().global.ancestry[k] - 1.0 / keys.len() as f32).abs() < 1e-4);
    }
}

#[test]
fn damaged_presets_never_break_the_character() {
    let presets: Vec<Value> = builtin_presets().iter().map(|p| serde_json::to_value(p).unwrap()).collect();
    let adult = CharacterSpec::from_json(&full_character().to_string()).unwrap().0;
    let mut rng = Rng(0xF00D);
    let mut applied = 0;
    for i in 0..3000 {
        let mut doc = presets[i % presets.len()].clone();
        damage(&mut doc, &mut rng);
        if rng.below(4) == 0 && doc["values"].is_object() {
            doc["values"]["global"] = json!({ "age_years": 12 });
            doc["values"]["privates"] = json!({ "enabled": true });
        }
        if let Ok((s, _)) = Preset::from_json(&doc.to_string()).and_then(|p| apply_preset(&adult, &p, Side::Both)) {
            sound(&s);
            applied += 1;
        }
    }
    println!("{applied} of 3000 applied");
    assert!(applied > 200, "only {applied} of 3000 applied: the test checks too little");
}

#[test]
fn damaged_packs_are_refused_or_skip_bad_presets() {
    let manifest = json!({ "format_version": 1, "id": "t", "name": "T", "author": "A", "version": "1", "license": "CC0-1.0", "presets": ["presets/a.hyuupreset"] });
    let mut rng = Rng(0xBAD);
    for _ in 0..1000 {
        let mut doc = manifest.clone();
        damage(&mut doc, &mut rng);
        let _ = load_pack(&doc.to_string(), |_| Some("{".into()));
    }
    for bad in ["../a", "/a", "C:\\a", "a/../../b", "a\\..\\b", ""] {
        let mut doc = manifest.clone();
        doc["presets"] = json!([bad]);
        assert!(PackManifest::from_json(&doc.to_string()).is_err(), "{bad}");
    }
}

/// Values far past the sliders are allowed; whatever loads must still build.
#[test]
fn whatever_loads_builds_a_body() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/public/assets/realistic.hyab");
    let model = MorphModel::from_bytes(&std::fs::read(path).expect("asset pack")).unwrap();
    let good = full_character();
    let mut rng = Rng(0xB0D7);
    let mut built = 0;
    while built < 60 {
        let mut doc = good.clone();
        doc["generator"] = serde_json::to_value(if built % 2 == 0 { Generator::Morph } else { Generator::Procedural }).unwrap();
        for _ in 0..12 {
            let before = doc.clone();
            damage(&mut doc, &mut rng);
            if CharacterSpec::from_json(&doc.to_string()).is_err() {
                doc = before;
            }
        }
        let (s, _) = CharacterSpec::from_json(&doc.to_string()).unwrap();
        let body = model.evaluate(&s);
        let bad = body.positions.iter().filter(|p| !p.iter().all(|x| x.is_finite())).count();
        assert!(bad == 0, "{bad} broken vertices in character {built}:\n{doc}");
        built += 1;
    }
}
