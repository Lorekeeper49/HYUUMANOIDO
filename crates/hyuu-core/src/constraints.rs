//! Hard constraints, applied to every character on every load, preset
//! application, randomize, edit and export.
//!
//! They live here, in the core, rather than in the UI, so no path (a hand-edited
//! `.hyuu` file, a downloaded preset pack, the randomizer) can get around them.
//! The rest of the program only accepts a [`ValidatedSpec`], and the only way to
//! make one is [`CharacterSpec::validate`], which always calls [`apply`].

use serde::Serialize;

use crate::spec::{CharacterSpec, GlobalOptions, PrivatesOptions, SpecError};

/// Age, in years, from which a body counts as adult.
pub const ADULT_AGE_YEARS: f32 = 18.0;

/// A spec that passed validation and has every constraint applied.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ValidatedSpec {
    // Private on purpose: there is no way to build or mutate one except through
    // `CharacterSpec::validate` / `ValidatedSpec::edit`.
    spec: CharacterSpec,
}

impl ValidatedSpec {
    pub fn spec(&self) -> &CharacterSpec {
        &self.spec
    }

    pub fn into_inner(self) -> CharacterSpec {
        self.spec
    }

    pub fn is_adult(&self) -> bool {
        is_adult(&self.spec.global)
    }

    /// Changes the spec and validates it again (so constraints are re-applied).
    pub fn edit(&self, f: impl FnOnce(&mut CharacterSpec)) -> Result<(ValidatedSpec, Vec<Adjustment>), SpecError> {
        let mut spec = self.spec.clone();
        f(&mut spec);
        spec.validate()
    }
}

pub fn is_adult(global: &GlobalOptions) -> bool {
    global.age_years >= ADULT_AGE_YEARS
}

/// Something validation changed, so the UI can tell the user why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Adjustment {
    /// Privates were turned off and cleared because the body is under 18.
    PrivatesRemovedForMinor,
    /// Ancestry weights were rescaled to sum to 1 (or reset if all were 0).
    AncestryNormalized,
    /// Right-side part settings were copied from the left because mirroring is on.
    MirroredLeftToRight { part: &'static str },
}

impl Adjustment {
    pub fn message(&self) -> String {
        match self {
            Adjustment::PrivatesRemovedForMinor => format!(
                "Privates are only available for adult bodies (age {ADULT_AGE_YEARS} or older), so they were turned off."
            ),
            Adjustment::AncestryNormalized => "Ancestry weights were rescaled so they add up to 100%.".into(),
            Adjustment::MirroredLeftToRight { part } => format!("Right {part} copied from left (mirroring is on)."),
        }
    }
}

/// Applies every constraint. Called only from [`CharacterSpec::validate`],
/// after range checks have passed.
pub(crate) fn apply(mut spec: CharacterSpec) -> (ValidatedSpec, Vec<Adjustment>) {
    let mut adj = Vec::new();

    // 1. Privates exist only on adult bodies. Clear everything, not just the
    //    flag, so no privates data is carried around on a minor's spec.
    if !is_adult(&spec.global) && spec.privates != PrivatesOptions::default() {
        spec.privates = PrivatesOptions::default();
        adj.push(Adjustment::PrivatesRemovedForMinor);
    }

    // 2. Ancestry weights sum to 1.
    //    (Summed as f64: huge weights would overflow an f32.)
    let total: f64 = spec.global.ancestry.values().map(|&w| w as f64).sum();
    if total <= f32::EPSILON as f64 {
        let defaults = GlobalOptions::default().ancestry;
        if spec.global.ancestry != defaults {
            spec.global.ancestry = defaults;
            adj.push(Adjustment::AncestryNormalized);
        }
    } else if (total - 1.0).abs() > 1e-4 {
        for w in spec.global.ancestry.values_mut() {
            *w = (*w as f64 / total) as f32;
        }
        adj.push(Adjustment::AncestryNormalized);
    }

    // 3. Mirroring copies left to right.
    let r = &mut spec.regions;
    let m = r.mirror.clone();
    for (on, part, left, right) in [
        (m.arms, "arm", &r.arm_l, &mut r.arm_r),
        (m.hands, "hand", &r.hand_l, &mut r.hand_r),
        (m.legs, "leg", &r.leg_l, &mut r.leg_r),
        (m.feet, "foot", &r.foot_l, &mut r.foot_r),
    ] {
        if on && left != right {
            *right = left.clone();
            adj.push(Adjustment::MirroredLeftToRight { part });
        }
    }

    (ValidatedSpec { spec }, adj)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::PartSettings;
    use std::collections::BTreeMap;

    fn with_privates(age: f32) -> CharacterSpec {
        let mut s = CharacterSpec::default();
        s.global.age_years = age;
        s.privates.enabled = true;
        s.privates.kind = Some("builtin:type_a".into());
        s.privates.values.insert("length".into(), 0.5);
        s
    }

    #[test]
    fn privates_are_removed_below_adult_age() {
        for age in [1.0, 10.0, 17.0, 17.99] {
            let (v, adj) = with_privates(age).validate().unwrap();
            assert_eq!(v.spec().privates, PrivatesOptions::default(), "age {age}");
            assert!(adj.contains(&Adjustment::PrivatesRemovedForMinor));
        }
    }

    #[test]
    fn privates_are_kept_for_adults() {
        for age in [18.0, 30.0, 90.0] {
            let (v, adj) = with_privates(age).validate().unwrap();
            assert!(v.spec().privates.enabled, "age {age}");
            assert!(!adj.contains(&Adjustment::PrivatesRemovedForMinor));
        }
    }

    #[test]
    fn hand_edited_file_cannot_enable_privates_for_a_minor() {
        let json = r#"{ "global": { "age_years": 12 }, "privates": { "enabled": true, "kind": "builtin:type_a" } }"#;
        let (v, adj) = CharacterSpec::from_json(json).unwrap();
        assert!(!v.spec().privates.enabled);
        assert_eq!(v.spec().privates.kind, None);
        assert_eq!(adj, vec![Adjustment::PrivatesRemovedForMinor]);
    }

    #[test]
    fn lowering_age_through_an_edit_removes_privates() {
        let (adult, _) = with_privates(30.0).validate().unwrap();
        let (child, adj) = adult.edit(|s| s.global.age_years = 9.0).unwrap();
        assert!(!child.spec().privates.enabled);
        assert!(adj.contains(&Adjustment::PrivatesRemovedForMinor));
        // Raising the age again does not bring them back.
        let (back, _) = child.edit(|s| s.global.age_years = 30.0).unwrap();
        assert!(!back.spec().privates.enabled);
    }

    #[test]
    fn ancestry_is_normalized() {
        let mut s = CharacterSpec::default();
        s.global.ancestry = BTreeMap::from([("african".into(), 2.0), ("asian".into(), 2.0)]);
        let (v, adj) = s.validate().unwrap();
        assert_eq!(v.spec().global.ancestry["african"], 0.5);
        assert!(adj.contains(&Adjustment::AncestryNormalized));

        let mut s = CharacterSpec::default();
        s.global.ancestry = BTreeMap::from([("european".into(), 0.0)]);
        let (v, _) = s.validate().unwrap();
        assert_eq!(v.spec().global.ancestry, GlobalOptions::default().ancestry);
    }

    #[test]
    fn mirroring_copies_left_to_right_only_when_on() {
        let mut s = CharacterSpec::default();
        s.regions.hand_l = PartSettings { preset: Some("builtin:claw".into()), values: BTreeMap::from([("finger_length".into(), 0.4)]) };
        let (v, adj) = s.clone().validate().unwrap();
        assert_eq!(v.spec().regions.hand_r, v.spec().regions.hand_l);
        assert!(adj.contains(&Adjustment::MirroredLeftToRight { part: "hand" }));

        s.regions.mirror.hands = false;
        let (v, _) = s.validate().unwrap();
        assert_eq!(v.spec().regions.hand_r, PartSettings::default());
    }
}
