//! glTF 2.0 writer: binary `.glb` (one file) or `.gltf` + `.bin` + PNGs.
//!
//! Metres, Y up, +Z forward (glTF's own convention). Skinned meshes carry
//! `JOINTS_0`/`WEIGHTS_0`; face blendshapes are sparse morph targets named in
//! `mesh.extras.targetNames` (read by Blender and Unreal).

use std::path::Path;

use serde_json::{json, Value};

use crate::scene::{Alpha, Scene};

/// Soft cloth highlight.
pub(crate) const SHEEN: &str = "KHR_materials_sheen";

const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

struct Builder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Builder {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let mut v = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.bin.extend_from_slice(bytes);
        self.views.push(v);
        self.views.len() - 1
    }

    fn accessor(&mut self, a: Value) -> usize {
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn vec3(&mut self, data: &[[f32; 3]], minmax: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes())).collect();
        let view = self.view(&bytes, Some(ARRAY_BUFFER));
        let mut a = json!({ "bufferView": view, "componentType": FLOAT, "count": data.len(), "type": "VEC3" });
        if minmax {
            let (lo, hi) = bounds(data.iter().copied());
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessor(a)
    }
}

fn bounds(points: impl Iterator<Item = [f32; 3]>) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for p in points {
        any = true;
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if any { (lo, hi) } else { ([0.0; 3], [0.0; 3]) }
}

/// Where images go: inside the binary buffer (GLB) or as files next to the `.gltf`.
pub(crate) enum Images<'a> {
    Embedded,
    Files(&'a str),
}

/// Node indices of what [`document_with_layout`] wrote.
pub(crate) struct Layout {
    /// Node of each skeleton bone (empty without a rig).
    pub bone_nodes: Vec<usize>,
    /// Node of each scene mesh.
    pub mesh_nodes: Vec<usize>,
}

fn document(scene: &Scene, images: Images) -> (Value, Vec<u8>) {
    let (doc, bin, _) = document_with_layout(scene, images);
    (doc, bin)
}

pub(crate) fn document_with_layout(scene: &Scene, images: Images) -> (Value, Vec<u8>, Layout) {
    let mut layout = Layout { bone_nodes: Vec::new(), mesh_nodes: Vec::new() };
    let mut b = Builder { bin: Vec::new(), views: Vec::new(), accessors: Vec::new() };
    let mut nodes: Vec<Value> = Vec::new();
    let mut root_children: Vec<usize> = Vec::new();

    // Skeleton: one node per bone, under an "Armature" node.
    let mut skin_index = None;
    let mut skins = Vec::new();
    if let Some(sk) = &scene.skeleton {
        let first = nodes.len() + 1; // after the Armature node
        let armature = nodes.len();
        nodes.push(json!({ "name": "Armature", "children": [] }));
        root_children.push(armature);
        for (i, bone) in sk.bones.iter().enumerate() {
            let (t, q) = sk.local(i);
            layout.bone_nodes.push(nodes.len());
            nodes.push(json!({ "name": bone.name, "translation": t, "rotation": q }));
        }
        for (i, bone) in sk.bones.iter().enumerate() {
            match bone.parent {
                Some(p) => {
                    let ch = nodes[first + p].as_object_mut().unwrap().entry("children").or_insert(json!([]));
                    ch.as_array_mut().unwrap().push(json!(first + i));
                }
                None => nodes[armature]["children"].as_array_mut().unwrap().push(json!(first + i)),
            }
        }
        let ibm: Vec<u8> = (0..sk.bones.len()).flat_map(|i| sk.inverse_bind(i)).flat_map(|v| v.to_le_bytes()).collect();
        let view = b.view(&ibm, None);
        let acc = b.accessor(json!({ "bufferView": view, "componentType": FLOAT, "count": sk.bones.len(), "type": "MAT4" }));
        skins.push(json!({
            "name": "Armature",
            "inverseBindMatrices": acc,
            "joints": (0..sk.bones.len()).map(|i| first + i).collect::<Vec<_>>(),
            "skeleton": first,
        }));
        skin_index = Some(0);
    }

    // Images, textures, materials.
    let mut gl_images = Vec::new();
    for img in &scene.images {
        match images {
            Images::Embedded => {
                let view = b.view(&img.png, None);
                gl_images.push(json!({ "name": img.name, "bufferView": view, "mimeType": "image/png" }));
            }
            Images::Files(folder) => gl_images.push(json!({ "name": img.name, "uri": format!("{folder}{}.png", img.name) })),
        }
    }
    let textures: Vec<Value> = (0..scene.images.len()).map(|i| json!({ "source": i, "sampler": 0 })).collect();
    let materials: Vec<Value> = scene
        .materials
        .iter()
        .map(|m| {
            let mut pbr = json!({ "baseColorFactor": m.base_factor, "metallicFactor": m.metalness, "roughnessFactor": m.roughness });
            if let Some(i) = m.base_color {
                pbr["baseColorTexture"] = json!({ "index": i });
            }
            if let Some(i) = m.orm {
                pbr["metallicRoughnessTexture"] = json!({ "index": i });
                pbr["roughnessFactor"] = json!(1.0);
                if m.is_cloth {
                    pbr["metallicFactor"] = json!(1.0);
                }
            }
            let mut mat = json!({ "name": m.name, "pbrMetallicRoughness": pbr, "doubleSided": m.double_sided });
            if let Some(i) = m.normal {
                mat["normalTexture"] = json!({ "index": i });
            }
            if let Some(i) = m.orm {
                mat["occlusionTexture"] = json!({ "index": i });
            }
            match m.alpha {
                Alpha::Opaque => {}
                Alpha::Mask => {
                    mat["alphaMode"] = json!("MASK");
                    mat["alphaCutoff"] = json!(0.5);
                }
                Alpha::Blend => mat["alphaMode"] = json!("BLEND"),
            }
            if m.sheen > 0.0 {
                let c = m.sheen * 0.35;
                mat["extensions"] = json!({ SHEEN: { "sheenColorFactor": [c, c, c], "sheenRoughnessFactor": 0.6 } });
            }
            mat
        })
        .collect();

    // Meshes.
    let mut gl_meshes = Vec::new();
    for mesh in &scene.meshes {
        let pos = b.vec3(&mesh.positions, true);
        let nrm = b.vec3(&mesh.normals, false);
        let uv_bytes: Vec<u8> = mesh.uvs.iter().flat_map(|uv| [uv[0], 1.0 - uv[1]]).flat_map(|v| v.to_le_bytes()).collect();
        let uv_view = b.view(&uv_bytes, Some(ARRAY_BUFFER));
        let uv = b.accessor(json!({ "bufferView": uv_view, "componentType": FLOAT, "count": mesh.uvs.len(), "type": "VEC2" }));
        let idx_bytes: Vec<u8> = mesh.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
        let idx_view = b.view(&idx_bytes, Some(ELEMENT_ARRAY_BUFFER));
        let idx = b.accessor(json!({ "bufferView": idx_view, "componentType": UNSIGNED_INT, "count": mesh.indices.len(), "type": "SCALAR" }));
        let mut attributes = json!({ "POSITION": pos, "NORMAL": nrm, "TEXCOORD_0": uv });
        if skin_index.is_some() && !mesh.skin.is_empty() {
            let joints: Vec<u8> = mesh.skin.iter().flat_map(|inf| inf.iter().map(|&(b, w)| if w > 0.0 { b } else { 0 })).flat_map(|j| j.to_le_bytes()).collect();
            let jv = b.view(&joints, Some(ARRAY_BUFFER));
            let ja = b.accessor(json!({ "bufferView": jv, "componentType": UNSIGNED_SHORT, "count": mesh.skin.len(), "type": "VEC4" }));
            let weights: Vec<u8> = mesh.skin.iter().flat_map(|inf| inf.map(|x| x.1)).flat_map(|w| w.to_le_bytes()).collect();
            let wv = b.view(&weights, Some(ARRAY_BUFFER));
            let wa = b.accessor(json!({ "bufferView": wv, "componentType": FLOAT, "count": mesh.skin.len(), "type": "VEC4" }));
            attributes["JOINTS_0"] = json!(ja);
            attributes["WEIGHTS_0"] = json!(wa);
        }
        let mut targets = Vec::new();
        for morph in &mesh.morphs {
            let ib: Vec<u8> = morph.deltas.iter().flat_map(|d| d.0.to_le_bytes()).collect();
            let vb: Vec<u8> = morph.deltas.iter().flat_map(|d| d.1.iter().flat_map(|v| v.to_le_bytes())).collect();
            let iv = b.view(&ib, None);
            let vv = b.view(&vb, None);
            let (mut lo, mut hi) = bounds(morph.deltas.iter().map(|d| d.1));
            if morph.deltas.len() < mesh.positions.len() {
                // Vertices not listed don't move.
                for k in 0..3 {
                    lo[k] = lo[k].min(0.0);
                    hi[k] = hi[k].max(0.0);
                }
            }
            let acc = b.accessor(json!({
                "componentType": FLOAT, "count": mesh.positions.len(), "type": "VEC3", "min": lo, "max": hi,
                "sparse": { "count": morph.deltas.len(), "indices": { "bufferView": iv, "componentType": UNSIGNED_INT }, "values": { "bufferView": vv } },
            }));
            targets.push(json!({ "POSITION": acc }));
        }
        let mut prim = json!({ "attributes": attributes, "indices": idx, "material": mesh.material, "mode": 4 });
        let mut gm = json!({ "name": mesh.name });
        if !targets.is_empty() {
            prim["targets"] = json!(targets);
            gm["weights"] = json!(vec![0.0; mesh.morphs.len()]);
            gm["extras"] = json!({ "targetNames": mesh.morphs.iter().map(|m| m.name.as_str()).collect::<Vec<_>>() });
        }
        gm["primitives"] = json!([prim]);
        gl_meshes.push(gm);
        let mut node = json!({ "name": mesh.name, "mesh": gl_meshes.len() - 1 });
        if let Some(s) = skin_index.filter(|_| !mesh.skin.is_empty()) {
            node["skin"] = json!(s);
        }
        nodes.push(node);
        root_children.push(nodes.len() - 1);
        layout.mesh_nodes.push(nodes.len() - 1);
    }

    // Armature and meshes are root nodes (skinned meshes must not have parents);
    // the character file rides along in the scene's extras.
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": format!("HYUUMANOIDO {}", env!("CARGO_PKG_VERSION")) },
        "scene": 0,
        "scenes": [{ "name": scene.name, "nodes": root_children, "extras": { "hyuumanoido_character": scene.spec_json } }],
        "nodes": nodes,
        "meshes": gl_meshes,
        "materials": materials,
        "accessors": b.accessors,
        "bufferViews": b.views,
        "buffers": [{ "byteLength": b.bin.len() }],
    });
    if !scene.images.is_empty() {
        doc["images"] = json!(gl_images);
        doc["textures"] = json!(textures);
        doc["samplers"] = json!([{ "magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497 }]);
    }
    if !skins.is_empty() {
        doc["skins"] = json!(skins);
    }
    if scene.materials.iter().any(|m| m.sheen > 0.0) {
        doc["extensionsUsed"] = json!([SHEEN]);
    }
    (doc, b.bin, layout)
}

/// The whole scene as one `.glb` file.
pub fn to_glb(scene: &Scene) -> Vec<u8> {
    let (doc, bin) = document(scene, Images::Embedded);
    glb_bytes(&doc, bin)
}

/// Packs a glTF document and its binary buffer into GLB bytes.
pub(crate) fn glb_bytes(doc: &Value, mut bin: Vec<u8>) -> Vec<u8> {
    let mut json_bytes = serde_json::to_vec(doc).expect("glTF JSON");
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

/// Writes `<stem>.gltf`, `<stem>.bin` and, with `write_images`, the textures
/// (as `<tex_stem>_<name>.png`) into `dir`. Returns the files written.
pub fn write_gltf(scene: &Scene, dir: &Path, stem: &str, tex_stem: &str, write_images: bool) -> std::io::Result<Vec<std::path::PathBuf>> {
    let prefix = format!("{tex_stem}_");
    let (mut doc, bin) = document(scene, Images::Files(&prefix));
    doc["buffers"][0]["uri"] = json!(format!("{stem}.bin"));
    let mut written = Vec::new();
    let gltf = dir.join(format!("{stem}.gltf"));
    std::fs::write(&gltf, serde_json::to_vec_pretty(&doc).expect("glTF JSON"))?;
    written.push(gltf);
    let binp = dir.join(format!("{stem}.bin"));
    std::fs::write(&binp, bin)?;
    written.push(binp);
    for img in scene.images.iter().filter(|_| write_images) {
        let p = dir.join(format!("{prefix}{}.png", img.name));
        std::fs::write(&p, &img.png)?;
        written.push(p);
    }
    Ok(written)
}
