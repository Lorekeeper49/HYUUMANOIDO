//! USD (`.usda`, text): meshes with UsdSkel skinning and blendshapes, and
//! UsdPreviewSurface materials reading PNG textures next to the file.
//! Metres (`metersPerUnit = 1`), Y up.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use hyuu_core::rig::quat_to_mat;

use crate::scene::{Alpha, Scene};

fn ident(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if s.chars().next().is_none_or(|c| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

fn matrix(m: [[f64; 4]; 4]) -> String {
    let rows: Vec<String> = m.iter().map(|r| format!("({}, {}, {}, {})", r[0], r[1], r[2], r[3])).collect();
    format!("( {} )", rows.join(", "))
}

fn list<T>(items: impl Iterator<Item = T>, f: impl Fn(T) -> String) -> String {
    let v: Vec<String> = items.map(f).collect();
    format!("[{}]", v.join(", "))
}

fn v3(p: [f32; 3]) -> String {
    format!("({}, {}, {})", p[0], p[1], p[2])
}

/// Writes `<stem>.usda` and, with `write_images`, its textures
/// (`<tex_stem>_<name>.png`) into `dir`.
pub fn write_usd(scene: &Scene, dir: &Path, stem: &str, tex_stem: &str, write_images: bool) -> std::io::Result<Vec<PathBuf>> {
    let root = ident(&scene.name);
    let mut o = String::new();
    let _ = writeln!(o, "#usda 1.0\n(\n    defaultPrim = \"{root}\"\n    metersPerUnit = 1\n    upAxis = \"Y\"\n    doc = \"Made with HYUUMANOIDO\"\n)\n");
    let _ = writeln!(o, "def SkelRoot \"{root}\" (\n    kind = \"component\"\n)\n{{");

    // Skeleton.
    if let Some(sk) = &scene.skeleton {
        let mut paths: Vec<String> = Vec::new();
        for b in &sk.bones {
            let p = match b.parent {
                Some(pi) => format!("{}/{}", paths[pi], ident(&b.name)),
                None => ident(&b.name),
            };
            paths.push(p);
        }
        let binds = list(0..sk.bones.len(), |i| matrix(sk.world_row_major(i)));
        let rests = list(0..sk.bones.len(), |i| {
            let (t, q) = sk.local(i);
            let m = quat_to_mat(q);
            let c = |r: usize, c: usize| m[r][c] as f64;
            matrix([
                [c(0, 0), c(1, 0), c(2, 0), 0.0],
                [c(0, 1), c(1, 1), c(2, 1), 0.0],
                [c(0, 2), c(1, 2), c(2, 2), 0.0],
                [t[0] as f64, t[1] as f64, t[2] as f64, 1.0],
            ])
        });
        let _ = writeln!(o, "    def Skeleton \"Skeleton\" (\n        prepend apiSchemas = [\"SkelBindingAPI\"]\n    )\n    {{");
        let _ = writeln!(o, "        uniform token[] joints = {}", list(paths.iter(), |p| format!("\"{p}\"")));
        let _ = writeln!(o, "        uniform matrix4d[] bindTransforms = {binds}");
        let _ = writeln!(o, "        uniform matrix4d[] restTransforms = {rests}");
        let _ = writeln!(o, "    }}\n");
    }

    // Meshes.
    for mesh in &scene.meshes {
        let name = ident(&mesh.name);
        let skinned = scene.skeleton.is_some() && !mesh.skin.is_empty();
        let schemas = if skinned { "\n    (\n        prepend apiSchemas = [\"SkelBindingAPI\", \"MaterialBindingAPI\"]\n    )" } else { "\n    (\n        prepend apiSchemas = [\"MaterialBindingAPI\"]\n    )" };
        let _ = writeln!(o, "    def Mesh \"{name}\"{schemas}\n    {{");
        let _ = writeln!(o, "        uniform token subdivisionScheme = \"none\"");
        let _ = writeln!(o, "        int[] faceVertexCounts = {}", list(0..mesh.indices.len() / 3, |_| "3".to_string()));
        let _ = writeln!(o, "        int[] faceVertexIndices = {}", list(mesh.indices.iter(), |i| i.to_string()));
        let _ = writeln!(o, "        point3f[] points = {}", list(mesh.positions.iter(), |p| v3(*p)));
        let _ = writeln!(o, "        normal3f[] normals = {} (\n            interpolation = \"vertex\"\n        )", list(mesh.normals.iter(), |p| v3(*p)));
        let _ = writeln!(o, "        texCoord2f[] primvars:st = {} (\n            interpolation = \"vertex\"\n        )", list(mesh.uvs.iter(), |uv| format!("({}, {})", uv[0], uv[1])));
        let mat = scene.materials[mesh.material].name.as_str();
        let _ = writeln!(o, "        rel material:binding = </{root}/Materials/{}>", ident(&format!("{}_{}", mat, mesh.material)));
        if skinned {
            let _ = writeln!(o, "        int[] primvars:skel:jointIndices = {} (\n            elementSize = 4\n            interpolation = \"vertex\"\n        )", list(mesh.skin.iter().flat_map(|inf| inf.iter()), |(b, w)| if *w > 0.0 { b.to_string() } else { "0".into() }));
            let _ = writeln!(o, "        float[] primvars:skel:jointWeights = {} (\n            elementSize = 4\n            interpolation = \"vertex\"\n        )", list(mesh.skin.iter().flat_map(|inf| inf.iter()), |(_, w)| w.to_string()));
            let _ = writeln!(o, "        matrix4d primvars:skel:geomBindTransform = ( (1, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (0, 0, 0, 1) )");
            let _ = writeln!(o, "        rel skel:skeleton = </{root}/Skeleton>");
            if !mesh.morphs.is_empty() {
                let _ = writeln!(o, "        uniform token[] skel:blendShapes = {}", list(mesh.morphs.iter(), |m| format!("\"{}\"", ident(&m.name))));
                let _ = writeln!(o, "        rel skel:blendShapeTargets = {}", list(mesh.morphs.iter(), |m| format!("</{root}/{name}/{}>", ident(&m.name))));
            }
        }
        for m in mesh.morphs.iter().filter(|_| skinned) {
            let _ = writeln!(o, "\n        def BlendShape \"{}\"\n        {{", ident(&m.name));
            let _ = writeln!(o, "            uniform vector3f[] offsets = {}", list(m.deltas.iter(), |d| v3(d.1)));
            let _ = writeln!(o, "            uniform int[] pointIndices = {}", list(m.deltas.iter(), |d| d.0.to_string()));
            let _ = writeln!(o, "        }}");
        }
        let _ = writeln!(o, "    }}\n");
    }

    // Materials.
    let file = |i: usize| format!("{tex_stem}_{}.png", scene.images[i].name);
    let _ = writeln!(o, "    def Scope \"Materials\"\n    {{");
    for (i, m) in scene.materials.iter().enumerate() {
        let mname = ident(&format!("{}_{}", m.name, i));
        let path = format!("/{root}/Materials/{mname}");
        let _ = writeln!(o, "        def Material \"{mname}\"\n        {{");
        let _ = writeln!(o, "            token outputs:surface.connect = <{path}/Surface.outputs:surface>");
        let _ = writeln!(o, "            def Shader \"Surface\"\n            {{\n                uniform token info:id = \"UsdPreviewSurface\"");
        if m.is_cloth && m.orm.is_some() {
            let _ = writeln!(o, "                float inputs:metallic.connect = <{path}/Orm.outputs:b>");
        } else {
            let _ = writeln!(o, "                float inputs:metallic = {}", m.metalness);
        }
        match m.base_color {
            Some(_) => {
                let _ = writeln!(o, "                color3f inputs:diffuseColor.connect = <{path}/Color.outputs:rgb>");
            }
            None => {
                let _ = writeln!(o, "                color3f inputs:diffuseColor = ({}, {}, {})", m.base_factor[0], m.base_factor[1], m.base_factor[2]);
            }
        }
        if m.alpha != Alpha::Opaque && m.base_color.is_some() {
            let _ = writeln!(o, "                float inputs:opacity.connect = <{path}/Color.outputs:a>");
            if m.alpha == Alpha::Mask {
                let _ = writeln!(o, "                float inputs:opacityThreshold = 0.5");
            }
        }
        match m.orm {
            Some(_) => {
                let _ = writeln!(o, "                float inputs:roughness.connect = <{path}/Orm.outputs:g>");
                let _ = writeln!(o, "                float inputs:occlusion.connect = <{path}/Orm.outputs:r>");
            }
            None => {
                let _ = writeln!(o, "                float inputs:roughness = {}", m.roughness);
            }
        }
        if m.normal.is_some() {
            let _ = writeln!(o, "                normal3f inputs:normal.connect = <{path}/Normal.outputs:rgb>");
        }
        let _ = writeln!(o, "                token outputs:surface\n            }}");
        let _ = writeln!(o, "            def Shader \"St\"\n            {{\n                uniform token info:id = \"UsdPrimvarReader_float2\"\n                string inputs:varname = \"st\"\n                float2 outputs:result\n            }}");
        let tex = |o: &mut String, shader: &str, img: usize, color_space: &str, extra: &str| {
            let _ = writeln!(
                o,
                "            def Shader \"{shader}\"\n            {{\n                uniform token info:id = \"UsdUVTexture\"\n                asset inputs:file = @{}@\n                token inputs:sourceColorSpace = \"{color_space}\"\n                float2 inputs:st.connect = <{path}/St.outputs:result>\n                token inputs:wrapS = \"repeat\"\n                token inputs:wrapT = \"repeat\"\n{extra}                float3 outputs:rgb\n                float outputs:a\n                float outputs:r\n                float outputs:g\n                float outputs:b\n            }}",
                file(img)
            );
        };
        if let Some(t) = m.base_color {
            let f = m.base_factor;
            let tint = if f == [1.0; 4] { String::new() } else { format!("                float4 inputs:scale = ({}, {}, {}, {})\n", f[0], f[1], f[2], f[3]) };
            tex(&mut o, "Color", t, "sRGB", &tint);
        }
        if let Some(t) = m.orm {
            tex(&mut o, "Orm", t, "raw", "");
        }
        if let Some(t) = m.normal {
            tex(&mut o, "Normal", t, "raw", "                float4 inputs:scale = (2, 2, 2, 1)\n                float4 inputs:bias = (-1, -1, -1, 0)\n");
        }
        let _ = writeln!(o, "        }}");
    }
    let _ = writeln!(o, "    }}\n}}");

    let mut written = Vec::new();
    let p = dir.join(format!("{stem}.usda"));
    std::fs::write(&p, o)?;
    written.push(p);
    let used: std::collections::BTreeSet<usize> = scene.materials.iter().flat_map(|m| [m.base_color, m.normal, m.orm]).flatten().collect();
    for i in used.into_iter().filter(|_| write_images) {
        let p = dir.join(file(i));
        std::fs::write(&p, &scene.images[i].png)?;
        written.push(p);
    }
    Ok(written)
}
