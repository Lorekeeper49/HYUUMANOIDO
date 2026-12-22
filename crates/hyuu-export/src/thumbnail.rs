//! Small preview pictures of presets, drawn in software (no GPU, no window),
//! so the build tool and the desktop app make exactly the same ones.
//!
//! A preset is shown on a neutral adult. The character is always clothed:
//! presets that don't bring an outfit get a plain sports kit, and privates
//! are never part of a thumbnail.

use hyuu_core::clothing::{Clothing, GarmentKind};
use hyuu_core::morph::MorphModel;
use hyuu_core::preset::{apply_preset, Preset, PresetCategory, Side};
use hyuu_core::style::{look, ResolvedLook};
use hyuu_core::surface::{decode_png_rgba, linear_to_srgb, srgb_to_linear, Image};
use hyuu_core::{CharacterSpec, ValidatedSpec};

use crate::scene::{build_scene_with, Alpha, ExportOptions, GarmentLookup, Scene, SceneMesh};

type V3 = [f32; 3];

/// Samples per pixel along each axis.
const SUPERSAMPLE: usize = 3;
/// Vertical field of view: long, so nothing looks distorted.
const TAN_HALF_FOV: f32 = 0.18;

/// What part of the character a thumbnail shows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shot {
    Whole,
    /// Head and neck.
    Head,
    Eyes,
    Nose,
    Mouth,
    /// Head to waist.
    Bust,
    /// Neck to hips, with the arms.
    Upper,
    Legs,
    Hand,
    Foot,
}

/// Shot, turn to the side in degrees, and size in pixels.
fn framing(category: PresetCategory) -> Option<(Shot, f32, (u32, u32))> {
    use PresetCategory as C;
    const SQUARE: (u32, u32) = (208, 208);
    const TALL: (u32, u32) = (208, 292);
    Some(match category {
        C::Privates | C::Output => return None,
        C::FullBody | C::FantasyRace | C::Outfit => (Shot::Whole, 24.0, TALL),
        C::Global | C::Procedural => (Shot::Whole, 0.0, TALL),
        C::Frame => (Shot::Whole, 40.0, TALL),
        C::FantasyParts => (Shot::Whole, 38.0, TALL),
        C::Head | C::Cheeks => (Shot::Head, 20.0, SQUARE),
        C::Jaw => (Shot::Head, 32.0, SQUARE),
        C::Ears | C::ScalpHair => (Shot::Head, 36.0, SQUARE),
        C::Skin | C::FacialHair => (Shot::Head, 18.0, SQUARE),
        C::Style => (Shot::Bust, 18.0, SQUARE),
        // The other side: that is where the scars and tattoos are.
        C::SkinDetails => (Shot::Head, -34.0, SQUARE),
        C::Eyes | C::Eyebrows | C::Eyelashes => (Shot::Eyes, 0.0, SQUARE),
        C::Nose => (Shot::Nose, 42.0, SQUARE),
        C::Mouth => (Shot::Mouth, 12.0, SQUARE),
        C::Torso | C::Arm => (Shot::Upper, 12.0, SQUARE),
        C::Chest | C::Abdomen => (Shot::Upper, 42.0, SQUARE),
        C::Hand => (Shot::Hand, 20.0, SQUARE),
        C::Leg | C::BodyHair => (Shot::Legs, 12.0, SQUARE),
        C::Foot => (Shot::Foot, 40.0, SQUARE),
    })
}

const KIT: &str = r##"{"garments":[
    {"kind":"briefs"},
    {"kind":"shorts","design":{"length":0.22,"fit":0.12},"fabric":{"color":"#2E3440"}},
    {"kind":"tank_top","design":{"fit":0.2},"fabric":{"color":"#7C8796"}}]}"##;

/// The neutral adult a preset of this category is shown on.
fn neutral(category: PresetCategory) -> CharacterSpec {
    use PresetCategory as C;
    let mut s = CharacterSpec::default();
    s.name = "Thumbnail".into();
    s.clothing = serde_json::from_str(KIT).expect("the sports kit is valid");
    s.hair.eyebrows.style = Some("builtin:eyebrow001".into());
    match category {
        C::Ears | C::Head | C::Cheeks | C::Jaw => s.hair.scalp.style = Some("builtin:buzz".into()),
        C::ScalpHair => {}
        _ => s.hair.scalp.style = Some("builtin:short02".into()),
    }
    // Close to the face, a round collar frames better than straps.
    if matches!(framing(category), Some((Shot::Head | Shot::Bust, ..))) {
        s.clothing = serde_json::from_str(&KIT.replace("\"tank_top\",\"design\":{\"fit\":0.2}", "\"t_shirt\",\"design\":{\"fit\":0.3}")).expect("the kit is valid");
    }
    match category {
        C::FacialHair | C::BodyHair => s.global.sex = 1.0,
        C::Chest => {
            s.global.sex = 0.0;
            s.global.bust_size = 0.6;
        }
        _ => {}
    }
    s
}

/// The dressed character that shows a preset, or `None` for categories
/// without a picture.
pub fn thumbnail_spec(preset: &Preset) -> Result<Option<ValidatedSpec>, String> {
    if framing(preset.category).is_none() {
        return Ok(None);
    }
    let base = neutral(preset.category).validate().map_err(|e| e.to_string())?.0;
    let (shown, _) = apply_preset(&base, preset, Side::Both).map_err(|e| e.to_string())?;
    let mut s = shown.spec().clone();
    s.privates = Default::default();
    dress_decently(&mut s);
    Ok(Some(s.validate().map_err(|e| e.to_string())?.0))
}

/// Adds the missing half of the sports kit to anyone without a top or without
/// trousers, a skirt or the like. Open garments (jackets, coats, robes) don't count.
pub fn dress_decently(s: &mut CharacterSpec) {
    use GarmentKind as K;
    let worn: Vec<GarmentKind> = s.clothing.garments.iter().map(|g| g.kind).collect();
    let any = |kinds: &[GarmentKind]| worn.iter().any(|k| kinds.contains(k));
    // The modelled clothes that ship with the program are full suits.
    let suit = s.clothing.garments.iter().any(|g| g.asset.as_deref().is_some_and(|a| a.starts_with("builtin:") && a.contains("suit")));
    let one_piece = suit || any(&[K::Dress, K::Bodysuit, K::Swimsuit]);
    let top = one_piece || any(&[K::TShirt, K::Shirt, K::TankTop, K::Sweater, K::Hoodie]);
    let bottom = one_piece || any(&[K::Trousers, K::Shorts, K::Leggings, K::Skirt]);
    let kit: Clothing = serde_json::from_str(KIT).expect("the sports kit is valid");
    let missing = kit.garments.into_iter().filter(|g| if g.kind == K::TankTop { !top } else { !bottom && !worn.contains(&g.kind) });
    s.clothing.garments = missing.chain(std::mem::take(&mut s.clothing.garments)).collect();
}

/// Draws a preset's thumbnail; `None` for categories without a picture.
/// `garments` finds the user's own garments.
pub fn preset_thumbnail(model: &MorphModel, preset: &Preset, garments: &GarmentLookup) -> Result<Option<Image>, String> {
    let (Some((shot, yaw, (w, h))), Some(spec)) = (framing(preset.category), thumbnail_spec(preset)?) else { return Ok(None) };
    let texture_size = match shot {
        Shot::Whole => 512,
        Shot::Upper | Shot::Legs | Shot::Hand | Shot::Foot => 1024,
        _ => 2048,
    };
    let scene = build_scene_with(model, &spec, &ExportOptions { texture_size, lods: 0, rig: true, blendshapes: false }, garments)?;
    let look = look(spec.spec());
    Ok(Some(draw(&scene, &look, spec.spec().global.height_cm as f32 / 170.0, shot, yaw, w, h)))
}

pub fn encode_jpeg(img: &Image) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = img.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 84)
        .encode(&rgb, img.width as u16, img.height as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

// ------------------------------------------------------------------ camera

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    a.map(|v| v / l)
}

pub(crate) struct Camera {
    target: V3,
    sin: f32,
    cos: f32,
    /// Half the height of the picture at the target, metres.
    half: f32,
    distance: f32,
}

impl Camera {
    /// Turns the world so the camera looks along -Z.
    fn turn(&self, p: V3) -> V3 {
        [p[0] * self.cos - p[2] * self.sin, p[1], p[0] * self.sin + p[2] * self.cos]
    }
    /// x, y in -1..1 (y up; x in units of half the height), and distance.
    fn project(&self, p: V3) -> V3 {
        let q = self.turn(sub(p, self.target));
        let d = self.distance - q[2];
        [q[0] / (d * TAN_HALF_FOV), q[1] / (d * TAN_HALF_FOV), d]
    }
}

fn camera(scene: &Scene, shot: Shot, yaw: f32, aspect: f32) -> Camera {
    let (sin, cos) = (-yaw.to_radians()).sin_cos();
    let bone = |n: &str| scene.skeleton.as_ref().and_then(|s| s.index(n).map(|i| &s.bones[i]));
    let head = |n: &str| bone(n).map_or([0.0; 3], |b| b.head);
    let tail = |n: &str| bone(n).map_or([0.0; 3], |b| b.tail);
    let mid = |a: V3, b: V3| -> V3 { std::array::from_fn(|k| (a[k] + b[k]) / 2.0) };
    let mut cam = Camera { target: [0.0; 3], sin, cos, half: 1.0, distance: 1.0 };
    let top = |names: &[&str]| scene.meshes.iter().filter(|m| names.contains(&m.name.as_str())).flat_map(|m| &m.positions).map(|p| p[1]).fold(0.0, f32::max);
    // Everything about the face is measured in head heights.
    let eyes = mid(head("eye_l"), head("eye_r"));
    let chin = tail("jaw");
    let face = (eyes[1] - chin[1]).max(0.01);
    match shot {
        Shot::Whole => {
            // Fit everything, parts and clothes included.
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in scene.meshes.iter().flat_map(|m| &m.positions) {
                let q = cam.turn(*p);
                for k in 0..3 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            let c = mid(lo, hi);
            // Undo the turn for the target.
            cam.target = [c[0] * cos + c[2] * sin, c[1], -c[0] * sin + c[2] * cos];
            cam.half = ((hi[1] - lo[1]) / 2.0).max((hi[0] - lo[0]) / 2.0 / aspect) * 1.09;
        }
        Shot::Head => {
            let hi = top(&["Body", "Hair", "AnimalEars"]);
            let lo = chin[1] - face * 0.75;
            let c = head("head");
            cam.half = (hi - lo) / 2.0 * 1.06;
            cam.target = [c[0], (hi + lo) / 2.0, (c[2] + eyes[2]) / 2.0];
        }
        Shot::Bust => {
            let (hi, lo) = (top(&["Body", "Hair", "AnimalEars"]), head("spine_04")[1]);
            cam.half = (hi - lo) / 2.0 * 1.05;
            cam.target = [0.0, (hi + lo) / 2.0, head("head")[2]];
        }
        Shot::Eyes => {
            cam.target = [eyes[0], eyes[1] + face * 0.06, eyes[2]];
            cam.half = (head("eye_l")[0] - head("eye_r")[0]).abs() * 0.95;
        }
        Shot::Nose => {
            cam.target = [eyes[0], eyes[1] - face * 0.32, eyes[2]];
            cam.half = face * 0.62;
        }
        Shot::Mouth => {
            cam.target = [eyes[0], eyes[1] - face * 0.68, eyes[2]];
            cam.half = face * 0.5;
        }
        Shot::Upper => {
            let (hi, lo) = (chin[1], head("pelvis")[1] - face * 1.2);
            cam.target = [0.0, (hi + lo) / 2.0, head("spine_03")[2]];
            cam.half = (hi - lo) / 2.0 * 1.12;
        }
        Shot::Legs => {
            let hi = head("thigh_l")[1] + face * 0.8;
            cam.target = [0.0, hi / 2.0, head("calf_l")[2]];
            cam.half = hi / 2.0 * 1.06;
        }
        Shot::Hand => {
            let (a, b) = (head("hand_l"), tail("middle_03_l"));
            cam.target = mid(a, b);
            cam.half = dot(sub(a, b), sub(a, b)).sqrt() * 0.78;
        }
        Shot::Foot => {
            let (a, b) = (head("foot_l"), tail("ball_l"));
            let m = mid(a, b);
            cam.target = [m[0], a[1] * 0.65, m[2]];
            cam.half = dot(sub(a, b), sub(a, b)).sqrt() * 0.85;
        }
    }
    cam.distance = cam.half / TAN_HALF_FOV;
    cam
}

// ------------------------------------------------------------------ textures

/// A texture with half-size copies, so distant detail doesn't sparkle.
struct Mips {
    levels: Vec<(usize, usize, Vec<[f32; 4]>)>,
}

impl Mips {
    fn new(img: &Image, srgb: bool) -> Mips {
        let lut: Vec<f32> = (0..256).map(|v| if srgb { srgb_to_linear(v as f32 / 255.0) } else { v as f32 / 255.0 }).collect();
        let base = img.rgba.chunks_exact(4).map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize], p[3] as f32 / 255.0]).collect();
        let mut levels: Vec<(usize, usize, Vec<[f32; 4]>)> = vec![(img.width as usize, img.height as usize, base)];
        while let Some((w, h, px)) = levels.last().filter(|l| l.0 > 1 && l.1 > 1) {
            let (nw, nh) = (w / 2, h / 2);
            let next = (0..nw * nh)
                .map(|i| {
                    let (x, y) = (i % nw * 2, i / nw * 2);
                    let four = [px[y * w + x], px[y * w + x + 1], px[(y + 1) * w + x], px[(y + 1) * w + x + 1]];
                    // Colour weighted by alpha, so clear texels don't bleed in.
                    let a: f32 = four.iter().map(|p| p[3]).sum();
                    let c = |k: usize| if a > 0.0 { four.iter().map(|p| p[k] * p[3]).sum::<f32>() / a } else { four.iter().map(|p| p[k]).sum::<f32>() / 4.0 };
                    [c(0), c(1), c(2), a / 4.0]
                })
                .collect();
            levels.push((nw, nh, next));
        }
        Mips { levels }
    }

    /// Bilinear sample; `uv` has v up and repeats.
    fn sample(&self, uv: [f32; 2], level: usize) -> [f32; 4] {
        let (w, h, px) = &self.levels[level.min(self.levels.len() - 1)];
        let x = (uv[0] - uv[0].floor()) * *w as f32 - 0.5;
        let v = 1.0 - uv[1];
        let y = (v - v.floor()) * *h as f32 - 0.5;
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let wrap = |i: f32, n: usize| (i as isize).rem_euclid(n as isize) as usize;
        let (x0, x1, y0, y1) = (wrap(x.floor(), *w), wrap(x.floor() + 1.0, *w), wrap(y.floor(), *h), wrap(y.floor() + 1.0, *h));
        let (a, b, c, d) = (px[y0 * w + x0], px[y0 * w + x1], px[y1 * w + x0], px[y1 * w + x1]);
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}

// ------------------------------------------------------------------ drawing

/// Where the light comes from, seen from the camera (+X right, +Y up, +Z
/// towards the viewer), and how strong it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lights {
    pub key: V3,
    pub key_power: f32,
    pub fill_power: f32,
    pub rim_power: f32,
    pub sky: f32,
}

impl Default for Lights {
    fn default() -> Self {
        Self { key: [-0.5, 0.65, 0.75], key_power: 1.75, fill_power: 0.38, rim_power: 0.45, sky: 0.3 }
    }
}

/// How a scene is looked at.
pub struct View<'a> {
    pub width: u32,
    pub height: u32,
    /// Samples per pixel along each axis.
    pub samples: usize,
    /// World to camera, for directions.
    pub turn: &'a dyn Fn(V3) -> V3,
    /// World point to picture: x and y in units of half the picture's height
    /// from its middle (y up), and the distance from the camera.
    pub project: &'a dyn Fn(V3) -> V3,
    /// Thinnest ink outline, metres.
    pub min_outline: f32,
    pub lights: Lights,
}

/// A drawn scene without a background.
pub struct Drawing {
    pub width: u32,
    pub height: u32,
    /// Linear light, already multiplied with the coverage in the fourth number.
    pub color: Vec<[f32; 4]>,
    /// The mesh seen at the middle of each pixel (index into `scene.meshes`).
    pub mesh: Vec<Option<u16>>,
}

struct Canvas {
    w: usize,
    h: usize,
    color: Vec<[f32; 4]>,
    depth: Vec<f32>,
    mesh: Vec<u16>,
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    /// Writes depth; see-through texels are skipped.
    Solid,
    /// Blends soft hair edges over what is there.
    Soft,
}

/// Calls `f(pixel, barycentric, distance)` for every sample a triangle covers
/// in front of what is drawn (`cull`: -1 = front faces only, 1 = back only).
fn raster(c: &Canvas, p: [V3; 3], cull: i32, mut f: impl FnMut(usize, V3, f32)) {
    let (hw, hh) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
    if p.iter().any(|v| v[2] <= 0.0) {
        return;
    }
    let s = p.map(|v| [hw + v[0] * hh, hh - v[1] * hh]);
    let area = (s[1][0] - s[0][0]) * (s[2][1] - s[0][1]) - (s[1][1] - s[0][1]) * (s[2][0] - s[0][0]);
    // Counter-clockwise is the front; y points down here, so its area is negative.
    if area.abs() < 1e-9 || (cull < 0 && area > 0.0) || (cull > 0 && area < 0.0) {
        return;
    }
    let bound = |k: usize, n: usize| {
        let lo = s.iter().map(|v| v[k]).fold(f32::MAX, f32::min);
        let hi = s.iter().map(|v| v[k]).fold(f32::MIN, f32::max);
        ((lo - 0.5).ceil().max(0.0) as usize, ((hi - 0.5).floor().min(n as f32 - 1.0) + 1.0).max(0.0) as usize)
    };
    let ((x0, x1), (y0, y1)) = (bound(0, c.w), bound(1, c.h));
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let e = |a: [f32; 2], b: [f32; 2]| ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / area;
            let w = [e(s[1], s[2]), e(s[2], s[0]), e(s[0], s[1])];
            if w.iter().any(|v| *v < 0.0) {
                continue;
            }
            // Perspective-correct weights.
            let q: V3 = std::array::from_fn(|k| w[k] / p[k][2]);
            let d = 1.0 / (q[0] + q[1] + q[2]);
            let i = y * c.w + x;
            if d < c.depth[i] {
                f(i, q.map(|v| v * d), d);
            }
        }
    }
}

fn draw(scene: &Scene, look: &ResolvedLook, scale: f32, shot: Shot, yaw: f32, w: u32, h: u32) -> Image {
    let cam = camera(scene, shot, yaw, w as f32 / h as f32);
    let d = draw_view(scene, look, scale, &View {
        width: w,
        height: h,
        samples: SUPERSAMPLE,
        turn: &|p| cam.turn(p),
        project: &|p| cam.project(p),
        // Small pictures need a line at least about a pixel wide.
        min_outline: cam.half * 2.0 / h as f32 * 0.6,
        lights: Lights::default(),
    });
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for (i, p) in d.color.iter().enumerate() {
        let t = (i / w as usize) as f32 / h as f32;
        let back = [0.105 - 0.055 * t, 0.115 - 0.06 * t, 0.135 - 0.068 * t];
        rgba.extend([0, 1, 2].map(|k| (linear_to_srgb((p[k] + back[k] * (1.0 - p[3])).clamp(0.0, 1.0)) * 255.0).round() as u8));
        rgba.push(255);
    }
    Image { width: w, height: h, rgba }
}

/// A scene's textures, ready to draw it any number of times.
pub struct Textures(Vec<[Option<Mips>; 3]>);

impl Textures {
    pub fn new(scene: &Scene, look: &ResolvedLook) -> Textures {
        let texture = |i: Option<usize>, srgb: bool| i.and_then(|i| decode_png_rgba(&scene.images[i].png).ok()).map(|img| Mips::new(&img, srgb));
        // Toon shading only uses the colours.
        let shaded = |i: Option<usize>| if look.toon { None } else { texture(i, false) };
        Textures(scene.materials.iter().map(|m| [texture(m.base_color, true), shaded(m.normal), shaded(m.orm)]).collect())
    }
}

/// Draws a scene from any side. `scale` is the character's size against 170 cm.
pub fn draw_view(scene: &Scene, look: &ResolvedLook, scale: f32, view: &View) -> Drawing {
    draw_with(scene, &Textures::new(scene, look), look, scale, view)
}

/// [`draw_view`] with textures made earlier.
pub fn draw_with(scene: &Scene, textures: &Textures, look: &ResolvedLook, scale: f32, view: &View) -> Drawing {
    let (w, h, samples) = (view.width as usize, view.height as usize, view.samples.max(1));
    let (sw, sh) = (w * samples, h * samples);
    let mut c = Canvas { w: sw, h: sh, color: vec![[0.0; 4]; sw * sh], depth: vec![f32::MAX; sw * sh], mesh: vec![u16::MAX; sw * sh] };
    let soft = |m: &SceneMesh| scene.materials[m.material].alpha == Alpha::Blend;
    let mut order: Vec<(usize, &SceneMesh)> = scene.meshes.iter().enumerate().collect();
    order.sort_by_key(|(_, m)| soft(m));
    for (index, mesh) in order {
        let mat = &scene.materials[mesh.material];
        let [color, normal, orm] = &textures.0[mesh.material];
        let screen: Vec<V3> = mesh.positions.iter().map(|p| (view.project)(*p)).collect();
        let normals: Vec<V3> = mesh.normals.iter().map(|n| (view.turn)(*n)).collect();
        let cull = if mat.double_sided { 0 } else { -1 };

        // Ink outline: the back faces, pushed out along the normals.
        if look.outline_mm > 0.0 && (mat.is_skin || mat.is_cloth) {
            let width = (look.outline_mm / 1000.0 * scale).max(view.min_outline);
            let ink = look.outline_color.map(srgb_to_linear);
            let pushed: Vec<V3> = mesh.positions.iter().zip(&mesh.normals).map(|(p, n)| (view.project)(std::array::from_fn(|k| p[k] + n[k] * width))).collect();
            for t in mesh.indices.chunks_exact(3) {
                let mut hits = Vec::new();
                raster(&c, [0, 1, 2].map(|k| pushed[t[k] as usize]), 1, |i, _, d| hits.push((i, d)));
                for (i, d) in hits {
                    c.color[i] = [ink[0], ink[1], ink[2], 1.0];
                    c.depth[i] = d;
                    c.mesh[i] = index as u16;
                }
            }
        }

        let passes: &[Pass] = if mat.alpha == Alpha::Blend { &[Pass::Solid, Pass::Soft] } else { &[Pass::Solid] };
        for &pass in passes {
            for t in mesh.indices.chunks_exact(3) {
                let ix = [0, 1, 2].map(|k| t[k] as usize);
                let p = ix.map(|i| screen[i]);
                let uv = ix.map(|i| mesh.uvs.get(i).copied().unwrap_or_default());
                let (du1, dv1) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]);
                let (du2, dv2) = (uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
                let uv_area = du1 * dv2 - du2 * dv1;
                let pixels = ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0])).abs() * (sh as f32 / 2.0).powi(2);
                let level = |m: &Mips| {
                    let texels = uv_area.abs() * (m.levels[0].0 * m.levels[0].1) as f32;
                    (0.5 * (texels / pixels.max(1e-6)).max(1.0).log2()).round() as usize
                };
                let (cl, nl, ol) = (color.as_ref().map_or(0, level), normal.as_ref().map_or(0, level), orm.as_ref().map_or(0, level));
                // Texture directions on this triangle, for the normal map.
                let e1 = (view.turn)(sub(mesh.positions[ix[1]], mesh.positions[ix[0]]));
                let e2 = (view.turn)(sub(mesh.positions[ix[2]], mesh.positions[ix[0]]));
                let r = if uv_area.abs() > 1e-14 { 1.0 / uv_area } else { 0.0 };
                let tangent = unit(std::array::from_fn(|k| (e1[k] * dv2 - e2[k] * dv1) * r));

                let mut hits = Vec::new();
                raster(&c, p, cull, |i, b, d| hits.push((i, b, d)));
                for (i, b, d) in hits {
                    let at: [f32; 2] = std::array::from_fn(|k| b[0] * uv[0][k] + b[1] * uv[1][k] + b[2] * uv[2][k]);
                    let tex = color.as_ref().map_or([1.0; 4], |m| m.sample(at, cl));
                    let alpha = if mat.alpha == Alpha::Opaque { 1.0 } else { tex[3] * mat.base_factor[3] };
                    let solid_from = if mat.alpha == Alpha::Blend { 0.9 } else { 0.5 };
                    match pass {
                        Pass::Solid if alpha < solid_from => continue,
                        Pass::Soft if !(0.02..solid_from).contains(&alpha) => continue,
                        _ => {}
                    }
                    let albedo: V3 = std::array::from_fn(|k| tex[k] * mat.base_factor[k]);
                    let mut n = unit(std::array::from_fn(|k| b[0] * normals[ix[0]][k] + b[1] * normals[ix[1]][k] + b[2] * normals[ix[2]][k]));
                    if mat.double_sided && n[2] < 0.0 {
                        n = n.map(|v| -v);
                    }
                    if let (Some(m), true) = (normal, r != 0.0) {
                        let s = m.sample(at, nl);
                        let (x, y, z) = (s[0] * 2.0 - 1.0, s[1] * 2.0 - 1.0, s[2] * 2.0 - 1.0);
                        let k = dot(tangent, n);
                        let tan = unit(std::array::from_fn(|i| tangent[i] - n[i] * k));
                        let bit = cross(n, tan).map(|v| v * uv_area.signum());
                        n = unit(std::array::from_fn(|i| tan[i] * x + bit[i] * y + n[i] * z.max(0.05)));
                    }
                    let (ao, rough, metal) = orm.as_ref().map_or((1.0, mat.roughness, mat.metalness), |m| {
                        let s = m.sample(at, ol);
                        (s[0], s[1], s[2])
                    });
                    let lit = if look.toon { toon(albedo, n, look, &view.lights) } else { realistic(albedo, n, ao, rough, metal, mat.is_skin, &view.lights) };
                    if pass == Pass::Solid {
                        c.color[i] = [lit[0].min(1.0), lit[1].min(1.0), lit[2].min(1.0), 1.0];
                        c.depth[i] = d;
                        c.mesh[i] = index as u16;
                    } else {
                        for k in 0..4 {
                            let to = if k < 3 { lit[k].min(1.0) } else { 1.0 };
                            c.color[i][k] += (to - c.color[i][k]) * alpha;
                        }
                    }
                }
            }
        }
    }

    // Average the samples in linear light.
    let n = (samples * samples) as f32;
    let color = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w * samples, i / w * samples);
            let mut sum = [0.0f32; 4];
            for sy in 0..samples {
                for p in &c.color[(y + sy) * sw + x..][..samples] {
                    for k in 0..4 {
                        sum[k] += p[k];
                    }
                }
            }
            sum.map(|v| v / n)
        })
        .collect();
    let mid = samples / 2;
    let mesh = (0..w * h).map(|i| Some(c.mesh[(i / w * samples + mid) * sw + i % w * samples + mid]).filter(|m| *m != u16::MAX)).collect();
    Drawing { width: view.width, height: view.height, color, mesh }
}

/// Key light from the upper left of the picture, a soft fill from the right and
/// a rim light from behind (camera space: +Z toward the viewer).
fn realistic(albedo: V3, n: V3, ao: f32, rough: f32, metal: f32, skin: bool, lights: &Lights) -> V3 {
    let key = unit(lights.key);
    let fill = unit([0.85, 0.1, 0.5]);
    let rim = unit([0.55, 0.45, -0.7]);
    // Skin lets a little light through around the shadow edge.
    let wrap = if skin { 0.18 } else { 0.0 };
    let k = ((dot(n, key) + wrap) / (1.0 + wrap)).max(0.0) * lights.key_power;
    let f = dot(n, fill).max(0.0) * lights.fill_power;
    let r = dot(n, rim).max(0.0) * lights.rim_power;
    let sky = lights.sky + 0.16 * n[1];
    let spec = |l: V3| {
        let half = unit([l[0], l[1], l[2] + 1.0]);
        let e = 2.0 / (rough * rough).max(0.02).powi(2);
        dot(n, half).max(0.0).powf(e) * (e + 8.0) / 25.0
    };
    let shine = spec(key) * 1.2 + spec(fill) * 0.2;
    // What metal reflects instead of a real room: bright above, dark below.
    let room = 0.45 + 0.55 * (2.0 * n[1] * n[2]).clamp(-0.6, 1.0);
    let out: V3 = std::array::from_fn(|i| {
        let f0 = 0.04 * (1.0 - metal) + albedo[i] * metal;
        let diffuse = albedo[i] * (1.0 - metal) * (k + f + r + sky * ao) * 0.62;
        diffuse + f0 * (shine + metal * room * 1.3) * ao
    });
    // Roll bright spots off softly instead of clipping them.
    out.map(|v| if v > 0.6 { 0.6 + 0.4 * (1.0 - (-(v - 0.6) / 0.4).exp()) } else { v })
}

fn toon(albedo: V3, n: V3, look: &ResolvedLook, lights: &Lights) -> V3 {
    let l = dot(n, unit(lights.key));
    let soft = look.shadow_softness.max(0.02);
    let t = ((l - 0.08) / soft + 0.5).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let k = look.shadow_tone + (1.0 - look.shadow_tone) * t;
    albedo.map(|v| v * k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyuu_core::clothing::GarmentKind as K;

    fn covered(s: &CharacterSpec) -> bool {
        let any = |kinds: &[K]| s.clothing.garments.iter().any(|g| kinds.contains(&g.kind));
        let suit = s.clothing.garments.iter().any(|g| g.asset.as_deref().is_some_and(|a| a.contains("suit")));
        let one = suit || any(&[K::Dress, K::Bodysuit, K::Swimsuit]);
        one || (any(&[K::TShirt, K::Shirt, K::TankTop, K::Sweater, K::Hoodie]) && any(&[K::Trousers, K::Shorts, K::Leggings, K::Skirt]))
    }

    #[test]
    fn everyone_is_dressed_and_without_privates() {
        for p in hyuu_core::library::builtin_presets() {
            if let Some(v) = thumbnail_spec(&p).unwrap() {
                assert!(covered(v.spec()), "{}", p.id);
                assert!(!v.spec().privates.enabled, "{}", p.id);
            }
        }
        // Presets from elsewhere that bring no clothes, hardly any, or ask for privates.
        for (category, values) in [
            ("full_body", r#"{"global":{"age_years":30},"privates":{"enabled":true}}"#),
            ("full_body", r#"{"global":{"age_years":9},"clothing":{"garments":[]}}"#),
            ("outfit", r#"{"garments":[]}"#),
            ("outfit", r#"{"garments":[{"kind":"briefs"},{"kind":"jacket"}]}"#),
            ("outfit", r#"{"garments":[{"kind":"asset","asset":"user:unknown"}]}"#),
        ] {
            let p = Preset::from_json(&format!(r#"{{"format_version":1,"id":"pack:x","name":"X","category":"{category}","values":{values}}}"#)).unwrap();
            let v = thumbnail_spec(&p).unwrap().expect("has a picture");
            assert!(covered(v.spec()) && !v.spec().privates.enabled, "{category} {values}");
        }
    }
}
