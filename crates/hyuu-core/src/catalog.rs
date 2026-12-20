//! The region catalog: every named shape control a body part has, and the
//! morph targets it drives.
//!
//! Part values in a `.hyuu` file (`regions.nose.values.bridge_hump`) must be
//! keys from this catalog. The UI builds its region panels from it (exported
//! through WASM as JSON), so adding a control here adds a slider.
//!
//! Target names are paths in the asset pack. `{s}` is replaced with `l` or `r`
//! (the character's own left is +X).

use serde::Serialize;

/// How a control maps to targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Targets {
    /// -1..1: negative values drive `{base}-{neg}`, positive `{base}-{pos}`.
    Pair { base: &'static str, neg: &'static str, pos: &'static str },
    /// 0..1: one target.
    Single(&'static str),
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Control {
    pub key: &'static str,
    pub label: &'static str,
    /// Lowest value: -1 for pairs, 0 for single targets.
    pub min: f32,
    #[serde(skip)]
    pub targets: Targets,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ControlGroup {
    pub label: &'static str,
    pub controls: &'static [Control],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sidedness {
    /// One set of values (nose, mouth).
    Center,
    /// One set of values applied to both sides (eyes, ears, cheeks); asymmetry handles differences.
    Paired,
    /// Separate left and right parts in the spec (`arm_l` / `arm_r`), with a mirror toggle.
    LeftRight,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Region {
    /// Spec part name; for [`Sidedness::LeftRight`] the parts are `{key}_l` / `{key}_r`.
    pub key: &'static str,
    pub label: &'static str,
    pub sidedness: Sidedness,
    /// Values are scaled by maturity (0 before 10 years, 1 from 18), like bust size.
    pub matures: bool,
    pub groups: &'static [ControlGroup],
}

impl Region {
    pub fn controls(&self) -> impl Iterator<Item = &Control> {
        self.groups.iter().flat_map(|g| g.controls.iter())
    }

    pub fn control(&self, key: &str) -> Option<&Control> {
        self.controls().find(|c| c.key == key)
    }
}

const fn p(key: &'static str, label: &'static str, base: &'static str, neg: &'static str, pos: &'static str) -> Control {
    Control { key, label, min: -1.0, targets: Targets::Pair { base, neg, pos } }
}

/// The common `decr` / `incr` pair.
const fn di(key: &'static str, label: &'static str, base: &'static str) -> Control {
    p(key, label, base, "decr", "incr")
}

const fn s(key: &'static str, label: &'static str, target: &'static str) -> Control {
    Control { key, label, min: 0.0, targets: Targets::Single(target) }
}

const fn g(label: &'static str, controls: &'static [Control]) -> ControlGroup {
    ControlGroup { label, controls }
}

pub static REGIONS: &[Region] = &[
    Region {
        key: "head",
        label: "Head",
        sidedness: Sidedness::Center,
        matures: false,
        groups: &[
            g("Shape", &[
                s("shape_oval", "Oval", "head/head-oval"),
                s("shape_round", "Round", "head/head-round"),
                s("shape_rectangular", "Rectangular", "head/head-rectangular"),
                s("shape_square", "Square", "head/head-square"),
                s("shape_triangular", "Triangular", "head/head-triangular"),
                s("shape_inverted_triangular", "Inverted triangle", "head/head-invertedtriangular"),
                s("shape_diamond", "Diamond", "head/head-diamond"),
            ]),
            g("Size", &[
                di("width", "Width", "head/head-scale-horiz"),
                di("height", "Height", "head/head-scale-vert"),
                di("depth", "Depth", "head/head-scale-depth"),
                di("back_depth", "Back of head", "head/head-back-scale-depth"),
                di("fat", "Fullness", "head/head-fat"),
                di("age", "Age look", "head/head-age"),
                p("angle", "Tilt", "head/head-angle", "in", "out"),
                p("forward", "Forward / back", "head/head-trans", "backward", "forward"),
            ]),
            g("Forehead and brow", &[
                p("forehead_slope", "Forehead slope", "forehead/forehead-trans", "backward", "forward"),
                di("forehead_height", "Forehead height", "forehead/forehead-scale-vert"),
                di("forehead_bulge", "Forehead bulge", "forehead/forehead-nubian"),
                di("temples", "Temples", "forehead/forehead-temple"),
                p("brow_ridge", "Brow ridge", "eyebrows/eyebrows-trans", "backward", "forward"),
                p("brow_height", "Brow height", "eyebrows/eyebrows-trans", "down", "up"),
                p("brow_angle", "Brow angle", "eyebrows/eyebrows-angle", "down", "up"),
            ]),
        ],
    },
    Region {
        key: "eyes",
        label: "Eyes",
        sidedness: Sidedness::Paired,
        matures: false,
        groups: &[
            g("Placement", &[
                di("size", "Size", "eyes/{s}-eye-scale"),
                p("height", "Height", "eyes/{s}-eye-trans", "down", "up"),
                p("spacing", "Spacing", "eyes/{s}-eye-trans", "in", "out"),
                p("depth_outer", "Outer depth", "eyes/{s}-eye-push1", "in", "out"),
                p("depth_inner", "Inner depth", "eyes/{s}-eye-push2", "in", "out"),
            ]),
            g("Shape", &[
                p("corner_outer", "Outer corner", "eyes/{s}-eye-corner1", "down", "up"),
                p("corner_inner", "Inner corner", "eyes/{s}-eye-corner2", "down", "up"),
                di("lid_inner", "Lid height, inner", "eyes/{s}-eye-height1"),
                di("lid_middle", "Lid height, middle", "eyes/{s}-eye-height2"),
                di("lid_outer", "Lid height, outer", "eyes/{s}-eye-height3"),
                p("epicanthus", "Epicanthic fold", "eyes/{s}-eye-epicanthus", "in", "out"),
                p("fold_shape", "Eyelid fold shape", "eyes/{s}-eye-eyefold", "concave", "convex"),
                p("fold_height", "Eyelid fold height", "eyes/{s}-eye-eyefold", "down", "up"),
                p("fold_angle", "Eyelid fold angle", "eyes/{s}-eye-eyefold-angle", "down", "up"),
            ]),
            g("Under the eye", &[
                di("bags", "Bags", "eyes/{s}-eye-bag"),
                p("bag_depth", "Bag depth", "eyes/{s}-eye-bag", "in", "out"),
                di("bag_height", "Bag height", "eyes/{s}-eye-bag-height"),
            ]),
        ],
    },
    Region {
        key: "ears",
        label: "Ears",
        sidedness: Sidedness::Paired,
        matures: false,
        groups: &[
            g("Shape", &[
                di("size", "Size", "ears/{s}-ear-scale"),
                di("height", "Length", "ears/{s}-ear-scale-vert"),
                di("depth", "Depth", "ears/{s}-ear-scale-depth"),
                p("point", "Pointed", "ears/{s}-ear-shape", "triangle", "pointed"),
                p("round", "Round / square", "ears/{s}-ear-shape", "square", "round"),
                di("lobe", "Lobe", "ears/{s}-ear-lobe"),
                di("wing", "Stick out", "ears/{s}-ear-wing"),
                di("flap", "Flap", "ears/{s}-ear-flap"),
            ]),
            g("Placement", &[
                p("position_height", "Height", "ears/{s}-ear-trans", "down", "up"),
                p("position_forward", "Forward / back", "ears/{s}-ear-trans", "backward", "forward"),
                p("rotation", "Rotation", "ears/{s}-ear-rot", "backward", "forward"),
            ]),
        ],
    },
    Region {
        key: "nose",
        label: "Nose",
        sidedness: Sidedness::Center,
        matures: false,
        groups: &[
            g("Size and placement", &[
                di("length", "Length", "nose/nose-scale-vert"),
                di("width", "Width", "nose/nose-scale-horiz"),
                di("projection", "Projection", "nose/nose-scale-depth"),
                di("volume", "Volume", "nose/nose-volume"),
                p("position_height", "Height", "nose/nose-trans", "down", "up"),
                p("position_depth", "Forward / back", "nose/nose-trans", "backward", "forward"),
            ]),
            g("Bridge", &[
                di("bridge_hump", "Hump", "nose/nose-hump"),
                p("bridge_curve", "Curve", "nose/nose-curve", "concave", "convex"),
                di("greek", "Greek line", "nose/nose-greek"),
                di("width_top", "Width at top", "nose/nose-width1"),
                di("width_middle", "Width at middle", "nose/nose-width2"),
                di("width_bottom", "Width at bottom", "nose/nose-width3"),
                p("compression", "Compression", "nose/nose-compression", "compress", "uncompress"),
            ]),
            g("Tip and nostrils", &[
                p("tip_angle", "Tip up / down", "nose/nose-point", "down", "up"),
                di("tip_width", "Tip width", "nose/nose-point-width"),
                p("base_height", "Base height", "nose/nose-base", "down", "up"),
                di("septum_angle", "Septum angle", "nose/nose-septumangle"),
                di("nostril_width", "Nostril width", "nose/nose-nostrils-width"),
                p("nostril_angle", "Nostril angle", "nose/nose-nostrils-angle", "down", "up"),
                di("nostril_flare", "Nostril flare", "nose/nose-flaring"),
            ]),
        ],
    },
    Region {
        key: "mouth",
        label: "Mouth",
        sidedness: Sidedness::Center,
        matures: false,
        groups: &[
            g("Size and placement", &[
                di("width", "Width", "mouth/mouth-scale-horiz"),
                di("height", "Height", "mouth/mouth-scale-vert"),
                di("depth", "Depth", "mouth/mouth-scale-depth"),
                p("position_height", "Height on face", "mouth/mouth-trans", "down", "up"),
                p("position_depth", "Forward / back", "mouth/mouth-trans", "backward", "forward"),
                p("corners", "Corners up / down", "mouth/mouth-angles", "down", "up"),
            ]),
            g("Lips", &[
                di("upper_lip_volume", "Upper lip volume", "mouth/mouth-upperlip-volume"),
                di("lower_lip_volume", "Lower lip volume", "mouth/mouth-lowerlip-volume"),
                di("upper_lip_height", "Upper lip height", "mouth/mouth-upperlip-height"),
                di("lower_lip_height", "Lower lip height", "mouth/mouth-lowerlip-height"),
                di("upper_lip_width", "Upper lip width", "mouth/mouth-upperlip-width"),
                di("lower_lip_width", "Lower lip width", "mouth/mouth-lowerlip-width"),
                p("upper_lip_middle", "Upper lip centre", "mouth/mouth-upperlip-middle", "down", "up"),
                p("lower_lip_middle", "Lower lip centre", "mouth/mouth-lowerlip-middle", "down", "up"),
                p("upper_lip_edge", "Upper lip edge", "mouth/mouth-upperlip-ext", "down", "up"),
                p("lower_lip_edge", "Lower lip edge", "mouth/mouth-lowerlip-ext", "down", "up"),
                di("cupids_bow", "Cupid's bow", "mouth/mouth-cupidsbow"),
                di("cupids_bow_width", "Cupid's bow width", "mouth/mouth-cupidsbow-width"),
                di("philtrum", "Philtrum", "mouth/mouth-philtrum-volume"),
            ]),
            g("Around the mouth", &[
                p("dimples", "Dimples", "mouth/mouth-dimples", "in", "out"),
                p("laugh_lines", "Laugh lines", "mouth/mouth-laugh-lines", "in", "out"),
            ]),
        ],
    },
    Region {
        key: "jaw",
        label: "Jaw and chin",
        sidedness: Sidedness::Center,
        matures: false,
        groups: &[g("Jaw and chin", &[
            di("width", "Chin width", "chin/chin-width"),
            di("height", "Chin height", "chin/chin-height"),
            di("prominence", "Chin prominence", "chin/chin-prominent"),
            di("jawbone", "Jawbone", "chin/chin-bones"),
            di("jaw_angle", "Jaw angle", "chin/chin-jaw-drop"),
            di("underbite", "Underbite", "chin/chin-prognathism"),
            di("cleft", "Cleft", "chin/chin-cleft"),
            s("triangle", "Pointed chin", "chin/chin-triangle"),
            di("double_chin", "Double chin", "neck/neck-double"),
        ])],
    },
    Region {
        key: "cheeks",
        label: "Cheeks",
        sidedness: Sidedness::Paired,
        matures: false,
        groups: &[g("Cheeks", &[
            di("volume", "Volume", "cheek/{s}-cheek-volume"),
            di("bone_prominence", "Cheekbones", "cheek/{s}-cheek-bones"),
            di("inner", "Inner cheek", "cheek/{s}-cheek-inner"),
            p("height", "Height", "cheek/{s}-cheek-trans", "down", "up"),
        ])],
    },
    Region {
        key: "torso",
        label: "Torso",
        sidedness: Sidedness::Center,
        matures: false,
        groups: &[g("Torso", &[
            di("width", "Width", "torso/torso-scale-horiz"),
            di("depth", "Depth", "torso/torso-scale-depth"),
            di("height", "Height", "torso/torso-scale-vert"),
            di("v_shape", "V-shape", "torso/torso-vshape"),
            di("lats", "Back muscles", "torso/torso-muscle-dorsi"),
            di("pectorals", "Chest muscles", "torso/torso-muscle-pectoral"),
        ])],
    },
    Region {
        key: "chest",
        label: "Chest shape",
        sidedness: Sidedness::Center,
        matures: true,
        groups: &[g("Chest shape", &[
            p("height", "Height", "breast/breast-trans", "down", "up"),
            di("spacing", "Spacing", "breast/breast-dist"),
            di("point", "Projection", "breast/breast-point"),
            p("fullness", "Upper / lower fullness", "breast/breast-volume-vert", "down", "up"),
            di("nipple_size", "Nipple size", "breast/nipple-size"),
            di("nipple_point", "Nipple projection", "breast/nipple-point"),
        ])],
    },
    Region {
        key: "abdomen",
        label: "Abdomen and hips",
        sidedness: Sidedness::Center,
        matures: false,
        groups: &[g("Abdomen and hips", &[
            di("belly", "Belly", "stomach/stomach-pregnant"),
            di("tone", "Tone", "stomach/stomach-tone"),
            p("navel_depth", "Navel depth", "stomach/stomach-navel", "in", "out"),
            p("navel_height", "Navel height", "stomach/stomach-navel", "down", "up"),
            p("waist_height", "Waist height", "hip/hip-waist", "down", "up"),
            di("hip_depth", "Hip depth", "hip/hip-scale-depth"),
            di("hip_height", "Hip height", "hip/hip-scale-vert"),
            di("pelvis_tone", "Pelvis tone", "pelvis/pelvis-tone"),
        ])],
    },
    Region {
        key: "arm",
        label: "Arm",
        sidedness: Sidedness::LeftRight,
        matures: false,
        groups: &[
            g("Upper arm", &[
                di("upper_length", "Length", "armslegs/{s}-upperarm-scale-vert"),
                di("upper_width", "Width", "armslegs/{s}-upperarm-scale-horiz"),
                di("upper_depth", "Depth", "armslegs/{s}-upperarm-scale-depth"),
                di("upper_fat", "Fat", "armslegs/{s}-upperarm-fat"),
                di("upper_muscle", "Muscle", "armslegs/{s}-upperarm-muscle"),
                di("shoulder_muscle", "Shoulder", "armslegs/{s}-upperarm-shoulder-muscle"),
            ]),
            g("Forearm", &[
                di("fore_length", "Length", "armslegs/{s}-lowerarm-scale-vert"),
                di("fore_width", "Width", "armslegs/{s}-lowerarm-scale-horiz"),
                di("fore_depth", "Depth", "armslegs/{s}-lowerarm-scale-depth"),
                di("fore_fat", "Fat", "armslegs/{s}-lowerarm-fat"),
                di("fore_muscle", "Muscle", "armslegs/{s}-lowerarm-muscle"),
            ]),
        ],
    },
    Region {
        key: "hand",
        label: "Hand",
        sidedness: Sidedness::LeftRight,
        matures: false,
        groups: &[g("Hand", &[
            di("size", "Size", "armslegs/{s}-hand-scale"),
            di("finger_length", "Finger length", "armslegs/{s}-hand-fingers-length"),
            di("finger_thickness", "Finger thickness", "armslegs/{s}-hand-fingers-diameter"),
            di("finger_spread", "Finger spacing", "armslegs/{s}-hand-fingers-distance"),
            p("position", "Position", "armslegs/{s}-hand-trans", "in", "out"),
        ])],
    },
    Region {
        key: "leg",
        label: "Leg",
        sidedness: Sidedness::LeftRight,
        matures: false,
        groups: &[
            g("Thigh", &[
                di("upper_length", "Length", "armslegs/{s}-upperleg-scale-vert"),
                di("upper_width", "Width", "armslegs/{s}-upperleg-scale-horiz"),
                di("upper_depth", "Depth", "armslegs/{s}-upperleg-scale-depth"),
                di("upper_fat", "Fat", "armslegs/{s}-upperleg-fat"),
                di("upper_muscle", "Muscle", "armslegs/{s}-upperleg-muscle"),
            ]),
            g("Lower leg", &[
                di("lower_length", "Length", "armslegs/{s}-lowerleg-scale-vert"),
                di("lower_width", "Width", "armslegs/{s}-lowerleg-scale-horiz"),
                di("lower_depth", "Depth", "armslegs/{s}-lowerleg-scale-depth"),
                di("lower_fat", "Fat", "armslegs/{s}-lowerleg-fat"),
                di("lower_muscle", "Calf muscle", "armslegs/{s}-lowerleg-muscle"),
                di("knock_knees", "Knock-knees / bow legs", "armslegs/{s}-leg-valgus"),
            ]),
        ],
    },
    Region {
        key: "foot",
        label: "Foot",
        sidedness: Sidedness::LeftRight,
        matures: false,
        groups: &[g("Foot", &[
            di("size", "Size", "armslegs/{s}-foot-scale"),
            di("length", "Length", "armslegs/{s}-foot-scale-depth"),
            di("width", "Width", "armslegs/{s}-foot-scale-horiz"),
            di("height", "Height", "armslegs/{s}-foot-scale-vert"),
            p("position", "Position", "armslegs/{s}-foot-trans", "in", "out"),
            p("position_forward", "Forward / back", "armslegs/{s}-foot-trans", "backward", "forward"),
        ])],
    },
];

/// Privates controls. Applied only when privates are enabled, which the
/// constraints allow only for adult bodies.
pub static PRIVATES: Region = Region {
    key: "privates",
    label: "Privates",
    sidedness: Sidedness::Center,
    matures: false,
    groups: &[g("Shape", &[
        di("length", "Length", "genitals/penis-length"),
        di("girth", "Girth", "genitals/penis-circ"),
        di("testicles", "Testicles", "genitals/penis-testicles"),
    ])],
};

/// Finds the catalog region for a spec part name (`nose`, `arm_l`, `privates`...).
pub fn region_for_part(part: &str) -> Option<&'static Region> {
    if part == "privates" {
        return Some(&PRIVATES);
    }
    let base = part.strip_suffix("_l").or_else(|| part.strip_suffix("_r")).unwrap_or(part);
    REGIONS.iter().find(|r| r.key == base && ((base == part) != (r.sidedness == Sidedness::LeftRight)))
}

/// The targets and weights for one control value. `side` is `Some("l")` /
/// `Some("r")` for left/right parts, `None` for centre and paired parts.
pub fn control_targets(region: &Region, control: &Control, value: f32, side: Option<&str>) -> Vec<(String, f32)> {
    let sides: &[&str] = match (region.sidedness, side) {
        (Sidedness::LeftRight, Some(s)) => if s == "l" { &["l"] } else { &["r"] },
        (Sidedness::Paired, _) => &["l", "r"],
        _ => &[""],
    };
    let mut out = Vec::new();
    for s in sides {
        let fill = |t: &str| t.replace("{s}", s);
        match control.targets {
            Targets::Pair { base, neg, pos } => {
                if value > 0.0 {
                    out.push((format!("{}-{pos}", fill(base)), value));
                } else if value < 0.0 {
                    out.push((format!("{}-{neg}", fill(base)), -value));
                }
            }
            Targets::Single(t) => {
                // Negative (typed) values push the shape the other way.
                if value != 0.0 {
                    out.push((fill(t), value));
                }
            }
        }
    }
    out
}

/// Every target name the catalog can produce (for checking against an asset pack).
pub fn all_target_names() -> Vec<String> {
    let mut out = Vec::new();
    for region in REGIONS.iter().chain(std::iter::once(&PRIVATES)) {
        for c in region.controls() {
            for side in [Some("l"), Some("r")] {
                for v in [-1.0, 1.0] {
                    out.extend(control_targets(region, c, v, side).into_iter().map(|(n, _)| n));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_are_unique_and_valid_per_region() {
        for r in REGIONS.iter().chain(std::iter::once(&PRIVATES)) {
            let mut seen = HashSet::new();
            for c in r.controls() {
                assert!(seen.insert(c.key), "{}: duplicate key {}", r.key, c.key);
                assert!(c.key.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_'), "{}", c.key);
            }
        }
    }

    #[test]
    fn parts_resolve_to_regions() {
        assert_eq!(region_for_part("nose").unwrap().key, "nose");
        assert_eq!(region_for_part("arm_l").unwrap().key, "arm");
        assert_eq!(region_for_part("foot_r").unwrap().key, "foot");
        assert!(region_for_part("arm").is_none(), "arm must be addressed as arm_l / arm_r");
        assert!(region_for_part("nose_l").is_none());
        assert_eq!(region_for_part("privates").unwrap().key, "privates");
        // Every spec part has a catalog region.
        for (name, _) in crate::spec::Regions::default().parts() {
            assert!(region_for_part(name).is_some(), "{name}");
        }
    }

    #[test]
    fn sides_expand_correctly() {
        let ears = region_for_part("ears").unwrap();
        let t = control_targets(ears, ears.control("size").unwrap(), 0.5, None);
        assert_eq!(t, vec![("ears/l-ear-scale-incr".to_string(), 0.5), ("ears/r-ear-scale-incr".to_string(), 0.5)]);
        let hand = region_for_part("hand_r").unwrap();
        let t = control_targets(hand, hand.control("size").unwrap(), -0.25, Some("r"));
        assert_eq!(t, vec![("armslegs/r-hand-scale-decr".to_string(), 0.25)]);
        let head = region_for_part("head").unwrap();
        // One-way shapes run 0..1 on the slider; a typed negative pushes the shape the other way.
        let t = control_targets(head, head.control("shape_oval").unwrap(), -0.5, None);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].1, -0.5);
    }
}
