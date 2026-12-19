//! The asset pack (`.hyab`): base mesh, render mesh, vertex groups and morph
//! targets in one compact binary file, produced by `tools/import-makehuman`.
//!
//! Layout: `b"HYUA"`, `u32` LE format version, then a deflate stream holding
//! the postcard-encoded [`AssetPack`]. Each morph target is kept as its own
//! small encoded blob and decoded only when first used (see
//! [`crate::morph::MorphModel`]), so loading stays fast and memory low.
//!
//! Coordinates are metres, Y up, +Z forward.

use serde::{Deserialize, Serialize};

pub const PACK_MAGIC: &[u8; 4] = b"HYUA";
pub const PACK_VERSION: u32 = 1;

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
        let mut out = Vec::with_capacity(raw.len() / 2);
        out.extend_from_slice(PACK_MAGIC);
        out.extend_from_slice(&PACK_VERSION.to_le_bytes());
        out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&raw, 7));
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
        let raw = miniz_oxide::inflate::decompress_to_vec(&bytes[8..]).map_err(|e| AssetError::Corrupt(format!("{e:?}")))?;
        let pack: AssetPack = postcard::from_bytes(&raw).map_err(|e| AssetError::Corrupt(e.to_string()))?;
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
        Ok(())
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
        };
        let bytes = pack.to_bytes();
        assert_eq!(AssetPack::from_bytes(&bytes).unwrap(), pack);
        assert_eq!(AssetPack::from_bytes(b"nope1234"), Err(AssetError::BadMagic));
        let mut broken = pack.clone();
        broken.render.indices = vec![0, 1, 9];
        assert!(matches!(AssetPack::from_bytes(&broken.to_bytes()), Err(AssetError::Corrupt(_))));
    }
}
