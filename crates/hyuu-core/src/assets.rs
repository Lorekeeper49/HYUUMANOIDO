//! The asset pack (`.hyab`): base mesh, render mesh, vertex groups and morph
//! targets in one compact binary file, produced by `tools/import-makehuman`.
//!
//! Layout: `b"HYUA"`, `u32` LE format version, `u32` LE length of the next
//! part, a deflate stream holding the postcard-encoded [`AssetPack`] (without
//! textures), then the postcard-encoded textures. Textures are PNG files
//! already, so they are stored as they are rather than compressed again.
//! Each morph target is kept as its own small encoded blob and decoded only
//! when first used (see [`crate::morph::MorphModel`]), so loading stays fast
//! and memory low.
//!
//! Coordinates are metres, Y up, +Z forward.

use serde::{Deserialize, Serialize};

pub const PACK_MAGIC: &[u8; 4] = b"HYUA";
pub const PACK_VERSION: u32 = 4;

/// Size of one stored delta unit, in metres (0.1 mm). MakeHuman targets are
/// written with three decimals in decimetres, so this is lossless for them.
pub const DELTA_UNIT_M: f32 = 1e-4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetPack {
    /// Where the assets came from and under what licence.
    pub provenance: String,
    /// Every base-mesh vertex (body and helpers), in metres.
    pub positions: Vec<[f32; 3]>,
    pub render: RenderMesh,
    /// Named sets of base-mesh vertices (`body`, `helper-tongue`, `joint-l-elbow`...).
    pub vertex_groups: Vec<VertexGroup>,
    pub targets: Vec<TargetBlob>,
    /// Meshes fitted onto the body: eyes, teeth, tongue, eyebrows, eyelashes, hair, clothes.
    pub parts: Vec<PartAsset>,
    /// Data for the skin compositor.
    pub skin: SkinAssets,
    /// Data for the eye texture.
    pub eye: EyeAssets,
    /// MakeHuman's default skeleton, its skin weights and the face pose units.
    pub rig: RigAssets,
    /// PNG images, referred to by name from parts, skin and eye data.
    #[serde(skip)]
    pub textures: Vec<Texture>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PartKind {
    Eyes,
    Eyebrows,
    Eyelashes,
    Teeth,
    Tongue,
    Hair,
    /// Garments (MakeHuman's CC0 clothes): see [`crate::clothing`].
    Clothing,
}

/// A mesh that follows the body: every vertex is pinned to the body by
/// [`Fit`], so it moves with every morph (MakeHuman's `.mhclo` scheme).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartAsset {
    /// Unique within its kind, for example `short02`.
    pub id: String,
    pub kind: PartKind,
    pub name: String,
    pub tags: Vec<String>,
    /// One entry per part vertex.
    pub fit: Vec<Fit>,
    /// How offsets scale with the body, per axis x, y, z.
    pub scale: [ScaleRef; 3],
    pub render: PartRender,
    pub material: PartMaterial,
    /// Base-mesh vertices hidden under this part (clothes), sorted.
    pub hides: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Fit {
    /// Sits exactly on one base vertex.
    Vertex(u32),
    /// Weighted point of a base triangle plus an offset (metres, scaled per axis).
    Triangle { v: [u32; 3], w: [f32; 3], offset: [f32; 3] },
}

/// Offsets along one axis scale by `|p[a] - p[b]| / reference` on that axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScaleRef {
    pub a: u32,
    pub b: u32,
    /// Metres.
    pub reference: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartRender {
    /// For each render vertex, the part vertex it shows.
    pub source_vertex: Vec<u32>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartMaterial {
    pub texture: Option<String>,
    pub normal_texture: Option<String>,
    pub tint: Tint,
    /// For tinted textures: the average brightness of the opaque pixels, so
    /// the tinted part comes out at the chosen colour on average.
    pub tint_mean: f32,
    pub alpha: AlphaMode,
    pub double_sided: bool,
    pub roughness: f32,
    /// Drawing order for overlapping see-through parts (lower first).
    pub z_depth: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tint {
    None,
    /// Greyscale texture multiplied by the hair colour.
    Hair,
    /// The eye texture is built by the compositor.
    Eye,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlphaMode {
    Opaque,
    /// Cut out where alpha is below one half (hair strands).
    Clip,
    Blend,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SkinAssets {
    /// Detail maps in body UV space: RGB, 128 = unchanged, each channel a
    /// multiplier of 0..2 on the skin tone. Blended by sex and age.
    pub detail: Vec<SkinDetail>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinDetail {
    /// 0 female .. 1 male.
    pub sex: f32,
    pub age_years: f32,
    pub texture: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EyeAssets {
    /// RGB(A) eye texture with the irises in grey.
    pub texture: String,
    /// Greyscale: how much of each pixel is iris.
    pub iris_mask: String,
    /// Iris discs in UV space (v up): centre, radius, and which eye (`true` = character's left).
    pub irises: Vec<IrisDisc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct IrisDisc {
    pub center: [f32; 2],
    pub radius: f32,
    pub left: bool,
}

/// MakeHuman's default skeleton (163 bones, with face, fingers and toes).
/// Joints are not stored as points: each one is the mean of some base-mesh
/// vertices, so the skeleton follows every morph.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RigAssets {
    /// Base-mesh vertices whose mean is the joint.
    pub joints: Vec<Vec<u32>>,
    /// Parents come before their children.
    pub bones: Vec<RigBone>,
    /// Per base-mesh vertex: (bone, weight), summing to 1. Empty where unweighted.
    pub weights: Vec<Vec<(u16, f32)>>,
    /// Face expressions as rotations of face bones (MakeHuman's face pose units).
    pub face_units: Vec<FaceUnit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigBone {
    /// MakeHuman's name, for example `upperarm01.L`.
    pub name: String,
    pub parent: Option<u16>,
    /// Joint indices.
    pub head: u32,
    pub tail: u32,
    /// Three joints spanning the plane that sets the bone's roll.
    pub plane: Option<[u32; 3]>,
}

/// One face pose unit, for example `LeftBrowDown`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceUnit {
    pub name: String,
    /// (bone, rotation quaternion x, y, z, w). Each rotation turns the bone
    /// about its head, in a frame aligned with the world axes (BVH style), so
    /// a bone's world rotation is its parents' rotations times its own.
    pub rotations: Vec<(u16, [f32; 4])>,
}

/// A PNG image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    pub name: String,
    pub png: Vec<u8>,
}

/// The mesh as the GPU draws it: base vertices split where UVs differ.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderMesh {
    /// For each render vertex, the base-mesh vertex it shows.
    pub source_vertex: Vec<u32>,
    pub uvs: Vec<[f32; 2]>,
    /// Triangles, indexing render vertices, ordered so each face group is contiguous.
    pub indices: Vec<u32>,
    pub face_groups: Vec<FaceGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceGroup {
    pub name: String,
    /// Range into `RenderMesh::indices`.
    pub start: u32,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VertexGroup {
    pub name: String,
    /// Sorted, unique base-mesh vertex indices.
    pub vertices: Vec<u32>,
}

/// One morph target, still encoded. Decode with [`decode_target`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetBlob {
    /// Path-like name, for example `macrodetails/african-female-young`.
    pub name: String,
    pub data: Vec<u8>,
}

/// A decoded morph target: sparse per-vertex offsets in metres.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SparseTarget {
    pub indices: Vec<u32>,
    pub deltas: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AssetError {
    #[error("not a HYUUMANOIDO asset pack")]
    BadMagic,
    #[error("asset pack format {found} is not supported (this version reads {supported}); re-run the asset importer")]
    Version { found: u32, supported: u32 },
    #[error("asset pack is damaged: {0}")]
    Corrupt(String),
}

impl AssetPack {
    pub fn to_bytes(&self) -> Vec<u8> {
        let raw = postcard::to_allocvec(self).expect("asset pack serializes");
        let core = miniz_oxide::deflate::compress_to_vec(&raw, 7);
        let textures = postcard::to_allocvec(&self.textures).expect("textures serialize");
        let mut out = Vec::with_capacity(12 + core.len() + textures.len());
        out.extend_from_slice(PACK_MAGIC);
        out.extend_from_slice(&PACK_VERSION.to_le_bytes());
        out.extend_from_slice(&(core.len() as u32).to_le_bytes());
        out.extend_from_slice(&core);
        out.extend_from_slice(&textures);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<AssetPack, AssetError> {
        if bytes.len() < 8 || &bytes[..4] != PACK_MAGIC {
            return Err(AssetError::BadMagic);
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if version != PACK_VERSION {
            return Err(AssetError::Version { found: version, supported: PACK_VERSION });
        }
        let corrupt = |m: String| AssetError::Corrupt(m);
        let core_len = bytes.get(8..12).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or(corrupt("truncated".into()))?;
        let core = bytes.get(12..12 + core_len).ok_or(corrupt("truncated".into()))?;
        let raw = miniz_oxide::inflate::decompress_to_vec(core).map_err(|e| corrupt(format!("{e:?}")))?;
        let mut pack: AssetPack = postcard::from_bytes(&raw).map_err(|e| corrupt(e.to_string()))?;
        pack.textures = postcard::from_bytes(&bytes[12 + core_len..]).map_err(|e| corrupt(format!("textures: {e}")))?;
        pack.check()?;
        Ok(pack)
    }

    fn check(&self) -> Result<(), AssetError> {
        let n = self.positions.len() as u32;
        let r = &self.render;
        let bad = |m: &str| Err(AssetError::Corrupt(m.to_string()));
        if r.source_vertex.len() != r.uvs.len() {
            return bad("render vertex and UV counts differ");
        }
        if r.source_vertex.iter().any(|&v| v >= n) {
            return bad("render vertex points past the base mesh");
        }
        let rn = r.source_vertex.len() as u32;
        if r.indices.len() % 3 != 0 || r.indices.iter().any(|&i| i >= rn) {
            return bad("bad triangle indices");
        }
        if r.face_groups.iter().any(|g| (g.start + g.count) as usize > r.indices.len()) {
            return bad("face group out of range");
        }
        if self.vertex_groups.iter().any(|g| g.vertices.iter().any(|&v| v >= n)) {
            return bad("vertex group points past the base mesh");
        }
        let has_texture = |t: &Option<String>| t.as_ref().is_none_or(|name| self.texture(name).is_some());
        for p in &self.parts {
            let pv = p.fit.len() as u32;
            let fits_ok = p.fit.iter().all(|f| match f {
                Fit::Vertex(v) => *v < n,
                Fit::Triangle { v, .. } => v.iter().all(|&i| i < n),
            });
            let scale_ok = p.scale.iter().all(|s| s.a < n && s.b < n && s.reference > 0.0);
            let r = &p.render;
            let rn = r.source_vertex.len() as u32;
            if !fits_ok || !scale_ok || p.hides.iter().any(|&v| v >= n) {
                return bad(&format!("part {} is pinned to vertices past the base mesh", p.id));
            }
            if r.uvs.len() != r.source_vertex.len() || r.source_vertex.iter().any(|&v| v >= pv) || r.indices.len() % 3 != 0 || r.indices.iter().any(|&i| i >= rn) {
                return bad(&format!("part {} has bad render data", p.id));
            }
            if !has_texture(&p.material.texture) || !has_texture(&p.material.normal_texture) {
                return bad(&format!("part {} uses a missing texture", p.id));
            }
        }
        if self.skin.detail.iter().any(|d| self.texture(&d.texture).is_none()) {
            return bad("skin detail map missing");
        }
        if !self.eye.texture.is_empty() && (self.texture(&self.eye.texture).is_none() || self.texture(&self.eye.iris_mask).is_none()) {
            return bad("eye texture missing");
        }
        let rig = &self.rig;
        let nj = rig.joints.len() as u32;
        let nb = rig.bones.len();
        if rig.joints.iter().any(|j| j.is_empty() || j.iter().any(|&v| v >= n)) {
            return bad("rig joint points past the base mesh");
        }
        for (i, b) in rig.bones.iter().enumerate() {
            if b.head >= nj || b.tail >= nj || b.plane.is_some_and(|p| p.iter().any(|&j| j >= nj)) || b.parent.is_some_and(|p| p as usize >= i) {
                return bad(&format!("rig bone {} is malformed", b.name));
            }
        }
        if !rig.weights.is_empty() && rig.weights.len() != n as usize {
            return bad("rig weights don't match the base mesh");
        }
        if rig.weights.iter().flatten().any(|&(b, _)| b as usize >= nb) || rig.face_units.iter().flat_map(|u| &u.rotations).any(|&(b, _)| b as usize >= nb) {
            return bad("rig refers to a missing bone");
        }
        Ok(())
    }

    pub fn texture(&self, name: &str) -> Option<&Texture> {
        self.textures.iter().find(|t| t.name == name)
    }

    pub fn part(&self, kind: PartKind, id: &str) -> Option<&PartAsset> {
        self.parts.iter().find(|p| p.kind == kind && p.id == id)
    }

    pub fn vertex_group(&self, name: &str) -> Option<&VertexGroup> {
        self.vertex_groups.iter().find(|g| g.name == name)
    }

    pub fn face_group(&self, name: &str) -> Option<&FaceGroup> {
        self.render.face_groups.iter().find(|g| g.name == name)
    }
}

// --- target blob encoding: count, then per entry: index gap, dx, dy, dz (zigzag), all LEB128 varints.

fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(data: &[u8], pos: &mut usize) -> Option<u32> {
    let mut v: u32 = 0;
    let mut shift = 0;
    loop {
        let b = *data.get(*pos)?;
        *pos += 1;
        v |= ((b & 0x7F) as u32) << shift;
        if b & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
}

fn zigzag(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

fn unzigzag(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

/// Encodes a target. `entries` are (vertex index, offset in [`DELTA_UNIT_M`] units),
/// sorted by index with no duplicates.
pub fn encode_target(entries: &[(u32, [i32; 3])]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 6 + 4);
    put_varint(&mut out, entries.len() as u32);
    let mut prev = 0u32;
    for (i, (idx, d)) in entries.iter().enumerate() {
        debug_assert!(i == 0 || *idx > prev, "target entries must be sorted and unique");
        put_varint(&mut out, if i == 0 { *idx } else { idx - prev });
        prev = *idx;
        for c in d {
            put_varint(&mut out, zigzag(*c));
        }
    }
    out
}

pub fn decode_target(data: &[u8]) -> Result<SparseTarget, AssetError> {
    let corrupt = || AssetError::Corrupt("bad morph target data".into());
    let mut pos = 0;
    let n = get_varint(data, &mut pos).ok_or_else(corrupt)? as usize;
    let mut t = SparseTarget { indices: Vec::with_capacity(n), deltas: Vec::with_capacity(n) };
    let mut idx = 0u32;
    for i in 0..n {
        let gap = get_varint(data, &mut pos).ok_or_else(corrupt)?;
        idx = if i == 0 { gap } else { idx + gap };
        let mut d = [0f32; 3];
        for c in &mut d {
            *c = unzigzag(get_varint(data, &mut pos).ok_or_else(corrupt)?) as f32 * DELTA_UNIT_M;
        }
        t.indices.push(idx);
        t.deltas.push(d);
    }
    if pos != data.len() {
        return Err(corrupt());
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_round_trip() {
        let entries = vec![(0, [26, 1540, -1660]), (3, [-97, 68860, 4100]), (19157, [0, 0, -1]), (19158, [i32::MAX / 2, i32::MIN / 2, 7])];
        let t = decode_target(&encode_target(&entries)).unwrap();
        assert_eq!(t.indices, vec![0, 3, 19157, 19158]);
        assert!((t.deltas[1][1] - 6.886).abs() < 1e-6);
        assert!((t.deltas[0][2] + 0.166).abs() < 1e-6);
        assert!(decode_target(&[5, 1]).is_err());
    }

    #[test]
    fn pack_round_trip_and_checks() {
        let pack = AssetPack {
            provenance: "test".into(),
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            render: RenderMesh {
                source_vertex: vec![0, 1, 2],
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                indices: vec![0, 1, 2],
                face_groups: vec![FaceGroup { name: "body".into(), start: 0, count: 3 }],
            },
            vertex_groups: vec![VertexGroup { name: "body".into(), vertices: vec![0, 1, 2] }],
            targets: vec![TargetBlob { name: "t".into(), data: encode_target(&[(1, [10, 0, 0])]) }],
            parts: vec![PartAsset {
                id: "p".into(),
                kind: PartKind::Hair,
                name: "P".into(),
                tags: vec![],
                fit: vec![Fit::Vertex(0), Fit::Triangle { v: [0, 1, 2], w: [0.2, 0.3, 0.5], offset: [0.0, 0.01, 0.0] }],
                scale: [ScaleRef { a: 0, b: 1, reference: 1.0 }; 3],
                render: PartRender { source_vertex: vec![0, 1, 1], uvs: vec![[0.0; 2]; 3], indices: vec![0, 1, 2] },
                material: PartMaterial {
                    texture: Some("hair".into()),
                    normal_texture: None,
                    tint: Tint::Hair,
                    tint_mean: 0.5,
                    alpha: AlphaMode::Clip,
                    double_sided: true,
                    roughness: 0.6,
                    z_depth: 50,
                },
                hides: vec![],
            }],
            skin: SkinAssets::default(),
            eye: EyeAssets::default(),
            rig: RigAssets::default(),
            textures: vec![Texture { name: "hair".into(), png: vec![1, 2, 3] }],
        };
        let bytes = pack.to_bytes();
        assert_eq!(AssetPack::from_bytes(&bytes).unwrap(), pack);
        assert_eq!(AssetPack::from_bytes(b"nope1234"), Err(AssetError::BadMagic));
        let mut broken = pack.clone();
        broken.render.indices = vec![0, 1, 9];
        assert!(matches!(AssetPack::from_bytes(&broken.to_bytes()), Err(AssetError::Corrupt(_))));
        let mut broken = pack.clone();
        broken.parts[0].fit[0] = Fit::Vertex(3);
        assert!(matches!(AssetPack::from_bytes(&broken.to_bytes()), Err(AssetError::Corrupt(_))));
        let mut broken = pack.clone();
        broken.textures.clear();
        assert!(matches!(AssetPack::from_bytes(&broken.to_bytes()), Err(AssetError::Corrupt(_))));
        let bytes = pack.to_bytes();
        assert!(AssetPack::from_bytes(&bytes[..bytes.len() - 2]).is_err(), "truncated textures");
    }
}
