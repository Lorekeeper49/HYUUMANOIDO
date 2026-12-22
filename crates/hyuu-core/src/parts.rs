//! Parts fitted onto the body: eyes, teeth, tongue, eyebrows, eyelashes and
//! hair meshes. Each part vertex is pinned to the morphed body (see
//! [`crate::assets::Fit`]), so parts follow every shape and the exact height.

use serde::Serialize;

use crate::assets::{AssetPack, Fit, PartAsset, PartKind};
use crate::spec::CharacterSpec;

/// Style ids that are painted into the skin texture instead of being a mesh.
pub mod painted {
    pub const SCALP: &[(&str, &str)] = &[("builtin:buzz", "Buzz cut")];
    /// Beards and moustaches are hair: see [`crate::beard`].
    pub const FACIAL: &[(&str, &str)] = &[("builtin:stubble", "Stubble")];
    pub const BODY: &[(&str, &str)] = &[("builtin:natural", "Natural")];

    pub fn is_painted(id: &str) -> bool {
        SCALP.iter().chain(FACIAL).chain(BODY).any(|(i, _)| *i == id)
    }
}

/// A style the UI can offer for one hair slot.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StyleOption {
    pub id: String,
    pub name: String,
    /// `true` for styles drawn into the skin.
    pub painted: bool,
    pub tags: Vec<String>,
}

/// Every style available for each hair slot (`scalp`, `facial`, `eyebrows`, `eyelashes`, `body`).
pub fn style_options(pack: &AssetPack) -> Vec<(&'static str, Vec<StyleOption>)> {
    let mesh = |kind: PartKind| -> Vec<StyleOption> {
        pack.parts
            .iter()
            .filter(|p| p.kind == kind)
            .map(|p| StyleOption { id: format!("builtin:{}", p.id), name: p.name.clone(), painted: false, tags: p.tags.clone() })
            .collect()
    };
    let paint = |list: &[(&str, &str)]| -> Vec<StyleOption> {
        list.iter().map(|(id, name)| StyleOption { id: id.to_string(), name: name.to_string(), painted: true, tags: vec![] }).collect()
    };
    let mut scalp = mesh(PartKind::Hair);
    scalp.extend(paint(painted::SCALP));
    let mut facial: Vec<StyleOption> =
        crate::beard::STYLES.iter().map(|(id, name)| StyleOption { id: id.to_string(), name: name.to_string(), painted: false, tags: vec![] }).collect();
    facial.extend(paint(painted::FACIAL));
    vec![
        ("scalp", scalp),
        ("facial", facial),
        ("eyebrows", mesh(PartKind::Eyebrows)),
        ("eyelashes", mesh(PartKind::Eyelashes)),
        ("body", paint(painted::BODY)),
    ]
}

fn mesh_style<'a>(pack: &'a AssetPack, kind: PartKind, style: &Option<String>) -> Option<&'a PartAsset> {
    let id = style.as_deref()?.strip_prefix("builtin:")?;
    pack.part(kind, id)
}

/// The parts a character shows, in drawing order (opaque first, then by `z_depth`).
pub fn selected_parts<'a>(pack: &'a AssetPack, spec: &CharacterSpec) -> Vec<&'a PartAsset> {
    let first = |kind| pack.parts.iter().find(|p| p.kind == kind);
    let mut out: Vec<&PartAsset> = [first(PartKind::Eyes), first(PartKind::Teeth), first(PartKind::Tongue)].into_iter().flatten().collect();
    out.extend(mesh_style(pack, PartKind::Eyebrows, &spec.hair.eyebrows.style));
    out.extend(mesh_style(pack, PartKind::Eyelashes, &spec.hair.eyelashes.style));
    out.extend(mesh_style(pack, PartKind::Hair, &spec.hair.scalp.style));
    out.sort_by_key(|p| (p.material.alpha != crate::assets::AlphaMode::Opaque, p.material.z_depth));
    out
}

/// Style ids the character uses that this pack doesn't have (shown as a note).
pub fn missing_styles(pack: &AssetPack, spec: &CharacterSpec) -> Vec<String> {
    let h = &spec.hair;
    let mut out = Vec::new();
    for (style, kind) in [(&h.scalp.style, Some(PartKind::Hair)), (&h.eyebrows.style, Some(PartKind::Eyebrows)), (&h.eyelashes.style, Some(PartKind::Eyelashes)), (&h.facial.style, None), (&h.body.style, None)] {
        let Some(id) = style else { continue };
        let found = painted::is_painted(id) || (std::ptr::eq(style, &h.facial.style) && crate::beard::is_beard(id)) || kind.is_some_and(|k| mesh_style(pack, k, style).is_some());
        if !found {
            out.push(id.clone());
        }
    }
    out
}

/// Face groups of the base mesh to draw for a character. The genital helper
/// geometry is only ever included for adults with privates enabled.
pub fn body_groups(spec: &crate::ValidatedSpec) -> Vec<&'static str> {
    let s = spec.spec();
    let mut groups = vec!["body"];
    if s.privates.enabled && crate::constraints::is_adult(&s.global) {
        groups.push("helper-genital");
    }
    groups
}

/// Places a part's vertices on the evaluated body (`base` = every base-mesh vertex).
pub fn fit_part(part: &PartAsset, base: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let scale: [f32; 3] = std::array::from_fn(|k| {
        let r = part.scale[k];
        (base[r.a as usize][k] - base[r.b as usize][k]).abs() / r.reference
    });
    part.fit
        .iter()
        .map(|f| match *f {
            Fit::Vertex(v) => base[v as usize],
            Fit::Triangle { v, w, offset } => std::array::from_fn(|k| {
                w[0] * base[v[0] as usize][k] + w[1] * base[v[1] as usize][k] + w[2] * base[v[2] as usize][k] + offset[k] * scale[k]
            }),
        })
        .collect()
}

/// Render-vertex positions (3 floats each) of a fitted part.
pub fn render_positions(part: &PartAsset, fitted: &[[f32; 3]], out: &mut [f32]) {
    for (r, &src) in part.render.source_vertex.iter().enumerate() {
        out[r * 3..r * 3 + 3].copy_from_slice(&fitted[src as usize]);
    }
}

/// Smooth render-vertex normals of a fitted part.
pub fn render_normals(part: &PartAsset, fitted: &[[f32; 3]], out: &mut [f32]) {
    let r = &part.render;
    let mut acc = vec![[0f32; 3]; fitted.len()];
    for tri in r.indices.chunks_exact(3) {
        let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| r.source_vertex[i as usize] as usize);
        let (pa, pb, pc) = (fitted[a], fitted[b], fitted[c]);
        let e1 = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let e2 = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
        let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        for v in [a, b, c] {
            for k in 0..3 {
                acc[v][k] += n[k];
            }
        }
    }
    for (ri, &src) in r.source_vertex.iter().enumerate() {
        let n = acc[src as usize];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        out[ri * 3..ri * 3 + 3].copy_from_slice(&[n[0] / len, n[1] / len, n[2] / len]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{AlphaMode, PartMaterial, PartRender, ScaleRef, Tint};

    fn part() -> PartAsset {
        PartAsset {
            id: "x".into(),
            kind: PartKind::Hair,
            name: "X".into(),
            tags: vec![],
            fit: vec![Fit::Vertex(1), Fit::Triangle { v: [0, 1, 2], w: [0.5, 0.5, 0.0], offset: [0.0, 0.1, 0.0] }],
            scale: [ScaleRef { a: 0, b: 1, reference: 1.0 }, ScaleRef { a: 0, b: 2, reference: 1.0 }, ScaleRef { a: 0, b: 1, reference: 1.0 }],
            render: PartRender { source_vertex: vec![0, 1], uvs: vec![[0.0; 2]; 2], indices: vec![] },
            material: PartMaterial {
                texture: None,
                normal_texture: None,
                tint: Tint::Hair,
                tint_mean: 1.0,
                alpha: AlphaMode::Clip,
                double_sided: true,
                roughness: 0.5,
                z_depth: 50,
            },
            hides: vec![],
        }
    }

    #[test]
    fn fitting_follows_the_body_and_scales_offsets() {
        let base = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let f = fit_part(&part(), &base);
        assert_eq!(f[0], [1.0, 0.0, 0.0]);
        assert!((f[1][0] - 0.5).abs() < 1e-6 && (f[1][1] - 0.1).abs() < 1e-6);
        // Body twice as tall: the y offset doubles.
        let tall = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        assert!((fit_part(&part(), &tall)[1][1] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn painted_ids_are_known() {
        assert!(painted::is_painted("builtin:stubble"));
        assert!(!painted::is_painted("builtin:full_beard") && crate::beard::is_beard("builtin:full_beard"));
        assert!(!painted::is_painted("builtin:short02"));
    }
}
