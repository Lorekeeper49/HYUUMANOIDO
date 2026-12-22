//! Wavefront OBJ + MTL: a static mesh in its rest pose, with textures as PNG
//! files next to it. OBJ has no skeleton or blendshapes.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::scene::{Alpha, Scene};

/// Writes `<stem>.obj` into `dir`, plus `<tex_stem>.mtl` and the textures
/// when `write_materials` is set (LODs share the full-detail ones). Returns
/// the files written.
pub fn write_obj(scene: &Scene, dir: &Path, stem: &str, tex_stem: &str, write_materials: bool) -> std::io::Result<Vec<PathBuf>> {
    let mut obj = String::new();
    let mut mtl = String::new();
    let _ = writeln!(obj, "# {} - made with HYUUMANOIDO. Metres, Y up.", scene.name);
    let _ = writeln!(obj, "mtllib {tex_stem}.mtl");
    let mut base = 1usize;
    for mesh in &scene.meshes {
        let _ = writeln!(obj, "o {}", mesh.name);
        for p in &mesh.positions {
            let _ = writeln!(obj, "v {:.6} {:.6} {:.6}", p[0], p[1], p[2]);
        }
        for uv in &mesh.uvs {
            let _ = writeln!(obj, "vt {:.6} {:.6}", uv[0], uv[1]);
        }
        for n in &mesh.normals {
            let _ = writeln!(obj, "vn {:.5} {:.5} {:.5}", n[0], n[1], n[2]);
        }
        let _ = writeln!(obj, "usemtl {}", material_name(&scene.materials[mesh.material].name, mesh.material));
        let _ = writeln!(obj, "s 1");
        for t in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| i as usize + base);
            let _ = writeln!(obj, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
        base += mesh.positions.len();
    }

    let file = |i: usize| format!("{tex_stem}_{}.png", scene.images[i].name);
    for (i, m) in scene.materials.iter().enumerate() {
        let _ = writeln!(mtl, "newmtl {}", material_name(&m.name, i));
        let _ = writeln!(mtl, "Kd {:.4} {:.4} {:.4}", m.base_factor[0], m.base_factor[1], m.base_factor[2]);
        let _ = writeln!(mtl, "Ks 0.04 0.04 0.04");
        let _ = writeln!(mtl, "Pr {:.3}", if m.orm.is_some() && !m.is_cloth { 0.5 } else { m.roughness });
        let _ = writeln!(mtl, "Pm {}", m.metalness);
        let _ = writeln!(mtl, "illum 2");
        if let Some(t) = m.base_color {
            let _ = writeln!(mtl, "map_Kd {}", file(t));
            if m.alpha != Alpha::Opaque {
                let _ = writeln!(mtl, "map_d {}", file(t));
            }
        }
        if let Some(t) = m.normal {
            let _ = writeln!(mtl, "map_Bump -bm 1.0 {}", file(t));
        }
        let _ = writeln!(mtl);
    }

    let mut written = Vec::new();
    let p = dir.join(format!("{stem}.obj"));
    std::fs::write(&p, obj)?;
    written.push(p);
    if !write_materials {
        return Ok(written);
    }
    let p = dir.join(format!("{tex_stem}.mtl"));
    std::fs::write(&p, mtl)?;
    written.push(p);
    let used: std::collections::BTreeSet<usize> = scene.materials.iter().flat_map(|m| [m.base_color, m.normal]).flatten().collect();
    for i in used {
        let p = dir.join(file(i));
        std::fs::write(&p, &scene.images[i].png)?;
        written.push(p);
    }
    Ok(written)
}

/// Material names without spaces (OBJ splits on whitespace), unique by index.
pub(crate) fn material_name(name: &str, index: usize) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("M{index:02}_{clean}")
}
