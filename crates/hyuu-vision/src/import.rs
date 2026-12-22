//! From readings to a character. The result goes through the same validation
//! as everything else; on top of that, privates are never turned on here, and
//! are turned off when the figure looks under 18.

use std::sync::Arc;

use hyuu_core::clothing::{Garment, GarmentKind};
use hyuu_core::color::Rgb;
use hyuu_core::constraints::ADULT_AGE_YEARS;
use hyuu_core::garment::GarmentFile;
use hyuu_core::morph::{typical_height_cm, MorphModel};
use hyuu_core::preset::{apply_preset, Side};
use hyuu_core::spec::Generator;
use hyuu_core::surface::{natural_tone, Image};
use hyuu_core::{CharacterSpec, ValidatedSpec};
use hyuu_export::thumbnail::{dress_decently, Lights};
use serde::{Deserialize, Serialize};

use crate::fit::{fit, pose_only, Knob, Placed, What, BODY, PROCEDURAL};
use crate::labels::{choices, set_design, Choice, Part, Slot, NUMBERS};
use crate::picture::Figure;
use crate::reading::{Estimate, Mask, Reading};

/// Which parts of the character the picture may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Style,
    Body,
    Face,
    /// Skin, its details and the eye colour.
    Skin,
    Hair,
    Clothes,
    Fantasy,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "from")]
pub enum Height {
    /// The character's height stays.
    Keep,
    /// Usual for the age and sex that were read.
    #[default]
    Typical,
    /// Something of known length in a picture: its ends, in pixels.
    Reference { view: usize, a: [f32; 2], b: [f32; 2], cm: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub take: Vec<Group>,
    /// Options that stay as they are, by key (see [`NUMBERS`] and [`choices`]).
    pub locked: Vec<String>,
    /// Line the character up with the picture afterwards.
    pub refine: bool,
    /// Let the fit use the procedural generator, for shapes past the morphs.
    pub procedural: bool,
    pub height: Height,
}

impl Default for Options {
    fn default() -> Self {
        use Group::*;
        Options { take: vec![Style, Body, Face, Skin, Hair, Clothes, Fantasy], locked: Vec::new(), refine: true, procedural: false, height: Height::Typical }
    }
}

/// One option as it was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub key: String,
    pub label: String,
    pub group: Group,
    /// The value for people: a number, a name or a colour (`#RRGGBB`).
    pub value: String,
    /// 0 = a guess, 1 = certain.
    pub confidence: f32,
    /// Worth checking by eye.
    pub low: bool,
    /// Whether it was put on the character.
    pub used: bool,
}

pub struct Outcome {
    pub spec: ValidatedSpec,
    pub notes: Vec<String>,
    pub found: Vec<Found>,
    /// Where the character stands in each picture.
    pub placed: Vec<Placed>,
}

type Garments<'a> = dyn Fn(&str) -> Option<Arc<GarmentFile>> + Sync + 'a;

pub fn group_of(key: &str) -> Group {
    match key.split('.').next().unwrap_or("") {
        "style" => Group::Style,
        "skin" | "tone" | "details" | "eyes" => Group::Skin,
        "scalp" | "facial" | "eyebrows" | "hair" => Group::Hair,
        "cloth" | "top" | "over" | "bottom" | "one_piece" | "feet" | "hands" | "hat" => Group::Clothes,
        "horns" | "ears" | "tail" | "crest" | "wings" | "tusks" | "fins" => Group::Fantasy,
        "region" if crate::labels::is_face(key) => Group::Face,
        _ => Group::Body,
    }
}

// ------------------------------------------------------------------ colours

fn light(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// The colour (sRGB, 0..1) a part of the figure is painted in: the middle of
/// its better lit half, away from its edges.
pub fn sample(img: &Image, mask: &Mask, part: Part) -> Option<[f32; 3]> {
    let (w, h, p) = (mask.width, mask.height, part as u8);
    let mut colors = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let solid = mask.parts[i] == p && x > 0 && y > 0 && x + 1 < w && y + 1 < h && [i - 1, i + 1, i - w, i + w].iter().all(|j| mask.parts[*j] == p);
            if !solid {
                continue;
            }
            let at = |v: usize, n: usize, o: f32, s: f32| o + (v as f32 + 0.5) / n as f32 * s;
            let (px, py) = (at(x, w, mask.area.x, mask.area.w), at(y, h, mask.area.y, mask.area.h));
            if px < 0.0 || py < 0.0 || px >= img.width as f32 || py >= img.height as f32 {
                continue;
            }
            let q = &img.rgba[(py as usize * img.width as usize + px as usize) * 4..][..4];
            if q[3] > 200 {
                colors.push([q[0], q[1], q[2]].map(|v| v as f32 / 255.0));
            }
        }
    }
    if colors.len() < 10 {
        return None;
    }
    colors.sort_by(|a, b| light(*a).total_cmp(&light(*b)));
    let lit = &colors[colors.len() * 45 / 100..(colors.len() * 85 / 100).max(colors.len() * 45 / 100 + 1)];
    Some(std::array::from_fn(|k| {
        let mut v: Vec<f32> = lit.iter().map(|c| c[k]).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    }))
}

/// The colour of the irises in a close-up: what is neither the white of the
/// eye nor pupil, lashes or outline. `None` if the eyes are too small to tell.
pub fn iris(img: &Image, mask: &Mask) -> Option<[f32; 3]> {
    let (w, h, eyes) = (mask.width as f32, mask.height as f32, Part::Eyes as u8);
    let mut colors: Vec<[f32; 3]> = Vec::new();
    // Every pixel of the picture, not of the coarse mask.
    let range = |o: f32, s: f32, n: u32| (o.max(0.0) as u32, (o + s).clamp(0.0, n as f32) as u32);
    let ((x0, x1), (y0, y1)) = (range(mask.area.x, mask.area.w, img.width), range(mask.area.y, mask.area.h, img.height));
    for y in y0..y1 {
        for x in x0..x1 {
            let mx = ((x as f32 + 0.5 - mask.area.x) / mask.area.w * w) as usize;
            let my = ((y as f32 + 0.5 - mask.area.y) / mask.area.h * h) as usize;
            // Not at the lids: the mask is coarse and would let skin in.
            let inside = |x: usize, y: usize| x < mask.width && y < mask.height && mask.parts[y * mask.width + x] == eyes;
            if my == 0 || !inside(mx, my) || !inside(mx, my - 1) || !inside(mx, my + 1) {
                continue;
            }
            let q = &img.rgba[((y * img.width + x) * 4) as usize..][..4];
            if q[3] > 200 {
                colors.push([q[0], q[1], q[2]].map(|v| v as f32 / 255.0));
            }
        }
    }
    if colors.len() < 60 {
        return None;
    }
    colors.sort_by(|a, b| light(*a).total_cmp(&light(*b)));
    let white = colors[colors.len() * 95 / 100];
    let strength = |c: [f32; 3]| c.iter().copied().fold(0.0, f32::max) - c.iter().copied().fold(1.0, f32::min);
    // Like the white, only shaded: about the same mix of colours.
    let whitish = |c: [f32; 3]| light(c) > 0.55 * light(white) && (0..3).all(|k| (c[k] / light(c).max(0.01) - white[k] / light(white).max(0.01)).abs() < 0.16);
    let mut left: Vec<[f32; 3]> = colors.iter().copied().filter(|c| !whitish(*c) && light(*c) > 0.12 * light(white)).collect();
    if left.len() < 20 || left.len() * 12 < colors.len() {
        return None;
    }
    // The clearer half of the colours; lashes and shadows are dull.
    left.sort_by(|a, b| strength(*b).total_cmp(&strength(*a)));
    left.truncate((left.len() / 2).max(10));
    Some(std::array::from_fn(|k| {
        let mut v: Vec<f32> = left.iter().map(|c| c[k]).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    }))
}

fn rgb(c: [f32; 3]) -> Rgb {
    Rgb(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
}

/// The natural skin values closest to a colour.
pub fn natural(tone: [f32; 3]) -> (f32, f32) {
    let mut best = (f32::MAX, 0.35, 0.5);
    for m in 0..=100 {
        for h in 0..=20 {
            let (m, h) = (m as f32 / 100.0, h as f32 / 20.0);
            let t = natural_tone(m, h);
            // Redness hardly shows, so the usual amount wins ties.
            let d = (0..3).map(|k| (t[k] - tone[k]).powi(2)).sum::<f32>() + 2e-4 * (h - 0.5).powi(2);
            if d < best.0 {
                best = (d, m, h);
            }
        }
    }
    (best.1, best.2)
}

/// Whether no natural skin looks like this, also in shadow or warm light.
fn is_unnatural(tone: [f32; 3]) -> bool {
    light(tone) > 0.08 && unnatural_by(tone) > 0.12
}

/// How far the mix of colours is from any natural skin's that could be this
/// bright: light only makes a dark skin a little brighter. Drawn natural
/// skins stay under 0.03; the rest up to the limit is room for coloured light.
fn unnatural_by(tone: [f32; 3]) -> f32 {
    let mix = |c: [f32; 3]| c.map(|v| v / c.iter().sum::<f32>().max(0.05));
    let t = mix(tone);
    let skins = (0..=20).flat_map(|m| (0..=4).map(move |h| natural_tone(m as f32 / 20.0, h as f32 / 4.0)));
    skins.filter(|n| light(*n) > 0.75 * light(tone)).map(|n| (0..3).map(|k| (mix(n)[k] - t[k]).abs()).sum::<f32>()).fold(f32::MAX, f32::min)
}

struct Colors<'a> {
    views: &'a [(Image, Reading)],
    numbers: &'a [Estimate],
}

impl Colors<'_> {
    /// Average over the views that show it. The close-up of the head comes first
    /// for what is on the head; of clothes it only shows the collar.
    fn seen(&self, part: Part) -> Option<[f32; 3]> {
        let clothes = matches!(part, Part::Top | Part::Over | Part::Bottom | Part::OnePiece | Part::Feet | Part::Hands);
        let all: Vec<[f32; 3]> = self
            .views
            .iter()
            // Without a reader the outline says nothing about parts.
            .filter(|(_, r)| !r.choices.is_empty())
            .filter_map(|(img, r)| {
                let near = || r.head.as_ref().and_then(|m| sample(img, m, part));
                let whole = || sample(img, &r.mask, part);
                if clothes { whole().or_else(near) } else { near().or_else(whole) }
            })
            .collect();
        (!all.is_empty()).then(|| std::array::from_fn(|k| all.iter().map(|c| c[k]).sum::<f32>() / all.len() as f32))
    }

    /// What the reader thinks the colour is without the light on it.
    fn thought(&self, key: &str) -> Option<[f32; 3]> {
        let at = |c: &str| NUMBERS.iter().position(|n| n.key == format!("{key}.{c}")).and_then(|i| self.numbers.get(i).map(|e| NUMBERS[i].decode(e.value)));
        Some([at("r")?, at("g")?, at("b")?])
    }

    fn both(&self, key: &str, part: Part, seen_share: f32) -> Option<[f32; 3]> {
        match (self.seen(part), self.thought(key)) {
            (Some(a), Some(b)) => Some(std::array::from_fn(|k| a[k] * seen_share + b[k] * (1.0 - seen_share))),
            (a, b) => a.or(b),
        }
    }
}

// ------------------------------------------------------------------ importing

/// Several views of the same figure taken together.
fn merge(views: &[(Image, Reading)]) -> (Vec<Estimate>, Vec<Vec<f32>>) {
    let read: Vec<&Reading> = views.iter().map(|v| &v.1).filter(|r| !r.numbers.is_empty() && !r.choices.is_empty()).collect();
    let Some(first) = read.first() else { return (Vec::new(), Vec::new()) };
    let numbers = (0..first.numbers.len())
        .map(|i| {
            let w: f32 = read.iter().map(|r| r.numbers[i].spread.powi(-2)).sum();
            let value = read.iter().map(|r| r.numbers[i].value * r.numbers[i].spread.powi(-2)).sum::<f32>() / w;
            // Views of one figure share their mistakes, so more of them don't add much certainty.
            let least = read.iter().map(|r| r.numbers[i].spread).fold(f32::MAX, f32::min);
            Estimate { value, spread: w.powf(-0.5).max(0.8 * least) }
        })
        .collect();
    let choices = (0..first.choices.len())
        .map(|c| {
            let p: Vec<f32> = (0..first.choices[c].len()).map(|o| read.iter().map(|r| r.choices[c].get(o).copied().unwrap_or(0.0).max(1e-4).ln()).sum::<f32>()).map(|l| (l / (read.len() as f32).sqrt()).exp()).collect();
            let sum: f32 = p.iter().sum();
            p.iter().map(|v| v / sum).collect()
        })
        .collect();
    (numbers, choices)
}

fn pretty(name: &str) -> String {
    let t = name.rsplit(':').next().unwrap_or(name).trim_start_matches("style_").replace('_', " ");
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Makes the character. `usual`: how far each of [`NUMBERS`] usually is from
/// its average (network units), to judge how much a reading says.
pub fn import(model: &MorphModel, base: &ValidatedSpec, views: &[(Image, Reading)], usual: &[f32], o: &Options, garments: &Garments, progress: &mut dyn FnMut(f32) -> bool) -> Result<Outcome, String> {
    if views.is_empty() {
        return Err("add a picture first".into());
    }
    let all_choices = choices(model.pack());
    for (img, r) in views {
        r.check(img)?;
        if !r.choices.is_empty() && (r.choices.len() != all_choices.len() || r.choices.iter().zip(&all_choices).any(|(a, b)| a.len() != b.options.len() || !a.iter().all(|v| v.is_finite()))) {
            return Err("the picture's choices are damaged".into());
        }
    }
    // Checked before the fit, which takes a while.
    if let Height::Reference { view, a, b, cm } = &o.height {
        if *view >= views.len() {
            return Err("the reference is in a missing picture".into());
        }
        let long = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        if !(long.is_finite() && long >= 3.0 && cm.is_finite() && *cm > 0.0) {
            return Err("mark something of known length in the picture first".into());
        }
    }
    let (numbers, chances) = merge(views);
    let index = |k: &str| NUMBERS.iter().position(|n| n.key == k).expect("a known number");
    let take = |k: &str| o.take.contains(&group_of(k)) && !o.locked.iter().any(|l| l == k);
    let sure = |i: usize| -> f32 { numbers.get(i).map_or(0.0, |e| (1.0 - e.spread / usual.get(i).copied().unwrap_or(0.4).max(1e-3)).clamp(0.0, 1.0)) };
    let mut found: Vec<Found> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let colors = Colors { views, numbers: &numbers };

    // The most likely option and its chance.
    let pick = |key: &str| -> Option<(&str, f32)> {
        let c = all_choices.iter().position(|c| c.key == key)?;
        let (o, p) = chances.get(c)?.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        Some((all_choices[c].options[o].as_str(), *p))
    };
    // The most likely option that isn't "none", and the chance that there is one.
    let present = |c: &Choice| -> Option<(String, f32)> {
        let i = all_choices.iter().position(|x| x.key == c.key)?;
        let p = chances.get(i)?;
        let (o, _) = p.iter().enumerate().skip(1).max_by(|a, b| a.1.total_cmp(b.1))?;
        Some((c.options[o].clone(), 1.0 - p[0]))
    };
    let tell = |found: &mut Vec<Found>, key: &str, label: String, value: String, confidence: f32, low: bool, used: bool| {
        found.push(Found { key: key.into(), label, group: group_of(key), value, confidence: confidence.clamp(0.0, 1.0), low, used });
    };

    let mut v = base.clone();
    // ---- art style
    if let Some((id, p)) = pick("style") {
        let used = take("style") && base.spec().style.preset.as_deref().unwrap_or(crate::labels::STYLES[0]) != id;
        if used {
            let preset = hyuu_core::library::builtin_presets().into_iter().find(|x| x.id == id).ok_or("a built-in style is missing")?;
            v = apply_preset(&v, &preset, Side::Both).map_err(|e| e.to_string())?.0;
        }
        tell(&mut found, "style", "Art style".into(), pretty(id), p, p < 0.5, take("style"));
    }
    let mut s = v.into_inner();

    // ---- numbers of the body, face, skin details and beard
    let read_age = numbers.get(index("global.age_years")).map(|e| NUMBERS[index("global.age_years")].decode(e.value));
    let reshaped = o.take.iter().any(|g| matches!(g, Group::Body | Group::Face)) && !numbers.is_empty();
    if reshaped {
        // Its own look now, not a race's.
        s.global.fantasy_race = None;
    }
    for (i, n) in NUMBERS.iter().enumerate() {
        let Some(e) = numbers.get(i) else { break };
        if ["view.", "tone.", "hair.", "eyes.", "cloth.", "skin."].iter().any(|p| n.key.starts_with(p)) {
            continue;
        }
        let value = n.decode(e.value);
        let confidence = sure(i);
        // Something that can't be told at all is better left alone.
        let used = take(n.key) && confidence > 0.08;
        if n.key.starts_with("facial.") && pick("facial").is_none_or(|(id, _)| id == "none") {
            continue;
        }
        if used {
            let round = if n.key == "global.age_years" { value.round() } else { (value * 100.0).round() / 100.0 };
            n.set(&mut s, round);
            if let Some((part, _)) = n.key.strip_prefix("region.").and_then(|r| r.split_once('.')) {
                for name in [part.to_string(), format!("{part}_l"), format!("{part}_r")] {
                    if let Some(p) = s.regions.part_mut(&name) {
                        p.preset = None;
                    }
                }
            }
        }
        let text = if n.key == "global.age_years" { format!("{value:.0} years") } else { format!("{value:.2}") };
        tell(&mut found, n.key, n.label(), text, confidence, confidence < 0.35, used);
    }

    // ---- skin, eyes
    if let Some((kind, p)) = pick("skin") {
        if let Some(tone) = colors.both("tone", Part::Skin, 0.4) {
            let sk = &mut s.surface.skin;
            let used = take("skin");
            // Unusual colours are taken as they are in the picture: mixing in
            // the reader's guess turns red into brown.
            let seen = colors.seen(Part::Skin);
            let missed = kind != "custom" && seen.is_some_and(is_unnatural);
            let custom = kind == "custom" || missed;
            let (tone, p) = (if custom { seen.unwrap_or(tone) } else { tone }, if missed { 0.7 } else { p });
            if custom {
                if used {
                    sk.custom_color = Some(rgb(tone));
                }
            } else if used {
                let (m, h) = natural(tone);
                let think = |k: &str| NUMBERS[index(k)].decode(numbers[index(k)].value);
                sk.custom_color = None;
                sk.melanin = ((m * 0.5 + think("skin.melanin") * 0.5) * 100.0).round() / 100.0;
                sk.hemoglobin = ((h * 0.3 + think("skin.hemoglobin") * 0.7) * 100.0).round() / 100.0;
            }
            tell(&mut found, "skin", "Skin colour".into(), rgb(tone).to_hex(), p * 0.9, p < 0.6, used);
        }
    }
    // From the picture where the eyes are large enough, else the reader's guess.
    let irises = views.iter().filter(|(_, r)| !r.choices.is_empty()).find_map(|(img, r)| iris(img, r.head.as_ref()?));
    if let Some(c) = irises.or_else(|| colors.thought("eyes")) {
        let confidence = if irises.is_some() { 0.75 } else { ["eyes.r", "eyes.g", "eyes.b"].map(|k| sure(index(k))).iter().sum::<f32>() / 3.0 };
        let used = take("eyes") && confidence > 0.05;
        if used {
            s.surface.eye_color = rgb(c);
            s.surface.eye_color_right = None;
        }
        tell(&mut found, "eyes", "Eye colour".into(), rgb(c).to_hex(), confidence, confidence < 0.35, used);
    }

    // ---- hair
    for (key, label) in [("scalp", "Hairstyle"), ("facial", "Facial hair"), ("eyebrows", "Eyebrows")] {
        let Some((id, p)) = pick(key) else { continue };
        let used = take(key);
        if used {
            let part = match key {
                "scalp" => &mut s.hair.scalp,
                "facial" => &mut s.hair.facial,
                _ => &mut s.hair.eyebrows,
            };
            part.style = (id != "none").then(|| id.to_string());
        }
        tell(&mut found, key, label.into(), pretty(id), p, p < 0.5, used);
    }
    if !chances.is_empty() {
        if let Some(c) = colors.both("hair", Part::Hair, 0.6) {
            let shown = colors.seen(Part::Hair).is_some();
            if take("hair") {
                s.surface.hair_color = rgb(c);
            }
            tell(&mut found, "hair", "Hair colour".into(), rgb(c).to_hex(), if shown { 0.85 } else { 0.3 }, !shown, take("hair"));
        }
    }

    // ---- clothes
    let clothes = o.take.contains(&Group::Clothes) && !chances.is_empty();
    if !chances.is_empty() {
        let mut worn: Vec<(Slot, String, f32)> = Slot::ALL
            .iter()
            .filter_map(|slot| {
                let c = all_choices.iter().find(|c| c.key == slot.key())?;
                present(c).map(|(k, p)| (*slot, k, p))
            })
            .collect();
        let chance = |w: &[(Slot, String, f32)], s: Slot| w.iter().find(|x| x.0 == s).map_or(0.0, |x| x.2);
        // Either a dress or the like, or a top and a bottom.
        let one = chance(&worn, Slot::OnePiece) > 0.5 && chance(&worn, Slot::OnePiece) >= (chance(&worn, Slot::Top) + chance(&worn, Slot::Bottom)) / 2.0;
        worn.retain(|(slot, _, p)| *p > 0.5 && if one { !matches!(slot, Slot::Top | Slot::Bottom) } else { *slot != Slot::OnePiece });
        let mut garments = vec![Garment::designed(GarmentKind::Briefs)];
        for (slot, kind, p) in &worn {
            let Ok(kind) = serde_json::from_value::<GarmentKind>(serde_json::Value::String(kind.clone())) else { continue };
            let keep = o.locked.iter().any(|l| l == slot.key());
            if !keep {
                let mut g = Garment::designed(kind);
                for (i, n) in NUMBERS.iter().enumerate() {
                    let Some(key) = n.key.strip_prefix("cloth.").and_then(|r| r.strip_prefix(slot.key())).and_then(|r| r.strip_prefix('.')) else { continue };
                    if kind.settings().contains(&key) && sure(i) > 0.15 {
                        set_design(&mut g.design, key, n.decode(numbers[i].value).clamp(0.0, 1.0));
                    }
                }
                g.fabric.color = colors.seen(slot.part()).map(rgb);
                garments.push(g);
            }
            tell(&mut found, slot.key(), pretty(slot.key()), kind.label().into(), *p, *p < 0.7, clothes && !keep);
        }
        if clothes {
            // Locked places keep what the character already wears there.
            let kept = s.clothing.garments.iter().filter(|g| Slot::of(g).is_some_and(|sl| o.locked.iter().any(|l| l == sl.key()))).cloned();
            garments.extend(kept);
            s.clothing.garments = garments;
        }
    }

    // ---- fantasy parts
    let parts: Vec<(String, String, f32)> = all_choices
        .iter()
        .filter(|c| group_of(&c.key) == Group::Fantasy)
        .filter_map(|c| present(c).map(|(k, p)| (c.key.clone(), k, p)))
        .collect();
    let there = parts.iter().filter(|p| p.2 > 0.5).count();
    for (key, kind, p) in parts {
        let on = p > 0.5;
        let used = take(&key);
        if used {
            let mut doc = serde_json::to_value(&s.fantasy).map_err(|e| e.to_string())?;
            let same = doc[&key].get("style").and_then(|v| v.as_str()) == Some(&kind);
            if !on {
                doc[&key] = serde_json::Value::Null;
            } else if !same {
                let mut part = serde_json::Map::new();
                if !matches!(key.as_str(), "tusks" | "fins") {
                    part.insert("style".into(), kind.clone().into());
                }
                // With only one kind of part, its colour is easy to see.
                if let (1, Some(c)) = (there, colors.seen(Part::Fantasy)) {
                    part.insert("color".into(), rgb(c).to_hex().into());
                }
                doc[&key] = part.into();
            }
            s.fantasy = serde_json::from_value(doc).map_err(|e| e.to_string())?;
        }
        if on {
            tell(&mut found, &key, pretty(&key), pretty(&kind), p, p < 0.7, used);
        }
    }

    // ---- height, before fitting: it changes proportions a little
    let measured = matches!(o.height, Height::Reference { .. });
    if o.height == Height::Typical && !numbers.is_empty() {
        s.global.height_cm = (typical_height_cm(s.global.age_years, s.global.sex) as f64).round();
    }

    // ---- who may have what
    let looks_young = read_age.is_some_and(|a| a < ADULT_AGE_YEARS);
    s.privates = base.spec().privates.clone();
    if looks_young && s.privates != Default::default() {
        s.privates = Default::default();
        notes.push("The figure looks under 18, so privates are off.".into());
    }
    if clothes || looks_young {
        dress_decently(&mut s);
    }
    let mut spec = s.validate().map_err(|e| e.to_string())?.0;

    // ---- lining it up
    let readings: Vec<Reading> = views.iter().map(|v| v.1.clone()).collect();
    let body = o.take.contains(&Group::Body);
    if o.refine && body {
        let by_hand = numbers.is_empty();
        let mut knobs = Vec::new();
        for key in BODY {
            let i = index(key);
            let n = &NUMBERS[i];
            if o.locked.iter().any(|l| l == key) || (key.starts_with("cloth.") && (!clothes || by_hand)) {
                continue;
            }
            let Some(now) = n.get(spec.spec()) else { continue };
            let half = (n.hi - n.lo) / 2.0;
            let spread = match numbers.get(i) {
                Some(e) => (e.spread * half * 0.8).clamp(0.05 * half, 0.45 * half),
                None => 0.3 * half,
            };
            knobs.push(Knob { what: What::Number(i), start: Estimate { value: now, spread } });
        }
        if o.procedural {
            let now = spec.spec().procedural.values();
            spec = spec.edit(|s| s.generator = Generator::Procedural).map_err(|e| e.to_string())?.0;
            for name in PROCEDURAL {
                let value = now.iter().find(|v| v.0 == *name).map_or(0.0, |v| v.1);
                knobs.push(Knob { what: What::Procedural(name), start: Estimate { value, spread: 0.45 } });
            }
        }
        let rounds = 12 + knobs.len() / 2 + if o.procedural { 12 } else { 0 };
        let fitted = fit(model, &spec, &readings, &knobs, rounds, garments, progress)?;
        for (k, value) in knobs.iter().zip(&fitted.values) {
            let What::Number(i) = k.what else { continue };
            let n = &NUMBERS[i];
            if n.key.starts_with("cloth.") {
                continue;
            }
            let text = n.get(fitted.spec.spec()).map_or(format!("{value:.2}"), |v| format!("{v:.2}"));
            match found.iter_mut().find(|f| f.key == n.key) {
                Some(f) => (f.value, f.used) = (text, true),
                None => tell(&mut found, n.key, n.label(), text, 0.5, false, true),
            }
        }
        spec = fitted.spec;
    }
    let mut placed = pose_only(model, &spec, &readings, &|id| garments(id))?;
    if let (true, Height::Reference { view, a, b, cm }) = (measured, &o.height) {
        let (r, p) = (&readings[*view], &placed[*view]);
        let long = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        // Pixels one metre of the model covers.
        let c = &p.camera;
        let per_metre = c.zoom / (c.distance * c.tan_half) * r.mask.area.h / 2.0;
        let height = spec.spec().global.height_cm * cm / (long / per_metre * 100.0) as f64;
        spec = spec.edit(|s| s.global.height_cm = ((height * 10.0).round() / 10.0).clamp(10.0, 2000.0)).map_err(|e| e.to_string())?.0;
        placed = pose_only(model, &spec, &readings, &|id| garments(id))?;
        notes.push(format!("Height measured from the picture: {:.0} cm.", spec.spec().global.height_cm));
    }
    let doubtful = found.iter().filter(|f| f.low && f.used).count();
    if doubtful > 0 {
        notes.push(format!("{doubtful} values are hard to tell from the picture; they are marked in the list."));
    }
    Ok(Outcome { spec, notes, found, placed })
}

/// Draws the character as it stands in a picture, on a clear background, at
/// most `most` pixels wide or high. Always dressed.
pub fn overlay(model: &MorphModel, spec: &ValidatedSpec, placed: &Placed, reading: &Reading, img: (u32, u32), most: u32, garments: &GarmentsRef) -> Result<Image, String> {
    let shown = spec
        .edit(|s| {
            s.privates = Default::default();
            dress_decently(s);
        })
        .map_err(|e| e.to_string())?
        .0;
    let mut figure = Figure::new(model, &shown, 1024, garments)?;
    figure.pose(&placed.pose);
    let (w, h) = (img.0 as f32, img.1 as f32);
    let a = reading.mask.area;
    // The mask's square is what the camera frames; look at the whole picture instead.
    let cam = placed.camera.framed([(w / 2.0 - a.x) / a.w, (h / 2.0 - a.y) / a.h], h / a.h);
    let k = (most as f32 / w.max(h)).min(1.0);
    let size = |v: f32| ((v * k).round() as u32).max(1);
    Ok(figure.draw(&cam, size(w), size(h), 2, Lights::default()).image)
}

type GarmentsRef<'a> = dyn Fn(&str) -> Option<Arc<GarmentFile>> + 'a;

/// Whether an outcome respects the rules (checked again by the app and tests).
pub fn is_safe(base: &CharacterSpec, o: &Outcome) -> bool {
    let p = &o.spec.spec().privates;
    !p.enabled || (base.privates.enabled && o.spec.is_adult())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_impossible_skin_is_unnatural() {
        for m in 0..=10 {
            for light in [[0.6, 0.6, 0.6], [1.0, 1.0, 1.0], [1.0, 0.95, 0.88]] {
                let n = natural_tone(m as f32 / 10.0, 0.5);
                let seen = [0, 1, 2].map(|k| n[k] * light[k]);
                assert!(!is_unnatural(seen), "{m} {light:?} {}", unnatural_by(seen));
            }
        }
        for c in [[0.62, 0.23, 0.2], [0.8, 0.2, 0.15], [0.3, 0.45, 0.8], [0.35, 0.65, 0.3], [0.6, 0.35, 0.75]] {
            println!("{c:?} {:.3}", unnatural_by(c));
            assert!(is_unnatural(c), "{c:?} {}", unnatural_by(c));
        }
    }
}
