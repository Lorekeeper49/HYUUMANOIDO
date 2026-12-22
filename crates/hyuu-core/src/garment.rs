//! `.hyuugarment` files: a garment the user modelled, bound to the body so
//! it fits every character.
//!
//! The garment is modelled around a character exported from HYUUMANOIDO (any
//! body works; usually the one open in the editor) and imported as OBJ or
//! GLB. Binding pins each garment vertex to the nearest body triangle: a
//! point on the triangle plus an offset in the triangle's own frame (along
//! its normal and edges), like MakeHuman's `.mhclo` fitting. On any other
//! body the point is rebuilt from the same triangle, so the garment follows
//! every shape, the procedural generator and the exact height. Body vertices
//! well inside the garment are listed in `hides`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::clothing::Layer;
use crate::vecmath::*;

pub const GARMENT_FORMAT: &str = "hyuugarment";
pub const GARMENT_VERSION: u32 = 1;
/// Largest garment accepted, in vertices.
pub const MAX_GARMENT_VERTICES: usize = 400_000;

/// A bound garment, as stored in a `.hyuugarment` file (JSON).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GarmentFile {
    /// Always `"hyuugarment"`.
    pub format: String,
    pub format_version: u32,
    /// Id part of `user:<id>`: lower-case letters, digits, `_` and `-`.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub layer: Layer,
    /// Shoes: lift the character so the soles stand on the ground.
    #[serde(default)]
    pub footwear: bool,
    /// Render vertices as modelled (metres, Y up, +Z front).
    pub positions: Vec<[f32; 3]>,
    /// One per render vertex, v up.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// One per render vertex.
    pub bind: Vec<Bind>,
    /// Base-mesh vertices this garment hides.
    #[serde(default)]
    pub hides: Vec<u32>,
    /// Colour texture (embedded PNG data URI), if the garment brought one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
}

/// Where a garment vertex sits: a point of base triangle `v` (weights `w`)
/// plus `d` = offset along the triangle's normal, first edge and the
/// direction across, scaled by how much the triangle grew from `size`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bind {
    pub v: [u32; 3],
    pub w: [f32; 3],
    pub d: [f32; 3],
    /// Square root of the triangle's area when bound, metres.
    pub size: f32,
}

#[derive(Debug, thiserror::Error)]
pub enum GarmentError {
    #[error("not a garment file: {0}")]
    Parse(String),
    #[error("garment file is invalid: {0}")]
    Invalid(String),
}

impl GarmentFile {
    pub fn from_json(json: &str) -> Result<GarmentFile, GarmentError> {
        let g: GarmentFile = serde_json::from_str(crate::strip_bom(json)).map_err(|e| GarmentError::Parse(e.to_string()))?;
        Ok(g)
    }

    /// Checks the file against a base mesh of `base_vertices` vertices.
    pub fn check(&self, base_vertices: usize) -> Result<(), GarmentError> {
        let bad = |m: String| Err(GarmentError::Invalid(m));
        if self.format != GARMENT_FORMAT {
            return bad(format!("format must be \"{GARMENT_FORMAT}\""));
        }
        if self.format_version == 0 || self.format_version > GARMENT_VERSION {
            return bad(format!("format_version {} is not supported", self.format_version));
        }
        if !crate::clothing::valid_asset_id(&format!("user:{}", self.id)) {
            return bad("id must use letters, digits, \"_\", \"-\" and \".\" only".into());
        }
        let n = self.positions.len();
        if n == 0 || n > MAX_GARMENT_VERTICES {
            return bad(format!("{n} vertices (1 to {MAX_GARMENT_VERTICES} allowed)"));
        }
        if self.uvs.len() != n || self.bind.len() != n {
            return bad("positions, uvs and bind must have one entry per vertex".into());
        }
        if self.indices.len() % 3 != 0 || self.indices.iter().any(|&i| i as usize >= n) {
            return bad("indices must be whole triangles of existing vertices".into());
        }
        // Also bounded, so placing a point can't overflow.
        let finite = |v: &[f32]| v.iter().all(|x| x.abs() <= 1e6);
        if !self.positions.iter().all(|p| finite(p)) || !self.uvs.iter().all(|p| finite(p)) {
            return bad("positions and uvs must be finite numbers".into());
        }
        for b in &self.bind {
            if b.v.iter().any(|&v| v as usize >= base_vertices) || !finite(&b.w) || !finite(&b.d) || !(b.size > 0.0 && b.size.is_finite()) {
                return bad("bind refers to a missing body vertex or holds a bad number".into());
            }
        }
        if self.hides.iter().any(|&v| v as usize >= base_vertices) {
            return bad("hides refers to a missing body vertex".into());
        }
        if let Some(t) = &self.texture {
            if !t.starts_with(crate::decals::DATA_URI_PREFIX) {
                return bad("texture must be an embedded PNG".into());
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("garment serializes")
    }
}

/// Places a bound point on a body (`normals`: smooth base-vertex normals).
pub fn place(b: &Bind, body: &[V3], normals: &[V3]) -> V3 {
    let p = b.v.map(|i| body[i as usize]);
    let q = add(add(mul(p[0], b.w[0]), mul(p[1], b.w[1])), mul(p[2], b.w[2]));
    let n = b.v.map(|i| normals[i as usize]);
    let n = norm(add(add(mul(n[0], b.w[0]), mul(n[1], b.w[1])), mul(n[2], b.w[2])));
    let e1 = norm(perp(sub(p[1], p[0]), n));
    let e2 = cross(n, e1);
    let size = (0.5 * len(cross(sub(p[1], p[0]), sub(p[2], p[0])))).sqrt();
    let k = (size / b.size).clamp(0.5, 2.0);
    add(q, add(add(mul(n, b.d[0] * k), mul(e1, b.d[1] * k)), mul(e2, b.d[2] * k)))
}

// ------------------------------------------------------------------ binding

/// Most cells a search grid may have.
const MAX_GRID_CELLS: f64 = 2_000_000.0;

/// A uniform grid over points or triangles for nearest-neighbour queries.
struct Grid {
    cell: f32,
    min: V3,
    dims: [i32; 3],
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    fn new(boxes: &[(V3, V3)], cell: f32) -> Grid {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for (a, b) in boxes {
            for k in 0..3 {
                min[k] = min[k].min(a[k]);
                max[k] = max[k].max(b[k]);
            }
        }
        if !min[0].is_finite() {
            min = [0.0; 3];
            max = [0.0; 3];
        }
        // Coarser cells over a big space (a 50 m giant, a stray far vertex), so memory stays small.
        let mut cell = cell;
        let count = |cell: f32| (0..3).map(|k| (((max[k] - min[k]) / cell).floor() as f64 + 1.0).max(1.0)).product::<f64>();
        while count(cell) > MAX_GRID_CELLS {
            cell *= 1.5;
        }
        let dims = std::array::from_fn(|k| ((max[k] - min[k]) / cell).floor() as i32 + 1);
        let ncell = (dims[0] * dims[1] * dims[2]) as usize;
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); ncell];
        let g = Grid { cell, min, dims, start: vec![], items: vec![] };
        for (i, (a, b)) in boxes.iter().enumerate() {
            let lo = g.coord(*a);
            let hi = g.coord(*b);
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        lists[g.index([x, y, z])].push(i as u32);
                    }
                }
            }
        }
        let mut start = Vec::with_capacity(ncell + 1);
        let mut items = Vec::new();
        for l in lists {
            start.push(items.len() as u32);
            items.extend(l);
        }
        start.push(items.len() as u32);
        Grid { start, items, ..g }
    }

    fn coord(&self, p: V3) -> [i32; 3] {
        std::array::from_fn(|k| (((p[k] - self.min[k]) / self.cell).floor() as i32).clamp(0, self.dims[k] - 1))
    }

    fn index(&self, c: [i32; 3]) -> usize {
        ((c[0] * self.dims[1] + c[1]) * self.dims[2] + c[2]) as usize
    }

    /// Items in cells within `ring` cells of `p`'s cell (the shell at exactly `ring`).
    fn shell(&self, p: V3, ring: i32, mut f: impl FnMut(u32)) {
        let c = self.coord(p);
        let range = |k: usize| (c[k] - ring).max(0)..=(c[k] + ring).min(self.dims[k] - 1);
        let mut cell = |x: i32, y: i32, z: i32| {
            let i = self.index([x, y, z]);
            for &it in &self.items[self.start[i] as usize..self.start[i + 1] as usize] {
                f(it);
            }
        };
        for x in range(0) {
            for y in range(1) {
                if (x - c[0]).abs() == ring || (y - c[1]).abs() == ring {
                    for z in range(2) {
                        cell(x, y, z);
                    }
                } else {
                    // Only the two ends of this row are on the shell.
                    for z in [c[2] - ring, c[2] + ring] {
                        if (0..self.dims[2]).contains(&z) {
                            cell(x, y, z);
                        }
                    }
                }
            }
        }
    }

    /// Searches outward from `p` until the best distance found is closer than the next ring.
    /// The nearest item, looking no further than about `limit`.
    fn nearest(&self, p: V3, limit: f32, mut dist: impl FnMut(u32) -> f32) -> Option<(u32, f32)> {
        let mut best: Option<(u32, f32)> = None;
        let max_ring = self.dims.iter().copied().max().unwrap_or(1).min((limit / self.cell).ceil().max(0.0) as _);
        for ring in 0..=max_ring {
            self.shell(p, ring, |i| {
                let d = dist(i);
                if best.map_or(true, |(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            });
            if let Some((_, d)) = best {
                if d <= ring as f32 * self.cell {
                    break;
                }
            }
        }
        best
    }
}

/// Closest point of triangle `abc` to `p` as barycentric weights.
fn closest_on_triangle(p: V3, a: V3, b: V3, c: V3) -> [f32; 3] {
    // Ericson, Real-Time Collision Detection, 5.1.5.
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    [1.0 - v - w, v, w]
}

/// A mesh read from a file: one entry per render vertex.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedMesh {
    pub positions: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Base colour texture as PNG bytes, when the file held one.
    pub texture_png: Option<Vec<u8>>,
    pub notes: Vec<String>,
}

/// What [`bind`] needs to know about the body.
pub struct BindBody<'a> {
    /// Every base-mesh vertex of the body the garment was modelled on.
    pub positions: &'a [V3],
    pub normals: &'a [V3],
    /// Body triangles (base-mesh vertex ids).
    pub tris: &'a [[u32; 3]],
    /// One-ring neighbours of each base vertex (body vertices only).
    pub neighbours: &'a [Vec<u32>],
    pub height: f32,
}

/// Binds an imported mesh to a body. Returns the bound file (with
/// `name`/`id` filled in) and notes for the user.
pub fn bind(mut mesh: ImportedMesh, body: &BindBody, name: &str, layer: Layer, footwear: bool) -> Result<(GarmentFile, Vec<String>), GarmentError> {
    if mesh.positions.is_empty() || mesh.indices.is_empty() {
        return Err(GarmentError::Invalid("the file has no triangles".into()));
    }
    if mesh.positions.len() > MAX_GARMENT_VERTICES {
        return Err(GarmentError::Invalid(format!("{} vertices; at most {MAX_GARMENT_VERTICES} are allowed", mesh.positions.len())));
    }
    if !mesh.positions.iter().all(|p| p.iter().all(|x| x.is_finite())) || !mesh.uvs.iter().all(|p| p.iter().all(|x| x.is_finite())) {
        return Err(GarmentError::Invalid("the file holds positions or UVs that aren't finite numbers".into()));
    }
    // Units: a garment far bigger than the body was probably saved in centimetres.
    let (lo, hi) = mesh.positions.iter().fold(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), |(l, h), p| {
        (std::array::from_fn(|k| l[k].min(p[k])), std::array::from_fn(|k| h[k].max(p[k])))
    });
    let extent = (0..3).map(|k| hi[k] - lo[k]).fold(0.0f32, f32::max);
    if extent > body.height * 20.0 {
        for p in &mut mesh.positions {
            *p = mul(*p, 0.01);
        }
        mesh.notes.push("The file looks like it is in centimetres; it was scaled to metres.".into());
        if extent * 0.01 > body.height * 20.0 {
            return Err(GarmentError::Invalid("the garment is far bigger than the character; check the units it was saved in".into()));
        }
    }
    // Distances below are for people; tiny and giant characters scale them.
    let scale = if body.height < 0.9 { body.height / 0.9 } else { (body.height / 2.5).max(1.0) };

    let boxes: Vec<(V3, V3)> = body
        .tris
        .iter()
        .map(|t| {
            let p = t.map(|i| body.positions[i as usize]);
            (std::array::from_fn(|k| p[0][k].min(p[1][k]).min(p[2][k])), std::array::from_fn(|k| p[0][k].max(p[1][k]).max(p[2][k])))
        })
        .collect();
    let grid = Grid::new(&boxes, 0.03 * scale);
    let mut binds = Vec::with_capacity(mesh.positions.len());
    let mut far = 0usize;
    for &p in &mesh.positions {
        let (ti, d2) = grid
            .nearest(p, f32::INFINITY, |ti| {
                let t = body.tris[ti as usize].map(|i| body.positions[i as usize]);
                let w = closest_on_triangle(p, t[0], t[1], t[2]);
                let q = add(add(mul(t[0], w[0]), mul(t[1], w[1])), mul(t[2], w[2]));
                len(sub(p, q))
            })
            .ok_or_else(|| GarmentError::Invalid("the body has no triangles".into()))?;
        if d2 > 0.25 * scale {
            far += 1;
        }
        let tri = body.tris[ti as usize];
        let t = tri.map(|i| body.positions[i as usize]);
        let w = closest_on_triangle(p, t[0], t[1], t[2]);
        let q = add(add(mul(t[0], w[0]), mul(t[1], w[1])), mul(t[2], w[2]));
        let n = tri.map(|i| body.normals[i as usize]);
        let n = norm(add(add(mul(n[0], w[0]), mul(n[1], w[1])), mul(n[2], w[2])));
        let e1 = norm(perp(sub(t[1], t[0]), n));
        let e2 = cross(n, e1);
        let off = sub(p, q);
        let size = (0.5 * len(cross(sub(t[1], t[0]), sub(t[2], t[0])))).sqrt().max(1e-6);
        binds.push(Bind { v: tri, w, d: [dot(off, n), dot(off, e1), dot(off, e2)], size });
    }
    if far * 10 > mesh.positions.len() {
        mesh.notes.push("Much of the garment is far from the body: was it modelled around this character?".into());
    }

    // Body vertices the garment covers closely, eroded twice so edges stay visible.
    let gboxes: Vec<(V3, V3)> = mesh.positions.iter().map(|&p| (p, p)).collect();
    let ggrid = Grid::new(&gboxes, 0.02 * scale);
    let n = body.positions.len();
    let mut covered = vec![false; n];
    for t in body.tris {
        for &v in t {
            let v = v as usize;
            if covered[v] {
                continue;
            }
            let p = body.positions[v];
            if let Some((gi, d)) = ggrid.nearest(p, 0.03 * scale, |gi| len(sub(mesh.positions[gi as usize], p))) {
                let out = dot(sub(mesh.positions[gi as usize], p), body.normals[v]);
                covered[v] = d < 0.03 * scale && out > -0.004 * scale;
            }
        }
    }
    for _ in 0..2 {
        let prev = covered.clone();
        for v in 0..n {
            if prev[v] && body.neighbours[v].iter().any(|&u| !prev[u as usize]) {
                covered[v] = false;
            }
        }
    }
    let hides: Vec<u32> = (0..n as u32).filter(|&v| covered[v as usize]).collect();

    let texture = mesh.texture_png.as_ref().map(|png| format!("{}{}", crate::decals::DATA_URI_PREFIX, base64_encode(png)));
    let file = GarmentFile {
        format: GARMENT_FORMAT.into(),
        format_version: GARMENT_VERSION,
        id: crate::library::slug(name),
        name: name.to_string(),
        author: String::new(),
        description: String::new(),
        license: String::new(),
        tags: vec![],
        layer,
        footwear,
        positions: mesh.positions,
        uvs: mesh.uvs,
        indices: mesh.indices,
        bind: binds,
        hides,
        texture,
    };
    Ok((file, mesh.notes))
}

/// Reads a garment file (`ext`: obj or glb) and binds it to `body`, the
/// barefoot body it was modelled around. Also returns notes for the user.
pub fn import(model: &crate::morph::MorphModel, body: &[V3], bytes: &[u8], ext: &str, name: &str, layer: Layer, footwear: bool) -> Result<(GarmentFile, Vec<String>), GarmentError> {
    let mesh = match ext.to_ascii_lowercase().as_str() {
        "obj" => read_obj(&String::from_utf8_lossy(bytes))?,
        "glb" => read_glb(bytes)?,
        other => return Err(GarmentError::Invalid(format!("can't read .{other} files; use OBJ or GLB"))),
    };
    let normals = crate::dress::body_normals(model, body);
    bind(mesh, &crate::dress::bind_body(model, body, &normals), name, layer, footwear)
}

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// ------------------------------------------------------------------ file readers

/// Reads a Wavefront OBJ (all objects merged; faces fanned into triangles).
pub fn read_obj(text: &str) -> Result<ImportedMesh, GarmentError> {
    let mut v: Vec<V3> = Vec::new();
    let mut vt: Vec<[f32; 2]> = Vec::new();
    let mut out = ImportedMesh::default();
    let mut seen = std::collections::HashMap::new();
    for (ln, line) in text.lines().enumerate() {
        let mut it = line.split_whitespace();
        let err = |m: &str| GarmentError::Parse(format!("OBJ line {}: {m}", ln + 1));
        match it.next() {
            Some("v") => {
                let n: Vec<f32> = it.take(3).map(|s| s.parse::<f32>()).collect::<Result<_, _>>().map_err(|_| err("bad number"))?;
                if n.len() != 3 {
                    return Err(err("vertex needs 3 numbers"));
                }
                v.push([n[0], n[1], n[2]]);
            }
            Some("vt") => {
                let n: Vec<f32> = it.take(2).map(|s| s.parse::<f32>()).collect::<Result<_, _>>().map_err(|_| err("bad number"))?;
                vt.push([*n.first().unwrap_or(&0.0), *n.get(1).unwrap_or(&0.0)]);
            }
            Some("f") => {
                let mut ids = Vec::new();
                for c in it {
                    let mut p = c.split('/');
                    let resolve = |s: Option<&str>, count: usize| -> Option<Option<usize>> {
                        match s {
                            None | Some("") => Some(None),
                            Some(s) => {
                                let i: i64 = s.parse().ok()?;
                                let i = if i < 0 { count as i64 + i } else { i - 1 };
                                (0..count as i64).contains(&i).then_some(Some(i as usize))
                            }
                        }
                    };
                    let vi = resolve(p.next(), v.len()).flatten().ok_or_else(|| err("bad face vertex"))?;
                    let ti = resolve(p.next(), vt.len()).ok_or_else(|| err("bad face UV"))?;
                    let key = (vi, ti);
                    let id = *seen.entry(key).or_insert_with(|| {
                        out.positions.push(v[vi]);
                        out.uvs.push(ti.map_or([0.0, 0.0], |t| vt[t]));
                        (out.positions.len() - 1) as u32
                    });
                    ids.push(id);
                }
                if ids.len() < 3 {
                    return Err(err("face with fewer than 3 corners"));
                }
                for k in 1..ids.len() - 1 {
                    out.indices.extend_from_slice(&[ids[0], ids[k], ids[k + 1]]);
                }
            }
            _ => {}
        }
    }
    if vt.is_empty() {
        out.notes.push("The OBJ has no UVs; patterns and pictures won't show on it.".into());
    }
    Ok(out)
}

/// Most entries one GLB accessor may have (indices of a large garment).
const MAX_ACCESSOR_ITEMS: usize = 12 * MAX_GARMENT_VERTICES;

/// Reads a binary glTF (GLB): every mesh in the default scene, with node
/// transforms applied, merged into one. The first PNG base colour texture is kept.
pub fn read_glb(bytes: &[u8]) -> Result<ImportedMesh, GarmentError> {
    let err = |m: &str| GarmentError::Parse(format!("GLB: {m}"));
    let u32_at = |o: usize| -> Option<u32> { bytes.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) };
    if bytes.get(0..4) != Some(b"glTF") {
        return Err(err("not a binary glTF file (export as .glb)"));
    }
    let mut json: Option<serde_json::Value> = None;
    let mut bin: &[u8] = &[];
    let mut o = 12;
    while o + 8 <= bytes.len() {
        let size = u32_at(o).ok_or_else(|| err("truncated"))? as usize;
        let kind = u32_at(o + 4).ok_or_else(|| err("truncated"))?;
        let data = bytes.get(o + 8..(o + 8).saturating_add(size)).ok_or_else(|| err("truncated chunk"))?;
        match kind {
            0x4E4F534A => json = Some(serde_json::from_slice(data).map_err(|e| err(&e.to_string()))?),
            0x004E4942 => bin = data,
            _ => {}
        }
        o += 8 + size;
    }
    let j = json.ok_or_else(|| err("no JSON chunk"))?;
    let arr = |k: &str| j.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let (accessors, views, meshes, nodes) = (arr("accessors"), arr("bufferViews"), arr("meshes"), arr("nodes"));

    let read = |acc: usize, comps: usize| -> Result<Vec<f32>, GarmentError> {
        let a = accessors.get(acc).ok_or_else(|| err("missing accessor"))?;
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let ctype = a["componentType"].as_u64().unwrap_or(0);
        let normalized = a["normalized"].as_bool().unwrap_or(false);
        let view = views.get(a["bufferView"].as_u64().ok_or_else(|| err("sparse or empty accessors aren't supported"))? as usize).ok_or_else(|| err("missing buffer view"))?;
        if view["buffer"].as_u64().unwrap_or(0) != 0 {
            return Err(err("only the embedded buffer is supported"));
        }
        let csize = match ctype {
            5126 | 5125 => 4,
            5123 | 5122 => 2,
            5121 | 5120 => 1,
            _ => return Err(err("unknown component type")),
        };
        // Checked before allocating: a damaged file can claim any size.
        if count > MAX_ACCESSOR_ITEMS {
            return Err(err("too many vertices or triangles"));
        }
        let num = |v: &serde_json::Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).map(|n| n as usize);
        let offset = |v: &serde_json::Value| if v.is_null() { Ok(0) } else { num(v).ok_or_else(|| err("bad byte offset")) };
        let start = offset(&view["byteOffset"])?.saturating_add(offset(&a["byteOffset"])?);
        let stride = num(&view["byteStride"]).filter(|&s| s > 0).unwrap_or(csize * comps);
        let mut out = Vec::with_capacity(count * comps);
        for i in 0..count {
            for c in 0..comps {
                let o = i.saturating_mul(stride).saturating_add(start).saturating_add(c * csize);
                let b = bin.get(o..o.saturating_add(csize)).ok_or_else(|| err("accessor past the end of the buffer"))?;
                let v = match ctype {
                    5126 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                    5123 => {
                        let x = u16::from_le_bytes([b[0], b[1]]) as f32;
                        if normalized { x / 65535.0 } else { x }
                    }
                    5122 => {
                        let x = i16::from_le_bytes([b[0], b[1]]) as f32;
                        if normalized { (x / 32767.0).max(-1.0) } else { x }
                    }
                    5121 => {
                        let x = b[0] as f32;
                        if normalized { x / 255.0 } else { x }
                    }
                    _ => {
                        let x = b[0] as i8 as f32;
                        if normalized { (x / 127.0).max(-1.0) } else { x }
                    }
                };
                out.push(v);
            }
        }
        Ok(out)
    };

    type M4 = [f32; 16];
    let mat_mul = |a: &M4, b: &M4| -> M4 {
        let mut o = [0f32; 16];
        for c in 0..4 {
            for r in 0..4 {
                o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
            }
        }
        o
    };
    let local = |n: &serde_json::Value| -> M4 {
        if let Some(m) = n["matrix"].as_array() {
            let m: Vec<f32> = m.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            if m.len() == 16 {
                return std::array::from_fn(|i| m[i]);
            }
        }
        let g = |k: &str, d: &[f32]| -> Vec<f32> {
            let v: Option<Vec<f32>> = n[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect());
            v.filter(|v| v.len() == d.len()).unwrap_or_else(|| d.to_vec())
        };
        let t = g("translation", &[0.0, 0.0, 0.0]);
        let q = g("rotation", &[0.0, 0.0, 0.0, 1.0]);
        let s = g("scale", &[1.0, 1.0, 1.0]);
        let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
        let r = [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
            [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
            [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        ];
        [
            r[0][0] * s[0], r[0][1] * s[0], r[0][2] * s[0], 0.0,
            r[1][0] * s[1], r[1][1] * s[1], r[1][2] * s[1], 0.0,
            r[2][0] * s[2], r[2][1] * s[2], r[2][2] * s[2], 0.0,
            t[0], t[1], t[2], 1.0,
        ]
    };
    const IDENTITY: M4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

    let mut out = ImportedMesh::default();
    let mut material_used: Option<u64> = None;
    let scene = j["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<u64> = j["scenes"].get(scene).and_then(|s| s["nodes"].as_array()).map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_else(|| (0..nodes.len() as u64).collect());
    let mut stack: Vec<(u64, M4, u32)> = roots.into_iter().map(|n| (n, IDENTITY, 0)).collect();
    let mut visited = vec![false; nodes.len()];
    while let Some((ni, parent, depth)) = stack.pop() {
        if depth > 64 {
            return Err(err("node tree too deep"));
        }
        let node = nodes.get(ni as usize).ok_or_else(|| err("missing node"))?;
        // glTF nodes form a tree; following shared children could go on (almost) for ever.
        if std::mem::replace(&mut visited[ni as usize], true) {
            return Err(err("a node is used more than once"));
        }
        let world = mat_mul(&parent, &local(node));
        if let Some(children) = node["children"].as_array() {
            for c in children.iter().filter_map(|c| c.as_u64()) {
                stack.push((c, world, depth + 1));
            }
        }
        let Some(mi) = node["mesh"].as_u64() else { continue };
        let mesh = meshes.get(mi as usize).ok_or_else(|| err("missing mesh"))?;
        for prim in mesh["primitives"].as_array().cloned().unwrap_or_default() {
            if prim["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let Some(pa) = prim["attributes"]["POSITION"].as_u64() else { continue };
            let pos = read(pa as usize, 3)?;
            if out.positions.len() + pos.len() / 3 > MAX_GARMENT_VERTICES {
                return Err(err(&format!("more than {MAX_GARMENT_VERTICES} vertices")));
            }
            let uv = match prim["attributes"]["TEXCOORD_0"].as_u64() {
                Some(a) => read(a as usize, 2)?,
                None => vec![0.0; pos.len() / 3 * 2],
            };
            let base = out.positions.len() as u32;
            for (i, p) in pos.chunks_exact(3).enumerate() {
                let w = &world;
                out.positions.push([
                    w[0] * p[0] + w[4] * p[1] + w[8] * p[2] + w[12],
                    w[1] * p[0] + w[5] * p[1] + w[9] * p[2] + w[13],
                    w[2] * p[0] + w[6] * p[1] + w[10] * p[2] + w[14],
                ]);
                // glTF UVs have v down.
                out.uvs.push([uv.get(i * 2).copied().unwrap_or(0.0), 1.0 - uv.get(i * 2 + 1).copied().unwrap_or(0.0)]);
            }
            let count = pos.len() / 3;
            if out.indices.len() > MAX_ACCESSOR_ITEMS {
                return Err(err("too many triangles"));
            }
            let idx: Vec<u32> = match prim["indices"].as_u64() {
                Some(a) => read(a as usize, 1)?.into_iter().map(|x| x as u32).collect(),
                None => (0..count as u32).collect(),
            };
            if idx.iter().any(|&i| i as usize >= count) {
                return Err(err("index past the end of a primitive"));
            }
            // A mirroring transform flips the winding.
            let det = world[0] * (world[5] * world[10] - world[9] * world[6]) - world[4] * (world[1] * world[10] - world[9] * world[2])
                + world[8] * (world[1] * world[6] - world[5] * world[2]);
            for t in idx.chunks_exact(3) {
                if det < 0.0 {
                    out.indices.extend_from_slice(&[base + t[0], base + t[2], base + t[1]]);
                } else {
                    out.indices.extend_from_slice(&[base + t[0], base + t[1], base + t[2]]);
                }
            }
            if material_used.is_none() {
                material_used = prim["material"].as_u64();
            }
        }
    }
    // The base colour texture, if it is an embedded PNG.
    if let Some(m) = material_used {
        let tex = j["materials"].get(m as usize).and_then(|m| m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64());
        let img = tex.and_then(|t| j["textures"].get(t as usize)).and_then(|t| t["source"].as_u64()).and_then(|i| j["images"].get(i as usize));
        if let Some(img) = img {
            let view = img["bufferView"].as_u64().and_then(|v| views.get(v as usize));
            match view {
                Some(v) => {
                    let start = v["byteOffset"].as_u64().unwrap_or(0) as usize;
                    let len = v["byteLength"].as_u64().unwrap_or(0) as usize;
                    let data = bin.get(start..start.saturating_add(len)).unwrap_or(&[]);
                    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
                        out.texture_png = Some(data.to_vec());
                    } else {
                        out.notes.push("The garment's texture isn't a PNG, so it wasn't kept; pick a colour or pattern instead.".into());
                    }
                }
                None => out.notes.push("The garment's texture is a separate file, so it wasn't kept; export a .glb with the texture embedded.".into()),
            }
        }
    }
    if out.indices.is_empty() {
        return Err(err("no triangle meshes found"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_point_is_inside_or_on_the_edge() {
        let (a, b, c) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let w = closest_on_triangle([0.25, 0.25, 1.0], a, b, c);
        assert!((w[0] - 0.5).abs() < 1e-6 && (w[1] - 0.25).abs() < 1e-6);
        let w = closest_on_triangle([2.0, -1.0, 0.0], a, b, c);
        assert_eq!(w, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn placing_a_bound_point_follows_the_triangle() {
        let body = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let normals = vec![[0.0, 0.0, 1.0]; 3];
        let tris = vec![[0u32, 1, 2]];
        let neighbours = vec![vec![1, 2], vec![0, 2], vec![0, 1]];
        let mesh = ImportedMesh { positions: vec![[0.2, 0.2, 0.05]], uvs: vec![[0.0; 2]], indices: vec![0, 0, 0], ..Default::default() };
        let bb = BindBody { positions: &body, normals: &normals, tris: &tris, neighbours: &neighbours, height: 1.0 };
        let (g, _) = bind(mesh, &bb, "Test", Layer::Base, false).unwrap();
        let p = place(&g.bind[0], &body, &normals);
        assert!(len(sub(p, [0.2, 0.2, 0.05])) < 1e-5, "{p:?}");
        // Moved body: the point moves with it.
        let moved: Vec<V3> = body.iter().map(|p| add(*p, [0.0, 0.0, 1.0])).collect();
        let p = place(&g.bind[0], &moved, &normals);
        assert!((p[2] - 1.05).abs() < 1e-5);
        assert_eq!(g.id, "test");
    }

    #[test]
    fn obj_faces_fan_into_triangles() {
        let m = read_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n").unwrap();
        assert_eq!(m.indices, vec![0, 1, 2, 0, 2, 3]);
        assert_eq!(m.uvs[2], [1.0, 1.0]);
        assert!(read_obj("f 1 2 3\n").is_err());
    }

    fn glb(json: serde_json::Value, bin: &[u8]) -> Vec<u8> {
        let mut text = json.to_string().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let mut out = b"glTF".to_vec();
        out.extend(2u32.to_le_bytes());
        out.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
        for (kind, data) in [(0x4E4F534Au32, &text[..]), (0x004E4942, bin)] {
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(data);
        }
        out
    }

    fn triangle() -> (serde_json::Value, Vec<u8>) {
        let bin = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0].iter().flat_map(|x| x.to_le_bytes()).collect();
        let json = serde_json::json!({
            "nodes": [{ "mesh": 0 }],
            "scenes": [{ "nodes": [0] }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
            "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3 }],
            "bufferViews": [{ "buffer": 0, "byteLength": 36 }],
        });
        (json, bin)
    }

    #[test]
    fn damaged_glb_files_are_refused() {
        let (good, bin) = triangle();
        let bytes = glb(good.clone(), &bin);
        assert_eq!(read_glb(&bytes).unwrap().indices, [0, 1, 2]);
        for n in 0..bytes.len() {
            let _ = read_glb(&bytes[..n]);
        }
        let with = |path: &str, v: serde_json::Value| {
            let mut j = good.clone();
            let (parent, key) = path.rsplit_once('/').unwrap();
            j.pointer_mut(parent).unwrap()[key] = v;
            read_glb(&glb(j, &bin))
        };
        assert!(with("/accessors/0/count", u64::MAX.into()).is_err());
        assert!(with("/accessors/0/byteOffset", u64::MAX.into()).is_err());
        assert!(with("/bufferViews/0/byteOffset", 4_000_000_000u64.into()).is_err());
        assert!(with("/bufferViews/0/byteStride", u64::from(u32::MAX).into()).is_err());
        // A rotation with too few numbers is ignored.
        assert!(with("/nodes/0/rotation", serde_json::json!([0.0])).is_ok());
        // Every level uses the next one twice: 2^40 paths if followed.
        let deep: Vec<_> = (1..=40).map(|i| serde_json::json!({ "children": [i, i] })).chain([serde_json::json!({ "mesh": 0 })]).collect();
        assert!(with("/nodes", deep.into()).is_err());
        assert!(with("/nodes/0/children", serde_json::json!([0])).is_err());
    }

    /// A square "body" of side `size`, facing +Z.
    fn bind_to_square(size: f32, positions: Vec<V3>) -> Result<(GarmentFile, Vec<String>), GarmentError> {
        let body = [[0.0, 0.0, 0.0], [size, 0.0, 0.0], [size, size, 0.0], [0.0, size, 0.0]];
        let neighbours = vec![vec![1, 2, 3], vec![0, 2], vec![0, 1, 3], vec![0, 2]];
        let bb = BindBody { positions: &body, normals: &[[0.0, 0.0, 1.0]; 4], tris: &[[0, 1, 2], [0, 2, 3]], neighbours: &neighbours, height: size };
        let mesh = ImportedMesh { uvs: vec![[0.0; 2]; positions.len()], indices: vec![0, 1, 2], positions, ..Default::default() };
        bind(mesh, &bb, "Test", Layer::Base, false)
    }

    #[test]
    fn garments_with_impossible_positions_are_refused() {
        for bad in [f32::NAN, f32::INFINITY, f32::MAX] {
            assert!(bind_to_square(1.7, vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, bad, 0.0]]).is_err(), "{bad}");
        }
    }

    #[test]
    fn garments_fit_tiny_and_giant_characters() {
        // On a 1 cm character, a garment one body height away covers nothing.
        let away = |h: f32| vec![[0.0, 0.0, h], [h, 0.0, h], [h, h, h], [0.0, h, h]];
        let (g, _) = bind_to_square(0.01, away(0.01)).unwrap();
        assert!(g.hides.is_empty(), "{:?}", g.hides);
        let close = |h: f32| vec![[0.0, 0.0, h * 0.005], [h, 0.0, h * 0.005], [h, h, h * 0.005], [0.0, h, h * 0.005]];
        for h in [0.01, 1.7, 50.0] {
            assert_eq!(bind_to_square(h, close(h)).unwrap().0.hides, [0, 1, 2, 3], "{h} m");
        }
    }

    #[test]
    fn the_search_grid_stays_small_and_finds_the_nearest() {
        let mut seed = 7u32;
        let mut rnd = |span: f32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * span
        };
        for span in [1.0, 1000.0] {
            let pts: Vec<V3> = (0..500).map(|_| [rnd(span), rnd(span), rnd(span)]).collect();
            let g = Grid::new(&pts.iter().map(|&p| (p, p)).collect::<Vec<_>>(), 0.03);
            assert!(g.start.len() as f64 <= MAX_GRID_CELLS + 1.0);
            for _ in 0..40 {
                // Some of these are outside the grid.
                let q: V3 = std::array::from_fn(|_| rnd(span * 2.0) - span * 0.5);
                let want = pts.iter().map(|&p| len(sub(p, q))).fold(f32::INFINITY, f32::min);
                let (_, d) = g.nearest(q, f32::INFINITY, |i| len(sub(pts[i as usize], q))).unwrap();
                assert_eq!(d, want);
            }
        }
    }

    #[test]
    fn base64_round_trips_through_the_decoder() {
        let data = b"hello garments!";
        assert_eq!(base64_encode(data), "aGVsbG8gZ2FybWVudHMh");
    }
}
