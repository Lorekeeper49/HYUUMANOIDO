//! Pictures of posed characters from any side, with what every pixel shows
//! and where the joints are.

use hyuu_core::clothing::GarmentKind;
use hyuu_core::morph::MorphModel;
use hyuu_core::rig::{Skeleton, V3};
use hyuu_core::style::{look, ResolvedLook};
use hyuu_core::surface::{linear_to_srgb, Image};
use hyuu_core::ValidatedSpec;
use hyuu_export::pose::{apply_to_mesh, posed_skeleton};
use hyuu_export::scene::{build_scene_with, ExportOptions, GarmentLookup, Scene, SceneMesh};
use hyuu_export::thumbnail::{draw_with, Lights, Textures, View};
use serde::{Deserialize, Serialize};

use crate::labels::{Part, Slot, KEYPOINTS};
use crate::posing::Pose;

/// A camera looking at the character.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Degrees around the character: 0 = from the front, 90 = its left side is
    /// towards the viewer.
    pub yaw: f32,
    /// Degrees up (+ looks down on it).
    pub pitch: f32,
    /// Degrees the picture is tilted.
    pub roll: f32,
    /// Point it looks at, and how far that is.
    pub target: V3,
    pub distance: f32,
    /// Tangent of half the picture's height.
    pub tan_half: f32,
    /// Framing: a point of the unframed picture (units of half its height, y
    /// up) that lands in the middle, and how much is zoomed in.
    pub center: [f32; 2],
    pub zoom: f32,
}

impl Camera {
    /// Turns a direction into the camera's axes (+Z towards the viewer).
    pub fn turn(&self, p: V3) -> V3 {
        let (s, c) = self.yaw.to_radians().sin_cos();
        let p = [p[0] * c - p[2] * s, p[1], p[0] * s + p[2] * c];
        let (s, c) = self.pitch.to_radians().sin_cos();
        let p = [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c];
        let (s, c) = self.roll.to_radians().sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
    }

    fn unframed(&self, p: V3) -> V3 {
        let q = self.turn(std::array::from_fn(|k| p[k] - self.target[k]));
        let d = self.distance - q[2];
        let k = 1.0 / (d.max(1e-3) * self.tan_half);
        [q[0] * k, q[1] * k, d]
    }

    /// Picture position in units of half its height from the middle (y up),
    /// and the distance.
    pub fn project(&self, p: V3) -> V3 {
        let q = self.unframed(p);
        [(q[0] - self.center[0]) * self.zoom, (q[1] - self.center[1]) * self.zoom, q[2]]
    }

    /// Position in a square picture, 0..1 from its top left corner.
    pub fn place(&self, p: V3) -> [f32; 2] {
        let q = self.project(p);
        [0.5 + q[0] / 2.0, 0.5 - q[1] / 2.0]
    }

    /// Metres one pixel covers at the target.
    fn pixel(&self, height: u32) -> f32 {
        2.0 * self.distance * self.tan_half / (self.zoom * height as f32)
    }

    /// The same camera framed on a box of the current picture: middle (0..1
    /// from the top left) and side length.
    pub fn framed(&self, middle: [f32; 2], side: f32) -> Camera {
        let at = |v: f32, k: usize| self.center[k] + v / self.zoom;
        Camera { center: [at(middle[0] * 2.0 - 1.0, 0), at(1.0 - middle[1] * 2.0, 1)], zoom: self.zoom / side.max(1e-4), ..*self }
    }
}

/// A dressed character that can be posed and drawn repeatedly.
pub struct Figure {
    scene: Scene,
    rest: Vec<SceneMesh>,
    skeleton: Skeleton,
    textures: Textures,
    look: ResolvedLook,
    scale: f32,
    parts: Vec<Part>,
    /// Key points of the current pose, metres.
    pub joints: Vec<V3>,
}

/// A drawn figure.
pub struct Shot {
    /// sRGB with coverage in alpha.
    pub image: Image,
    /// What each pixel shows.
    pub parts: Vec<Part>,
}

impl Figure {
    /// Privates are always left out; clothes are the character's own.
    pub fn new(model: &MorphModel, spec: &ValidatedSpec, texture_size: u32, garments: &GarmentLookup) -> Result<Figure, String> {
        let mut s = spec.spec().clone();
        s.privates = Default::default();
        // Names tell the meshes of garments apart.
        let mut slots = Vec::new();
        for (i, g) in s.clothing.garments.iter_mut().enumerate() {
            g.name = format!("worn{i}");
            slots.push(match (Slot::of(g), g.kind) {
                (Some(slot), _) => slot.part(),
                (None, GarmentKind::Briefs | GarmentKind::Boxers) => Part::Bottom,
                _ => Part::Top,
            });
        }
        let spec = s.validate().map_err(|e| e.to_string())?.0;
        let scene = build_scene_with(model, &spec, &ExportOptions { texture_size, lods: 0, rig: true, blendshapes: false }, garments)?;
        let look = look(spec.spec());
        let textures = Textures::new(&scene, &look);
        let parts = scene
            .meshes
            .iter()
            .map(|m| match m.name.as_str() {
                "Body" | "Eyebrows" | "Eyelashes" | "Teeth" | "Tongue" => Part::Skin,
                "Eyes" => Part::Eyes,
                "Hair" => Part::Hair,
                "Beard" => Part::Beard,
                n => n.strip_prefix("worn").and_then(|i| i.parse::<usize>().ok()).and_then(|i| slots.get(i).copied()).unwrap_or(Part::Fantasy),
            })
            .collect();
        let skeleton = scene.skeleton.clone().ok_or("the base mesh has no skeleton")?;
        let mut f = Figure {
            rest: scene.meshes.clone(),
            skeleton,
            textures,
            look,
            scale: spec.spec().global.height_cm as f32 / 170.0,
            parts,
            joints: Vec::new(),
            scene,
        };
        f.joints = joints(&f.skeleton);
        Ok(f)
    }

    /// The skeleton before posing.
    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    pub fn pose(&mut self, pose: &Pose) {
        let xf = pose.transforms(&self.skeleton);
        self.scene.meshes.clone_from(&self.rest);
        for m in &mut self.scene.meshes {
            apply_to_mesh(m, &xf);
        }
        self.joints = joints(&posed_skeleton(&self.skeleton, &xf));
    }

    pub fn meshes(&self) -> impl Iterator<Item = (Part, &SceneMesh)> {
        self.parts.iter().copied().zip(&self.scene.meshes)
    }

    /// Smallest and largest picture position (units of half its height, y up)
    /// of everything in the parts `which` picks.
    pub fn bounds(&self, cam: &Camera, which: impl Fn(Part) -> bool) -> ([f32; 2], [f32; 2]) {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for (_, m) in self.meshes().filter(|(p, _)| which(*p)) {
            for p in &m.positions {
                let q = cam.project(*p);
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
        }
        (lo, hi)
    }

    pub fn draw(&self, cam: &Camera, width: u32, height: u32, samples: usize, lights: Lights) -> Shot {
        let d = draw_with(&self.scene, &self.textures, &self.look, self.scale, &View {
            width,
            height,
            samples,
            turn: &|p| cam.turn(p),
            project: &|p| cam.project(p),
            min_outline: cam.pixel(height) * 0.6,
            lights,
        });
        let mut rgba = Vec::with_capacity(d.color.len() * 4);
        for p in &d.color {
            let k = 1.0 / p[3].max(1e-4);
            rgba.extend([0, 1, 2].map(|c| (linear_to_srgb((p[c] * k).clamp(0.0, 1.0)) * 255.0).round() as u8));
            rgba.push((p[3].clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        let parts = d.mesh.iter().map(|m| m.map_or(Part::Background, |i| self.parts[i as usize])).collect();
        Shot { image: Image { width, height, rgba }, parts }
    }
}

/// The key points of a skeleton.
pub fn joints(sk: &Skeleton) -> Vec<V3> {
    KEYPOINTS.iter().map(|(_, bone, tail)| sk.index(bone).map_or([0.0; 3], |i| if *tail { sk.bones[i].tail } else { sk.bones[i].head })).collect()
}

/// The square around the head to look at more closely: middle and side
/// length, in picture units (0..1 from the top left).
pub fn head_box(points: &[[f32; 2]]) -> ([f32; 2], f32) {
    use crate::labels::keypoint;
    let at = |n: &str| points[keypoint(n)];
    let (top, chin, neck) = (at("head_top"), at("chin"), at("neck"));
    let far = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    // Seen from above or below the face looks short; the neck and eyes don't.
    let tall = far(top, chin).max(far(top, neck) * 0.85).max(far(at("eye_l"), at("eye_r")) * 2.6);
    let mid = [(top[0] + chin[0]) / 2.0, (top[1] + chin[1]) / 2.0];
    (mid, tall * 1.65)
}
