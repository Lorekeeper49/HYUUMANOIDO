//! The export scene: everything a character file holds, built once and then
//! written by each format writer.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use hyuu_core::assets::{AlphaMode, Fit, PartAsset, PartKind, Tint};
use hyuu_core::dress::{dress, garment_maps};
use hyuu_core::garment::GarmentFile;
use hyuu_core::morph::MorphModel;
use hyuu_core::parts::{body_groups, fit_part, selected_parts};
use hyuu_core::rig::{face_shapes, ue_skeleton, ue_weights, FaceShape, Skeleton};
use hyuu_core::spec::TextureResolution;
use hyuu_core::surface::{decode_png_rgba, encode_png, hair_tint, linear_to_srgb, pack_texture_rgba, srgb_to_linear, stylize_hair, EyeBaker, Image, SkinBaker};
use hyuu_core::ValidatedSpec;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportOptions {
    /// Skin texture size in pixels; 0 = shape only, without any pictures.
    pub texture_size: u32,
    /// Extra lower-detail versions (LOD1..).
    pub lods: u32,
    pub rig: bool,
    pub blendshapes: bool,
}

impl ExportOptions {
    pub fn from_spec(spec: &ValidatedSpec) -> ExportOptions {
        let o = &spec.spec().output;
        ExportOptions {
            texture_size: match o.texture_resolution {
                TextureResolution::K1 => 1024,
                TextureResolution::K2 => 2048,
                TextureResolution::K4 => 4096,
            },
            lods: o.lod_count as u32,
            rig: o.rig,
            blendshapes: o.face_blendshapes,
        }
    }
}

/// Finds the user's own garments by id (the part after `user:`).
pub type GarmentLookup<'a> = dyn Fn(&str) -> Option<Arc<GarmentFile>> + 'a;

/// Up to four (bone, weight) pairs per vertex.
pub type Influences = [(u16, f32); 4];

#[derive(Debug, Clone, PartialEq)]
pub struct Morph {
    pub name: String,
    /// (vertex, offset in metres), vertices ascending.
    pub deltas: Vec<(u32, [f32; 3])>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SceneMesh {
    pub name: String,
    pub material: usize,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// v up (OBJ convention); the glTF writer flips it.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Empty without a rig.
    pub skin: Vec<Influences>,
    pub morphs: Vec<Morph>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alpha {
    Opaque,
    Mask,
    Blend,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SceneMaterial {
    pub name: String,
    pub base_color: Option<usize>,
    /// Linear RGBA multiplier.
    pub base_factor: [f32; 4],
    /// Tangent-space normal map, OpenGL convention.
    pub normal: Option<usize>,
    /// The same normal map with green flipped (DirectX convention, for
    /// Unreal via FBX); an index into [`Scene::extra_images`].
    pub normal_dx: Option<usize>,
    /// Occlusion (R), roughness (G), metalness (B).
    pub orm: Option<usize>,
    pub roughness: f32,
    /// Used when there is no `orm` map (or the format can't read it).
    pub metalness: f32,
    /// Strength of a soft cloth sheen, 0..1.
    pub sheen: f32,
    pub alpha: Alpha,
    pub double_sided: bool,
    /// Skin: gets subsurface scattering where the format supports it.
    pub is_skin: bool,
    /// A garment: outlined in toon styles, like the skin.
    pub is_cloth: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SceneImage {
    /// File stem, unique in the scene (`body_color`).
    pub name: String,
    pub png: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub name: String,
    pub skeleton: Option<Skeleton>,
    pub meshes: Vec<SceneMesh>,
    pub materials: Vec<SceneMaterial>,
    pub images: Vec<SceneImage>,
    /// Images only some formats use (not referenced by glTF materials).
    pub extra_images: Vec<SceneImage>,
    /// Things the user should know (missing garments).
    pub notes: Vec<String>,
    /// The character file, stored in the export so it can be reopened.
    pub spec_json: String,
}

fn top4(acc: &mut Vec<(u16, f32)>) -> Influences {
    acc.retain(|a| a.1 > 0.0);
    acc.sort_by(|a, b| b.1.total_cmp(&a.1));
    acc.truncate(4);
    let total: f32 = acc.iter().map(|a| a.1).sum::<f32>().max(1e-9);
    let mut out = [(0u16, 0f32); 4];
    for (k, a) in acc.iter().enumerate() {
        out[k] = (a.0, a.1 / total);
    }
    out
}

fn part_influences(part: &PartAsset, base: &[Influences]) -> Vec<Influences> {
    part.fit
        .iter()
        .map(|f| {
            let mut acc: Vec<(u16, f32)> = Vec::new();
            // Fitting weights can dip slightly below zero (points just outside
            // their triangle); only positive contributions count.
            let mut add = |inf: &Influences, k: f32| {
                let k = k.max(0.0);
                for &(b, w) in inf {
                    if w <= 0.0 || k <= 0.0 {
                        continue;
                    }
                    match acc.iter_mut().find(|a| a.0 == b) {
                        Some(a) => a.1 += w * k,
                        None => acc.push((b, w * k)),
                    }
                }
            };
            match *f {
                Fit::Vertex(v) => add(&base[v as usize], 1.0),
                Fit::Triangle { v, w, .. } => {
                    for k in 0..3 {
                        add(&base[v[k] as usize], w[k]);
                    }
                }
            }
            top4(&mut acc)
        })
        .collect()
}

fn image(images: &mut Vec<SceneImage>, name: &str, png: Vec<u8>) -> usize {
    images.push(SceneImage { name: name.to_string(), png });
    images.len() - 1
}

/// Colours a grey + alpha hair texture with the hair colour (as the preview does).
fn tinted(img: &Image, tint: [f32; 3]) -> Image {
    let mut out = img.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        for k in 0..3 {
            px[k] = (linear_to_srgb(srgb_to_linear(px[k] as f32 / 255.0) * tint[k]) * 255.0).round() as u8;
        }
    }
    out
}

fn flip_green(img: &Image) -> Image {
    let mut out = img.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        px[1] = 255 - px[1];
    }
    out
}

/// A garment's name as an object name every program accepts.
fn object_name(s: &str) -> String {
    let t: String = s.chars().take(40).map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let t = t.trim_matches('_');
    if t.is_empty() { "Garment".into() } else { t.to_string() }
}

fn slug(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    t.trim_matches('_').to_string()
}

/// [`build_scene_with`] for characters without imported garments.
pub fn build_scene(model: &MorphModel, spec: &ValidatedSpec, opts: &ExportOptions) -> Result<Scene, String> {
    build_scene_with(model, spec, opts, &|_| None)
}

/// Builds the full-detail scene for a character, dressed.
pub fn build_scene_with(model: &MorphModel, spec: &ValidatedSpec, opts: &ExportOptions, garments: &GarmentLookup) -> Result<Scene, String> {
    let pack = model.pack();
    let s = spec.spec();
    let mut e = model.evaluate(spec);
    let dressed = dress(model, s, &e.positions, garments);
    // Shoe soles raise the whole character: body, skeleton and everything on it.
    dressed.lift_body(&mut e.positions);
    let base = &e.positions;

    let mut skeleton = opts.rig.then(|| ue_skeleton(pack, base)).filter(|sk| !sk.bones.is_empty());
    let weights = skeleton.as_ref().map(|sk| ue_weights(pack, sk));
    let shapes: Vec<FaceShape> = if opts.blendshapes { face_shapes(pack, base) } else { Vec::new() };
    // Dense per-shape offsets of base vertices, for fitting parts.
    let dense: Vec<Vec<[f32; 3]>> = shapes
        .iter()
        .map(|sh| {
            let mut d = vec![[0f32; 3]; base.len()];
            for &(v, off) in &sh.deltas {
                d[v as usize] = off;
            }
            d
        })
        .collect();

    let mut meshes = Vec::new();
    let mut materials = Vec::new();
    let mut images = Vec::new();
    let mut extra_images = Vec::new();

    // ---- body
    let r = &pack.render;
    let mut tri_indices: Vec<u32> = Vec::new();
    for g in body_groups(spec) {
        if let Some(ix) = model.group_indices(g) {
            tri_indices.extend_from_slice(ix);
        }
    }
    // Skin under clothes is left out, so it can't poke through when posed.
    let tri_indices = dressed.visible(&tri_indices, &r.source_vertex);
    let mut compact = vec![u32::MAX; r.source_vertex.len()];
    let mut used: Vec<u32> = Vec::new();
    let indices: Vec<u32> = tri_indices
        .iter()
        .map(|&ri| {
            let c = &mut compact[ri as usize];
            if *c == u32::MAX {
                *c = used.len() as u32;
                used.push(ri);
            }
            *c
        })
        .collect();
    let mut all_normals = vec![0f32; r.source_vertex.len() * 3];
    model.render_normals(base, &mut all_normals);
    let src = |ri: u32| r.source_vertex[ri as usize] as usize;
    let body_morphs = shapes
        .iter()
        .zip(&dense)
        .map(|(sh, d)| Morph {
            name: sh.name.clone(),
            deltas: used.iter().enumerate().filter_map(|(i, &ri)| {
                let off = d[src(ri)];
                (off != [0.0; 3]).then_some((i as u32, off))
            }).collect(),
        })
        // Keep all 52 names on the face mesh (face-capture tools look for them),
        // even a shape that only moves another mesh (tongueOut).
        .map(|mut m: Morph| {
            if m.deltas.is_empty() {
                m.deltas.push((0, [0.0; 3]));
            }
            m
        })
        .collect();

    let pictures = opts.texture_size > 0;
    let (mut color, mut normal, mut normal_dx, mut orm) = (None, None, None, None);
    if pictures {
        let baker = SkinBaker::new(pack, opts.texture_size)?;
        let maps = baker.bake_maps(s, true);
        color = Some(image(&mut images, "body_color", encode_png(&maps.color, false)));
        let normal_img = maps.normal.ok_or("no normal map")?;
        normal = Some(image(&mut images, "body_normal", encode_png(&normal_img, false)));
        normal_dx = Some(image(&mut extra_images, "body_normal_dx", encode_png(&flip_green(&normal_img), false)));
        orm = Some(image(&mut images, "body_orm", encode_png(&maps.orm.ok_or("no roughness map")?, false)));
    }
    materials.push(SceneMaterial {
        name: "Skin".into(),
        base_color: color,
        base_factor: [1.0; 4],
        normal,
        normal_dx,
        orm,
        roughness: 1.0,
        metalness: 0.0,
        sheen: 0.0,
        alpha: Alpha::Opaque,
        double_sided: false,
        is_skin: true,
        is_cloth: false,
    });
    meshes.push(SceneMesh {
        name: "Body".into(),
        material: 0,
        positions: used.iter().map(|&ri| base[src(ri)]).collect(),
        normals: used.iter().map(|&ri| std::array::from_fn(|k| all_normals[ri as usize * 3 + k])).collect(),
        uvs: used.iter().map(|&ri| r.uvs[ri as usize]).collect(),
        indices,
        skin: weights.as_ref().map(|w| used.iter().map(|&ri| w[src(ri)]).collect()).unwrap_or_default(),
        morphs: body_morphs,
    });

    // ---- parts
    let eye_baker = if pictures { Some(EyeBaker::new(pack)?) } else { None };
    let look = hyuu_core::style::look(s);
    for part in selected_parts(pack, s) {
        let mut fitted = fit_part(part, base);
        let pr = &part.render;
        let mut normals = vec![0f32; pr.source_vertex.len() * 3];
        hyuu_core::parts::render_normals(part, &fitted, &mut normals);
        let refs: HashSet<u32> = part
            .fit
            .iter()
            .flat_map(|f| match *f {
                Fit::Vertex(v) => vec![v],
                Fit::Triangle { v, .. } => v.to_vec(),
            })
            .collect();
        let mut morphs = Vec::new();
        for (sh, d) in shapes.iter().zip(&dense) {
            if !sh.deltas.iter().any(|(v, _)| refs.contains(v)) {
                continue;
            }
            let moved_base: Vec<[f32; 3]> = base.iter().zip(d).map(|(p, o)| [p[0] + o[0], p[1] + o[1], p[2] + o[2]]).collect();
            let moved = fit_part(part, &moved_base);
            let deltas: Vec<(u32, [f32; 3])> = pr
                .source_vertex
                .iter()
                .enumerate()
                .filter_map(|(i, &v)| {
                    let (a, b) = (fitted[v as usize], moved[v as usize]);
                    let off = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    (off.iter().any(|x| x.abs() > 1e-7)).then_some((i as u32, off))
                })
                .collect();
            if !deltas.is_empty() {
                morphs.push(Morph { name: sh.name.clone(), deltas });
            }
        }
        if part.kind == PartKind::Hair {
            dressed.tuck_hair(&mut fitted);
        }
        let skin = match &weights {
            Some(w) => {
                let per_part_vertex = part_influences(part, w);
                pr.source_vertex.iter().map(|&v| per_part_vertex[v as usize]).collect()
            }
            None => Vec::new(),
        };

        let m = &part.material;
        let stem = slug(&format!("{:?}_{}", part.kind, part.id));
        let base_color = match (m.tint, &m.texture) {
            _ if !pictures => None,
            (Tint::Eye, _) => eye_baker.as_ref().map(|b| image(&mut images, &format!("{stem}_color"), encode_png(&b.bake(s), true))),
            (Tint::Hair, Some(t)) => {
                let tint = hair_tint(s, m.tint_mean, part.kind == PartKind::Eyelashes);
                let strands = stylize_hair(&pack_texture_rgba(pack, t)?, m.tint_mean, look.hair_detail);
                Some(image(&mut images, &format!("{stem}_color"), encode_png(&tinted(&strands, tint), true)))
            }
            (Tint::None, Some(t)) => Some(image(&mut images, &format!("{stem}_color"), pack.texture(t).map(|x| x.png.clone()).unwrap_or_default())),
            _ => None,
        };
        let normal = match &m.normal_texture {
            Some(t) if pictures => Some(image(&mut images, &format!("{stem}_normal"), pack.texture(t).map(|x| x.png.clone()).unwrap_or_default())),
            _ => None,
        };
        let kind = format!("{:?}", part.kind);
        materials.push(SceneMaterial {
            name: if part.name.eq_ignore_ascii_case(&kind) { kind } else { format!("{kind}_{}", part.name.replace(' ', "_")) },
            base_color,
            base_factor: [1.0; 4],
            normal,
            normal_dx: None,
            orm: None,
            roughness: m.roughness,
            metalness: 0.0,
            sheen: 0.0,
            alpha: match m.alpha {
                AlphaMode::Opaque => Alpha::Opaque,
                AlphaMode::Clip => Alpha::Mask,
                AlphaMode::Blend => Alpha::Blend,
            },
            double_sided: m.double_sided,
            is_skin: false,
            is_cloth: false,
        });
        meshes.push(SceneMesh {
            name: format!("{:?}", part.kind),
            material: materials.len() - 1,
            positions: pr.source_vertex.iter().map(|&v| fitted[v as usize]).collect(),
            normals: (0..pr.source_vertex.len()).map(|i| std::array::from_fn(|k| normals[i * 3 + k])).collect(),
            uvs: pr.uvs.clone(),
            indices: pr.indices.clone(),
            skin,
            morphs,
        });
    }

    // ---- fantasy parts and beards: each vertex is skinned like the body
    // vertex it follows and moves with it in face shapes; tails and wings
    // get their own bones.
    let fantasy = hyuu_core::fantasy::build(model, s, base);
    let first_bone = skeleton.as_ref().map(|sk| sk.bones.len());
    if let (Some(sk), Some(first)) = (skeleton.as_mut(), first_bone) {
        use hyuu_core::fantasy::BoneParent;
        for b in &fantasy.bones {
            let parent = match b.parent {
                BoneParent::Body(name) => sk.index(name),
                BoneParent::Part(i) => Some(first + i),
            };
            sk.bones.push(hyuu_core::rig::Bone { name: b.name.clone(), parent, head: b.head, tail: b.tail, rotation: hyuu_core::rig::frame(b.head, b.tail, None) });
        }
    }
    for f in &fantasy.meshes {
        let mut factor = [srgb_to_linear(f.color[0]), srgb_to_linear(f.color[1]), srgb_to_linear(f.color[2]), 1.0];
        let base_color = f.texture.as_ref().filter(|_| pictures).map(|t| {
            let mut img = (*t.image).clone();
            if t.hair {
                img = stylize_hair(&img, t.mean, look.hair_detail);
                // The picture is grey: scale the colour so it comes out right on average.
                let k = 1.0 / srgb_to_linear(t.mean);
                img = tinted(&img, [factor[0] * k, factor[1] * k, factor[2] * k]);
                factor = [1.0; 4];
            }
            image(&mut images, &format!("{}_color", slug(f.name)), encode_png(&img, true))
        });
        materials.push(SceneMaterial {
            name: f.name.to_string(),
            base_color,
            base_factor: factor,
            normal: None,
            normal_dx: None,
            orm: None,
            roughness: f.roughness,
            metalness: 0.0,
            sheen: 0.0,
            alpha: match f.alpha {
                AlphaMode::Opaque => Alpha::Opaque,
                AlphaMode::Clip => Alpha::Mask,
                AlphaMode::Blend => Alpha::Blend,
            },
            double_sided: f.double_sided,
            is_skin: false,
            is_cloth: false,
        });
        let skin = match &weights {
            Some(w) => (0..f.positions.len())
                .map(|i| match (f.bone_weights.get(i), first_bone) {
                    (Some(bw), Some(first)) => top4(&mut bw.iter().map(|&(b, wt)| ((first + b as usize) as u16, wt)).collect()),
                    _ => w[f.attach[i] as usize],
                })
                .collect(),
            None => Vec::new(),
        };
        let morphs = if f.bone_weights.is_empty() {
            shapes
                .iter()
                .zip(&dense)
                .filter_map(|(sh, d)| {
                    let deltas: Vec<(u32, [f32; 3])> =
                        f.attach.iter().enumerate().map(|(i, &v)| (i as u32, d[v as usize])).filter(|(_, o)| o.iter().any(|x| x.abs() > 1e-6)).collect();
                    (!deltas.is_empty()).then(|| Morph { name: sh.name.clone(), deltas })
                })
                .collect()
        } else {
            Vec::new()
        };
        meshes.push(SceneMesh {
            name: f.name.to_string(),
            material: materials.len() - 1,
            positions: f.positions.clone(),
            normals: f.normals.clone(),
            uvs: f.uvs.clone(),
            indices: f.indices.clone(),
            skin,
            morphs,
        });
    }

    // ---- clothes. Mesh names are unique, and never one the writers treat specially.
    let mut taken: HashSet<String> = meshes.iter().map(|m| m.name.to_lowercase()).collect();
    taken.extend(["body", "eyes", "eyebrows", "eyelashes", "teeth", "tongue", "hair", "armature", "outline"].map(String::from));
    // Fabric tiles, so it needs far fewer pixels than the skin.
    let fabric_size = (opts.texture_size / 2).clamp(512, 1024);
    let mut looks: HashMap<String, [Option<usize>; 4]> = HashMap::new();
    for g in &dressed.garments {
        let stem = object_name(&g.name);
        let mut name = stem.clone();
        let mut n = 2;
        while !taken.insert(name.to_lowercase()) {
            name = format!("{stem}_{n}");
            n += 1;
        }
        let l = &g.look;
        let [base_color, normal, normal_dx, orm] = match looks.get(&l.key) {
            Some(maps) => *maps,
            None if !pictures => [None; 4],
            None => {
                let maps = garment_maps(pack, l, fabric_size);
                let file = format!("cloth_{}", slug(&name));
                let dx = maps.normal.as_deref().and_then(|png| decode_png_rgba(png).ok()).map(|img| encode_png(&flip_green(&img), false));
                let slots = [
                    maps.color.map(|p| image(&mut images, &format!("{file}_color"), p)),
                    maps.normal.map(|p| image(&mut images, &format!("{file}_normal"), p)),
                    dx.map(|p| image(&mut extra_images, &format!("{file}_normal_dx"), p)),
                    maps.orm.map(|p| image(&mut images, &format!("{file}_orm"), p)),
                ];
                looks.insert(l.key.clone(), slots);
                slots
            }
        };
        materials.push(SceneMaterial {
            name: format!("Clothing_{name}"),
            base_color,
            base_factor: [srgb_to_linear(l.tint[0]), srgb_to_linear(l.tint[1]), srgb_to_linear(l.tint[2]), 1.0],
            normal,
            normal_dx,
            orm,
            roughness: l.roughness,
            metalness: l.metalness,
            sheen: l.sheen,
            alpha: if l.cutout { Alpha::Mask } else { Alpha::Opaque },
            double_sided: l.double_sided,
            is_skin: false,
            is_cloth: true,
        });
        // Collars and hoods follow the face shapes of the skin they sit on.
        let morphs = shapes
            .iter()
            .zip(&dense)
            .filter_map(|(sh, d)| {
                let deltas: Vec<(u32, [f32; 3])> = g
                    .sources
                    .iter()
                    .enumerate()
                    .filter_map(|(i, src)| {
                        let off: [f32; 3] = std::array::from_fn(|k| src.iter().map(|&(v, w)| d[v as usize][k] * w).sum());
                        off.iter().any(|x| x.abs() > 1e-5).then_some((i as u32, off))
                    })
                    .collect();
                (!deltas.is_empty()).then(|| Morph { name: sh.name.clone(), deltas })
            })
            .collect();
        meshes.push(SceneMesh {
            name,
            material: materials.len() - 1,
            positions: g.positions.clone(),
            normals: g.normals.clone(),
            uvs: g.uvs.clone(),
            indices: g.indices.clone(),
            skin: if weights.is_some() { g.skin.clone() } else { Vec::new() },
            morphs,
        });
    }
    let notes = dressed.missing.iter().map(|id| format!("The garment \"{id}\" wasn't found, so the character was exported without it.")).collect();

    let name = if s.name.trim().is_empty() { "Character".to_string() } else { s.name.trim().to_string() };
    Ok(Scene { name, skeleton, meshes, materials, images, extra_images, notes, spec_json: serde_json::to_string_pretty(s).unwrap_or_default() })
}

/// A lower-detail copy of a scene: each mesh simplified to about `ratio` of
/// its triangles (eyes, teeth and tongue are kept as they are). UV seams and
/// see-through edges are preserved; weights and blendshapes carry over.
pub fn simplified(scene: &Scene, ratio: f32) -> Scene {
    let mut out = scene.clone();
    for m in &mut out.meshes {
        if matches!(m.name.as_str(), "Eyes" | "Teeth" | "Tongue") {
            continue;
        }
        let bytes: Vec<u8> = m.positions.iter().flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes())).collect();
        let Ok(adapter) = meshopt::VertexDataAdapter::new(&bytes, 12, 0) else { continue };
        let target = ((m.indices.len() as f32 * ratio) as usize / 3 * 3).max(3);
        let simplified = meshopt::simplify(&m.indices, &adapter, target, 0.02, meshopt::SimplifyOptions::None, None);
        if simplified.is_empty() {
            continue;
        }
        compact_mesh(m, simplified);
    }
    out
}

/// Replaces a mesh's triangles and drops vertices no longer used.
fn compact_mesh(m: &mut SceneMesh, indices: Vec<u32>) {
    let mut remap = vec![u32::MAX; m.positions.len()];
    let mut keep = Vec::new();
    let indices: Vec<u32> = indices
        .into_iter()
        .map(|i| {
            let r = &mut remap[i as usize];
            if *r == u32::MAX {
                *r = keep.len() as u32;
                keep.push(i as usize);
            }
            *r
        })
        .collect();
    m.positions = keep.iter().map(|&i| m.positions[i]).collect();
    m.normals = keep.iter().map(|&i| m.normals[i]).collect();
    m.uvs = keep.iter().map(|&i| m.uvs[i]).collect();
    if !m.skin.is_empty() {
        m.skin = keep.iter().map(|&i| m.skin[i]).collect();
    }
    for morph in &mut m.morphs {
        morph.deltas = morph.deltas.iter().filter(|(v, _)| remap[*v as usize] != u32::MAX).map(|&(v, d)| (remap[v as usize], d)).collect();
        morph.deltas.sort_by_key(|x| x.0);
        if morph.deltas.is_empty() {
            morph.deltas.push((0, [0.0; 3]));
        }
    }
    m.indices = indices;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacting_keeps_attributes_aligned() {
        let mut m = SceneMesh {
            name: "t".into(),
            material: 0,
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [5.0; 3]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0; 2], [1.0, 0.0], [0.0, 1.0], [0.5; 2]],
            indices: vec![0, 1, 2, 1, 3, 2],
            skin: vec![[(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]; 4],
            morphs: vec![Morph { name: "a".into(), deltas: vec![(3, [1.0; 3]), (2, [0.5; 3])] }],
        };
        compact_mesh(&mut m, vec![2, 3, 1]);
        assert_eq!(m.positions, vec![[0.0, 1.0, 0.0], [5.0; 3], [1.0, 0.0, 0.0]]);
        assert_eq!(m.indices, vec![0, 1, 2]);
        assert_eq!(m.morphs[0].deltas, vec![(0, [0.5; 3]), (1, [1.0; 3])]);
        compact_mesh(&mut m, vec![0, 2, 2]);
        assert_eq!(m.morphs[0].deltas, vec![(0, [0.5; 3])]);
    }
}
