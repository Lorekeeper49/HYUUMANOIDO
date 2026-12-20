//! Imports MakeHuman's CC0 "system assets" pack: eyes, eyebrows, eyelashes,
//! teeth, tongue and hair meshes (with their `.mhclo` fitting data), plus the
//! reference skins used to build the skin detail maps.
//!
//! Only data files are read. Formats are parsed by our own code from their
//! documented layout.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::Command;

use hyuu_core::assets::{
    AlphaMode, EyeAssets, Fit, IrisDisc, PartAsset, PartKind, PartMaterial, PartRender, ScaleRef, SkinAssets, SkinDetail, Texture, Tint,
};
use image::{imageops::FilterType, DynamicImage, GrayAlphaImage, GrayImage, ImageFormat, RgbImage, RgbaImage};
use sha2::{Digest, Sha256};

use crate::{Result, DM_TO_M};

pub const URL: &str = "https://files.makehumancommunity.org/asset_packs/makehuman_system_assets/makehuman_system_assets_cc0.zip";
pub const SHA256: &str = "b542127a8e25547c7c29c19f2d1d2adb9a664c80396ecd694095dbc8028a0107";
pub const FILE_NAME: &str = "makehuman_system_assets_cc0.zip";

/// (kind, folder in the zip, display name)
const PARTS: &[(PartKind, &str, &str)] = &[
    (PartKind::Eyes, "eyes/high-poly", "Eyes"),
    (PartKind::Teeth, "teeth/teeth_base", "Teeth"),
    (PartKind::Tongue, "tongue/tongue01", "Tongue"),
    (PartKind::Eyelashes, "eyelashes/eyelashes01", "Natural"),
    (PartKind::Eyelashes, "eyelashes/eyelashes02", "Full"),
    (PartKind::Eyelashes, "eyelashes/eyelashes03", "Long"),
    (PartKind::Eyelashes, "eyelashes/eyelashes04", "Short"),
    (PartKind::Eyebrows, "eyebrows/eyebrow001", "Natural"),
    (PartKind::Eyebrows, "eyebrows/eyebrow002", "Soft"),
    (PartKind::Eyebrows, "eyebrows/eyebrow003", "Arched"),
    (PartKind::Eyebrows, "eyebrows/eyebrow004", "Straight"),
    (PartKind::Eyebrows, "eyebrows/eyebrow005", "Thin arch"),
    (PartKind::Eyebrows, "eyebrows/eyebrow006", "Thin"),
    (PartKind::Eyebrows, "eyebrows/eyebrow007", "Very thin"),
    (PartKind::Eyebrows, "eyebrows/eyebrow008", "Bushy"),
    (PartKind::Eyebrows, "eyebrows/eyebrow009", "Thick"),
    (PartKind::Eyebrows, "eyebrows/eyebrow010", "Angled"),
    (PartKind::Eyebrows, "eyebrows/eyebrow011", "Sparse"),
    (PartKind::Eyebrows, "eyebrows/eyebrow012", "Heavy"),
    (PartKind::Hair, "hair/short01", "Short crop"),
    (PartKind::Hair, "hair/short02", "Short"),
    (PartKind::Hair, "hair/short03", "Short swept"),
    (PartKind::Hair, "hair/short04", "Short spiky"),
    (PartKind::Hair, "hair/bob01", "Bob"),
    (PartKind::Hair, "hair/bob02", "Long bob"),
    (PartKind::Hair, "hair/long01", "Long"),
    (PartKind::Hair, "hair/ponytail01", "Ponytail"),
    (PartKind::Hair, "hair/braid01", "Braid"),
    (PartKind::Hair, "hair/afro01", "Afro"),
];

/// MakeHuman's CC0 clothes: (folder in the zip, display name). Names
/// describe the look; four tees carry the MakeHuman logo, and say so.
const CLOTHES: &[(&str, &str)] = &[
    ("clothes/male_casualsuit01", "Denim shirt and jeans"),
    ("clothes/male_casualsuit02", "Logo long-sleeve and jeans"),
    ("clothes/male_casualsuit03", "Striped shirt and jeans"),
    ("clothes/male_casualsuit04", "Logo tee and jeans"),
    ("clothes/male_casualsuit05", "Padded jacket and jeans"),
    ("clothes/male_casualsuit06", "White tee and jeans"),
    ("clothes/male_elegantsuit01", "Business suit"),
    ("clothes/male_worksuit01", "Overalls and tee"),
    ("clothes/female_casualsuit01", "Fitted logo tee and jeans"),
    ("clothes/female_casualsuit02", "Logo tee and denim shorts"),
    ("clothes/female_elegantsuit01", "Striped blouse and skirt"),
    ("clothes/female_sportsuit01", "Crop top and track trousers"),
    ("clothes/shoes01", "Leather shoes and socks"),
    ("clothes/shoes02", "Grey trainers and socks"),
    ("clothes/shoes03", "Black boots"),
    ("clothes/shoes04", "Dress shoes and socks"),
    ("clothes/shoes05", "White trainers and socks"),
    ("clothes/shoes06", "Blue trainers and socks"),
    ("clothes/fedora01", "Fedora"),
    ("clothes/fedora_cocked", "Fedora, tilted"),
];

/// Reference skins for the detail maps: (file, sex 0 female .. 1 male, age).
const SKINS: &[(&str, f32, f32)] = &[
    ("skins/young_caucasian_female/young_lightskinned_female_diffuse.png", 0.0, 25.0),
    ("skins/young_caucasian_male/young_lightskinned_male_diffuse.png", 1.0, 25.0),
    ("skins/old_caucasian_female/old_lightskinned_female_diffuse.png", 0.0, 70.0),
    ("skins/old_caucasian_male/old_lightskinned_male_diffuse.png", 1.0, 70.0),
];
const SKIN_SIZE: u32 = 1024;
const EYE_TEXTURE: &str = "eyes/materials/brown_eye.png";

pub struct Imported {
    pub parts: Vec<PartAsset>,
    pub skin: SkinAssets,
    pub eye: EyeAssets,
    pub textures: Vec<Texture>,
    pub provenance: String,
}

pub fn fetch(dest: &Path) -> Result<()> {
    if dest.is_file() {
        return Ok(());
    }
    let dir = dest.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    println!("downloading MakeHuman system assets (267 MB) from {URL}");
    let partial = dir.join(format!("{FILE_NAME}.part"));
    let status = Command::new("curl")
        .args(["-L", "--fail", "--progress-bar", "-o"])
        .arg(&partial)
        .arg(URL)
        .status()
        .map_err(|e| format!("could not run curl: {e}"))?;
    if !status.success() {
        return Err("download failed".into());
    }
    fs::rename(&partial, dest).map_err(|e| e.to_string())
}

fn sha256_hex(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

struct Zip(zip::ZipArchive<fs::File>);

impl Zip {
    fn bytes(&mut self, name: &str) -> Result<Vec<u8>> {
        let mut f = self.0.by_name(name).map_err(|e| format!("{name}: {e}"))?;
        let mut out = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut out).map_err(|e| format!("{name}: {e}"))?;
        Ok(out)
    }
    fn text(&mut self, name: &str) -> Result<String> {
        String::from_utf8(self.bytes(name)?).map_err(|_| format!("{name}: not UTF-8"))
    }
    fn image(&mut self, name: &str) -> Result<DynamicImage> {
        image::load_from_memory_with_format(&self.bytes(name)?, ImageFormat::Png).map_err(|e| format!("{name}: {e}"))
    }
}

/// Body UV triangles (v up), for rasterizing in texture space.
pub type UvTriangles = Vec<[[f32; 2]; 3]>;

pub fn import(zip_path: &Path, base_vertex_count: u32, body_uv_tris: &UvTriangles) -> Result<Imported> {
    let hash = sha256_hex(zip_path)?;
    if hash != SHA256 {
        return Err(format!("{} has SHA-256 {hash}, expected {SHA256}; delete it and re-run with --fetch", zip_path.display()));
    }
    let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = Zip(zip::ZipArchive::new(file).map_err(|e| e.to_string())?);

    // Every asset we use must be listed as CC0 in the pack manifest and say so in its own files.
    let manifest: serde_json::Value = serde_json::from_str(&zip.text("packs/makehuman_system_assets.json")?).map_err(|e| e.to_string())?;
    let licence_of = |name: &str| manifest.get(name).and_then(|a| a.get("license")).and_then(|l| l.as_str()).unwrap_or("").to_string();

    let mut textures = Vec::new();
    let mut parts = Vec::new();
    let mut eye = EyeAssets::default();

    for &(kind, folder, display) in PARTS {
        let id = folder.rsplit('/').next().unwrap();
        if licence_of(id) != "CC0" {
            return Err(format!("{id} is not listed as CC0 in the pack manifest; not importing"));
        }
        let mhclo_name = format!("{folder}/{id}.mhclo");
        let mhclo_text = zip.text(&mhclo_name)?;
        if !mhclo_text.contains("CC0") {
            return Err(format!("{mhclo_name} does not state CC0; not importing"));
        }
        let clo = parse_mhclo(&mhclo_text, base_vertex_count).map_err(|e| format!("{mhclo_name}: {e}"))?;
        let obj = parse_part_obj(&zip.text(&format!("{folder}/{}", clo.obj_file))?).map_err(|e| format!("{folder}/{}: {e}", clo.obj_file))?;
        if obj.vertex_count != clo.fit.len() {
            return Err(format!("{mhclo_name}: {} fitting lines for {} vertices", clo.fit.len(), obj.vertex_count));
        }

        let mat_path = clo.material.as_ref().map(|m| resolve(folder, m)).ok_or_else(|| format!("{mhclo_name}: no material"))?;
        let mhmat = if kind == PartKind::Eyes { String::new() } else { zip.text(&mat_path)? };
        if kind != PartKind::Eyes && !mhmat.contains("CC0") {
            return Err(format!("{mat_path} does not state CC0; not importing"));
        }
        let mat_dir = mat_path.rsplit_once('/').map_or("", |(d, _)| d);
        let key = |k: &str| mhmat.lines().find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_string()));
        let tex_name = format!("{kind:?}/{id}").to_lowercase();

        let (tint, tint_mean, alpha, double_sided, roughness) = match kind {
            PartKind::Eyes => {
                eye = eye_assets(&mut zip, &obj)?;
                textures.extend(eye_textures(&mut zip, &eye)?);
                // The cornea shell maps to the texture's transparent corner: cut it out.
                (Tint::Eye, 1.0, AlphaMode::Clip, false, 0.15)
            }
            PartKind::Hair | PartKind::Eyebrows | PartKind::Eyelashes => {
                let file = key("diffuseTexture").ok_or_else(|| format!("{mat_path}: no diffuseTexture"))?;
                let img = zip.image(&resolve(mat_dir, &file))?;
                let max = if kind == PartKind::Hair { 1024 } else { 512 };
                let (png, mean) = grey_alpha(img, max);
                textures.push(Texture { name: tex_name.clone(), png });
                let rough = if kind == PartKind::Hair { 0.55 } else { 0.8 };
                (Tint::Hair, mean, AlphaMode::Clip, true, rough)
            }
            PartKind::Clothing => return Err("clothes are imported separately".into()),
            PartKind::Teeth | PartKind::Tongue => {
                let file = key("diffuseTexture").ok_or_else(|| format!("{mat_path}: no diffuseTexture"))?;
                let img = zip.image(&resolve(mat_dir, &file))?.to_rgb8();
                let img = DynamicImage::ImageRgb8(img).resize(512, 512, FilterType::Triangle);
                textures.push(Texture { name: tex_name.clone(), png: png_bytes(&img) });
                (Tint::None, 1.0, AlphaMode::Opaque, false, if kind == PartKind::Teeth { 0.25 } else { 0.4 })
            }
        };

        let tags = clo.tags.iter().map(|t| t.to_lowercase()).filter(|t| t != "makehuman™").collect();
        parts.push(PartAsset {
            id: id.to_string(),
            kind,
            name: display.to_string(),
            tags,
            fit: clo.fit,
            scale: clo.scale,
            render: obj.render,
            material: PartMaterial {
                texture: if kind == PartKind::Eyes { Some(eye.texture.clone()) } else { Some(tex_name) },
                normal_texture: None,
                tint,
                tint_mean,
                alpha,
                double_sided,
                roughness,
                z_depth: clo.z_depth,
            },
            hides: vec![],
        });
    }

    let all_names: Vec<String> = (0..zip.0.len()).filter_map(|i| zip.0.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string()))).collect();
    for &(folder, display) in CLOTHES {
        let id = folder.rsplit('/').next().unwrap();
        if licence_of(id) != "CC0" {
            return Err(format!("{id} is not listed as CC0 in the pack manifest; not importing"));
        }
        let mhclo_name = all_names
            .iter()
            .find(|n| n.starts_with(&format!("{folder}/")) && n.ends_with(".mhclo"))
            .cloned()
            .ok_or_else(|| format!("{folder}: no .mhclo"))?;
        let mhclo_text = zip.text(&mhclo_name)?;
        if !mhclo_text.contains("CC0") {
            return Err(format!("{mhclo_name} does not state CC0; not importing"));
        }
        let clo = parse_mhclo(&mhclo_text, base_vertex_count).map_err(|e| format!("{mhclo_name}: {e}"))?;
        let obj = parse_part_obj(&zip.text(&format!("{folder}/{}", clo.obj_file))?).map_err(|e| format!("{folder}/{}: {e}", clo.obj_file))?;
        if obj.vertex_count != clo.fit.len() {
            return Err(format!("{mhclo_name}: {} fitting lines for {} vertices", clo.fit.len(), obj.vertex_count));
        }
        let mat_path = clo.material.as_ref().map(|m| resolve(folder, m)).ok_or_else(|| format!("{mhclo_name}: no material"))?;
        let mhmat = zip.text(&mat_path)?;
        if !mhmat.contains("CC0") {
            return Err(format!("{mat_path} does not state CC0; not importing"));
        }
        let mat_dir = mat_path.rsplit_once('/').map_or("", |(d, _)| d);
        let key = |k: &str| mhmat.lines().find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_string()));
        let tags: Vec<String> = clo.tags.iter().map(|t| t.to_lowercase()).filter(|t| t != "makehuman™").collect();
        let small = tags.iter().any(|t| t == "shoes" || t == "hats");
        let (color_max, normal_max) = if small { (512, 256) } else { (1024, 512) };
        let tex_name = format!("clothing/{id}");
        let file = key("diffuseTexture").ok_or_else(|| format!("{mat_path}: no diffuseTexture"))?;
        let img = zip.image(&resolve(mat_dir, &file))?;
        let img = if img.width() > color_max { img.resize(color_max, color_max, FilterType::Triangle) } else { img };
        let rgba = img.to_rgba8();
        let cutout = rgba.pixels().filter(|p| p[3] < 128).count() * 200 > rgba.pixels().len();
        let color_png = if cutout { png_bytes(&DynamicImage::ImageRgba8(rgba)) } else { png_bytes(&DynamicImage::ImageRgb8(img.to_rgb8())) };
        textures.push(Texture { name: tex_name.clone(), png: color_png });
        let normal_texture = match key("normalmapTexture") {
            Some(nf) => {
                let n = zip.image(&resolve(mat_dir, &nf))?;
                let n = if n.width() > normal_max { n.resize(normal_max, normal_max, FilterType::Triangle) } else { n };
                let name = format!("{tex_name}-normal");
                textures.push(Texture { name: name.clone(), png: png_bytes(&DynamicImage::ImageRgb8(n.to_rgb8())) });
                Some(name)
            }
            None => None,
        };
        parts.push(PartAsset {
            id: id.to_string(),
            kind: PartKind::Clothing,
            name: display.to_string(),
            tags,
            fit: clo.fit,
            scale: clo.scale,
            render: obj.render,
            material: PartMaterial {
                texture: Some(tex_name),
                normal_texture,
                tint: Tint::None,
                tint_mean: 1.0,
                alpha: if cutout { AlphaMode::Clip } else { AlphaMode::Opaque },
                double_sided: cutout,
                roughness: if small { 0.55 } else { 0.8 },
                z_depth: clo.z_depth,
            },
            hides: clo.delete_verts,
        });
    }

    let mut skin = SkinAssets::default();
    let coverage = rasterize_coverage(body_uv_tris, SKIN_SIZE);
    for &(file, sex, age) in SKINS {
        let folder = file.split('/').nth(1).unwrap();
        if licence_of(folder) != "CC0" {
            return Err(format!("{folder} is not listed as CC0 in the pack manifest; not importing"));
        }
        let img = zip.image(file)?.to_rgb8();
        let detail = detail_map(&img, &coverage, SKIN_SIZE);
        let name = format!("skin/detail-{folder}");
        textures.push(Texture { name: name.clone(), png: png_bytes(&DynamicImage::ImageRgb8(detail)) });
        skin.detail.push(SkinDetail { sex, age_years: age, texture: name });
    }

    let provenance = format!("MakeHuman system assets (CC0 1.0), {URL}, SHA-256 {SHA256}");
    Ok(Imported { parts, skin, eye, textures, provenance })
}

fn resolve(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

struct Mhclo {
    obj_file: String,
    material: Option<String>,
    tags: Vec<String>,
    scale: [ScaleRef; 3],
    z_depth: u8,
    fit: Vec<Fit>,
    /// Body vertices the garment hides (MakeHuman's `delete_verts`), sorted.
    delete_verts: Vec<u32>,
}

fn parse_mhclo(text: &str, n: u32) -> Result<Mhclo> {
    let mut obj_file = None;
    let mut material = None;
    let mut tags = Vec::new();
    let mut scale: [Option<ScaleRef>; 3] = [None; 3];
    let mut z_depth = 50u8;
    let mut fit = Vec::new();
    let mut in_verts = false;
    let mut in_delete = false;
    let mut delete_verts = Vec::new();
    for (ln, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let err = |m: &str| format!("line {}: {m}", ln + 1);
        let first = line.split_whitespace().next().unwrap();
        if in_verts && first.parse::<f64>().is_ok() {
            let nums: Vec<&str> = line.split_whitespace().collect();
            let idx = |s: &str| -> Result<u32> {
                let v: u32 = s.parse().map_err(|_| err("bad vertex index"))?;
                if v >= n { Err(err("vertex index past the base mesh")) } else { Ok(v) }
            };
            let f = |s: &str| -> Result<f32> { s.parse().map_err(|_| err("bad number")) };
            match nums.len() {
                1 => fit.push(Fit::Vertex(idx(nums[0])?)),
                9 => fit.push(Fit::Triangle {
                    v: [idx(nums[0])?, idx(nums[1])?, idx(nums[2])?],
                    w: [f(nums[3])?, f(nums[4])?, f(nums[5])?],
                    offset: [f(nums[6])? * DM_TO_M, f(nums[7])? * DM_TO_M, f(nums[8])? * DM_TO_M],
                }),
                _ => return Err(err("expected 1 or 9 numbers")),
            }
            continue;
        }
        if first.parse::<f64>().is_ok() {
            if in_delete {
                // Vertex numbers and ranges: "12 15 - 20 31".
                let toks: Vec<&str> = line.split_whitespace().collect();
                let mut i = 0;
                while i < toks.len() {
                    let a: u32 = toks[i].parse().map_err(|_| err("bad delete_verts entry"))?;
                    if toks.get(i + 1) == Some(&"-") {
                        let b: u32 = toks.get(i + 2).and_then(|t| t.parse().ok()).ok_or_else(|| err("bad delete_verts range"))?;
                        if b >= n || a > b {
                            return Err(err("delete_verts range past the base mesh"));
                        }
                        delete_verts.extend(a..=b);
                        i += 3;
                    } else {
                        if a >= n {
                            return Err(err("delete_verts entry past the base mesh"));
                        }
                        delete_verts.push(a);
                        i += 1;
                    }
                }
            }
            continue;
        }
        let rest = line[first.len()..].trim();
        match first {
            "delete_verts" => {
                in_verts = false;
                in_delete = true;
            }
            "obj_file" => obj_file = Some(rest.to_string()),
            "material" => material = Some(rest.to_string()),
            "tag" => tags.push(rest.to_string()),
            "z_depth" => z_depth = rest.parse().map_err(|_| err("bad z_depth"))?,
            "verts" => {
                if rest != "0" {
                    return Err(err("only \"verts 0\" is supported"));
                }
                in_verts = true;
            }
            "x_scale" | "y_scale" | "z_scale" => {
                let v: Vec<&str> = rest.split_whitespace().collect();
                if v.len() != 3 {
                    return Err(err("scale needs 3 values"));
                }
                let a: u32 = v[0].parse().map_err(|_| err("bad index"))?;
                let b: u32 = v[1].parse().map_err(|_| err("bad index"))?;
                let r: f32 = v[2].parse().map_err(|_| err("bad number"))?;
                if a >= n || b >= n || r <= 0.0 {
                    return Err(err("bad scale reference"));
                }
                let axis = match first {
                    "x_scale" => 0,
                    "y_scale" => 1,
                    _ => 2,
                };
                scale[axis] = Some(ScaleRef { a, b, reference: r * DM_TO_M });
            }
            _ => {}
        }
    }
    let [Some(x), Some(y), Some(z)] = scale else { return Err("missing x_scale/y_scale/z_scale".into()) };
    delete_verts.sort_unstable();
    delete_verts.dedup();
    Ok(Mhclo { obj_file: obj_file.ok_or("no obj_file")?, material, tags, scale: [x, y, z], z_depth, fit, delete_verts })
}

struct PartObj {
    vertex_count: usize,
    /// Part-vertex positions as stored in the file (metres), used only to tell the eyes apart.
    positions: Vec<[f32; 3]>,
    render: PartRender,
}

fn parse_part_obj(text: &str) -> Result<PartObj> {
    let mut positions = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut render = PartRender { source_vertex: vec![], uvs: vec![], indices: vec![] };
    let mut seen: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for (ln, line) in text.lines().enumerate() {
        let mut it = line.split_whitespace();
        let err = |m: &str| format!("line {}: {m}", ln + 1);
        match it.next() {
            Some("v") => {
                let v: Vec<f32> = it.take(3).map(|s| s.parse().map_err(|_| err("bad number"))).collect::<Result<_>>()?;
                if v.len() != 3 {
                    return Err(err("vertex needs 3 numbers"));
                }
                positions.push([v[0] * DM_TO_M, v[1] * DM_TO_M, v[2] * DM_TO_M]);
            }
            Some("vt") => {
                let v: Vec<f32> = it.take(2).map(|s| s.parse().map_err(|_| err("bad number"))).collect::<Result<_>>()?;
                if v.len() != 2 {
                    return Err(err("UV needs 2 numbers"));
                }
                uvs.push([v[0], v[1]]);
            }
            Some("f") => {
                let mut ids = Vec::with_capacity(4);
                for c in it {
                    let mut p = c.split('/');
                    let v: u32 = p.next().and_then(|s| s.parse().ok()).ok_or_else(|| err("bad face"))?;
                    let t: u32 = p.next().and_then(|s| s.parse().ok()).ok_or_else(|| err("face without UV"))?;
                    if v == 0 || t == 0 || v as usize > positions.len() || t as usize > uvs.len() {
                        return Err(err("face index out of range"));
                    }
                    let key = (v - 1, t - 1);
                    let id = *seen.entry(key).or_insert_with(|| {
                        render.source_vertex.push(key.0);
                        render.uvs.push(uvs[key.1 as usize]);
                        (render.source_vertex.len() - 1) as u32
                    });
                    ids.push(id);
                }
                if ids.len() < 3 {
                    return Err(err("face with fewer than 3 corners"));
                }
                for k in 1..ids.len() - 1 {
                    render.indices.extend_from_slice(&[ids[0], ids[k], ids[k + 1]]);
                }
            }
            _ => {}
        }
    }
    Ok(PartObj { vertex_count: positions.len(), positions, render })
}

fn png_bytes(img: &DynamicImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).expect("PNG encodes");
    out.into_inner()
}

fn luminance(p: [u8; 3]) -> f32 {
    (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0
}

/// Hair-like textures become grey + alpha so any hair colour can tint them.
/// Brightness is stretched so the 98th percentile is white. Returns the PNG
/// and the mean brightness of the opaque pixels.
fn grey_alpha(img: DynamicImage, max: u32) -> (Vec<u8>, f32) {
    let img = if img.width() > max { img.resize(max, max, FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    let mut lums: Vec<f32> = rgba.pixels().filter(|p| p[3] > 127).map(|p| luminance([p[0], p[1], p[2]])).collect();
    lums.sort_by(f32::total_cmp);
    let top = lums.get(lums.len() * 98 / 100).copied().unwrap_or(1.0).max(0.05);
    let mut sum = 0.0;
    let out = GrayAlphaImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y);
        let l = (luminance([p[0], p[1], p[2]]) / top).min(1.0);
        image::LumaA([(l * 255.0).round() as u8, p[3]])
    });
    for p in out.pixels().filter(|p| p[1] > 127) {
        sum += p[0] as f32 / 255.0;
    }
    let count = out.pixels().filter(|p| p[1] > 127).count().max(1);
    (png_bytes(&DynamicImage::ImageLumaA8(out)), sum / count as f32)
}

/// Finds the two iris discs in the eye texture and which eye each belongs to.
fn eye_assets(zip: &mut Zip, obj: &PartObj) -> Result<EyeAssets> {
    let img = zip.image(EYE_TEXTURE)?.to_rgba8();
    let (w, h) = (img.width() as f32, img.height() as f32);
    // Pupils: the darkest pixels, split by the diagonal between the two eyeballs.
    let mut acc = [[0f64; 3]; 2];
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 200 && luminance([p[0], p[1], p[2]]) < 0.08 {
            let k = usize::from(x as f32 / w > y as f32 / h);
            acc[k][0] += x as f64;
            acc[k][1] += y as f64;
            acc[k][2] += 1.0;
        }
    }
    let mut irises = Vec::new();
    for a in acc {
        if a[2] < 50.0 {
            return Err("could not find the pupils in the eye texture".into());
        }
        let (cx, cy) = ((a[0] / a[2]) as f32, (a[1] / a[2]) as f32);
        // Iris edge: where colour saturation falls to halfway between iris and sclera.
        let ring = |r: f32| -> f32 {
            let mut s = 0.0;
            for k in 0..64 {
                let t = k as f32 / 64.0 * std::f32::consts::TAU;
                let p = img.get_pixel(((cx + r * t.cos()).clamp(0.0, w - 1.0)) as u32, ((cy + r * t.sin()).clamp(0.0, h - 1.0)) as u32);
                let (mx, mn) = (p[0].max(p[1]).max(p[2]) as f32, p[0].min(p[1]).min(p[2]) as f32);
                s += if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
            }
            s / 64.0
        };
        let iris_sat = (0..20).map(|i| ring((0.05 + 0.002 * i as f32) * w)).fold(0.0, f32::max);
        let sclera_sat = ring(0.2 * w);
        let mut radius = 0.0;
        let mut r = 0.09 * w;
        while r < 0.2 * w {
            if ring(r) < (iris_sat + sclera_sat) / 2.0 {
                radius = r;
                break;
            }
            r += 1.0;
        }
        if radius == 0.0 {
            return Err("could not find the iris edge in the eye texture".into());
        }
        // Which eye: average x of the mesh vertices mapped inside this disc (+x = character's left).
        let (cu, cv, ru) = (cx / w, 1.0 - cy / h, radius / w);
        let mut sx = 0.0;
        for (ri, uv) in obj.render.uvs.iter().enumerate() {
            if (uv[0] - cu).hypot(uv[1] - cv) < ru {
                sx += obj.positions[obj.render.source_vertex[ri] as usize][0];
            }
        }
        irises.push(IrisDisc { center: [cu, cv], radius: ru, left: sx > 0.0 });
    }
    if irises[0].left == irises[1].left {
        return Err("both iris discs map to the same eye".into());
    }
    Ok(EyeAssets { texture: "eyes/base".into(), iris_mask: "eyes/iris-mask".into(), irises })
}

/// The eye texture with the irises turned grey (mean 0.5), and the iris mask.
fn eye_textures(zip: &mut Zip, eye: &EyeAssets) -> Result<Vec<Texture>> {
    let img = zip.image(EYE_TEXTURE)?.to_rgba8();
    let (w, h) = (img.width() as f32, img.height() as f32);
    let mask = GrayImage::from_fn(img.width(), img.height(), |x, y| {
        let (u, v) = ((x as f32 + 0.5) / w, 1.0 - (y as f32 + 0.5) / h);
        let m = eye
            .irises
            .iter()
            .map(|d| {
                let dist = (u - d.center[0]).hypot(v - d.center[1]);
                let edge = 3.0 / w;
                1.0 - ((dist - (d.radius - edge)) / (2.0 * edge)).clamp(0.0, 1.0)
            })
            .fold(0.0, f32::max);
        image::Luma([(m * 255.0).round() as u8])
    });
    let (mut sum, mut count) = (0.0, 0.0);
    for (x, y, p) in img.enumerate_pixels() {
        if mask.get_pixel(x, y)[0] > 250 {
            let l = luminance([p[0], p[1], p[2]]);
            if l > 0.08 {
                sum += l;
                count += 1.0;
            }
        }
    }
    let mean = if count > 0.0 { sum / count } else { 0.3 };
    let base = RgbaImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y);
        let m = mask.get_pixel(x, y)[0] as f32 / 255.0;
        let g = (luminance([p[0], p[1], p[2]]) / mean * 0.5 * 255.0).min(255.0);
        let mix = |c: u8| (c as f32 * (1.0 - m) + g * m).round() as u8;
        image::Rgba([mix(p[0]), mix(p[1]), mix(p[2]), p[3]])
    });
    Ok(vec![
        Texture { name: eye.texture.clone(), png: png_bytes(&DynamicImage::ImageRgba8(base)) },
        Texture { name: eye.iris_mask.clone(), png: png_bytes(&DynamicImage::ImageLuma8(mask)) },
    ])
}

/// Which texels of a `size` x `size` texture the body UV triangles cover (row 0 = top).
pub fn rasterize_coverage(tris: &UvTriangles, size: u32) -> Vec<bool> {
    let mut cov = vec![false; (size * size) as usize];
    let s = size as f32;
    for t in tris {
        let p: Vec<[f32; 2]> = t.iter().map(|uv| [uv[0] * s, (1.0 - uv[1]) * s]).collect();
        let (x0, x1) = (p.iter().map(|q| q[0]).fold(f32::MAX, f32::min), p.iter().map(|q| q[0]).fold(f32::MIN, f32::max));
        let (y0, y1) = (p.iter().map(|q| q[1]).fold(f32::MAX, f32::min), p.iter().map(|q| q[1]).fold(f32::MIN, f32::max));
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 1e-9 {
            continue;
        }
        for y in (y0.floor().max(0.0) as u32)..=(y1.ceil().min(s - 1.0) as u32) {
            for x in (x0.floor().max(0.0) as u32)..=(x1.ceil().min(s - 1.0) as u32) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let e = |a: [f32; 2], b: [f32; 2]| ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / area;
                let (w0, w1, w2) = (e(p[1], p[2]), e(p[2], p[0]), e(p[0], p[1]));
                // A small margin so texels on shared edges count.
                if w0 >= -0.02 && w1 >= -0.02 && w2 >= -0.02 {
                    cov[(y * size + x) as usize] = true;
                }
            }
        }
    }
    cov
}

/// A detail map: the reference skin divided by a wide, coverage-aware blur of
/// itself. That keeps features (lips, nipples, nails, pores, wrinkles, age
/// spots) as colour multipliers and drops the reference's own skin tone.
fn detail_map(img: &RgbImage, coverage: &[bool], size: u32) -> RgbImage {
    let img = DynamicImage::ImageRgb8(img.clone()).resize_exact(size, size, FilterType::Triangle).to_rgb8();
    let n = (size * size) as usize;
    let mut col = vec![[0f32; 3]; n];
    let mut wt = vec![0f32; n];
    for (i, p) in img.pixels().enumerate() {
        if coverage[i] {
            col[i] = [p[0] as f32, p[1] as f32, p[2] as f32];
            wt[i] = 1.0;
        }
    }
    let sigma = size as f32 / 64.0;
    let blurred_col = blur(&col, size, sigma);
    let blurred_wt = blur(&wt.iter().map(|&w| [w, 0.0, 0.0]).collect::<Vec<_>>(), size, sigma);
    RgbImage::from_fn(size, size, |x, y| {
        let i = (y * size + x) as usize;
        if !coverage[i] || blurred_wt[i][0] < 1e-3 {
            return image::Rgb([128, 128, 128]);
        }
        let mut out = [128u8; 3];
        for c in 0..3 {
            let avg = blurred_col[i][c] / blurred_wt[i][0];
            let ratio = if avg > 1.0 { col[i][c] / avg } else { 1.0 };
            out[c] = (ratio * 128.0).round().clamp(0.0, 255.0) as u8;
        }
        image::Rgb(out)
    })
}

/// Separable Gaussian blur.
fn blur(data: &[[f32; 3]], size: u32, sigma: f32) -> Vec<[f32; 3]> {
    let r = (sigma * 3.0).ceil() as i32;
    let kernel: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let s = size as i32;
    let pass = |src: &[[f32; 3]], horizontal: bool| -> Vec<[f32; 3]> {
        let mut out = vec![[0f32; 3]; src.len()];
        for y in 0..s {
            for x in 0..s {
                let mut acc = [0f32; 3];
                for (k, &kw) in kernel.iter().enumerate() {
                    let d = k as i32 - r;
                    let (sx, sy) = if horizontal { (x + d, y) } else { (x, y + d) };
                    if sx < 0 || sy < 0 || sx >= s || sy >= s {
                        continue;
                    }
                    let v = src[(sy * s + sx) as usize];
                    acc[0] += v[0] * kw;
                    acc[1] += v[1] * kw;
                    acc[2] += v[2] * kw;
                }
                out[(y * s + x) as usize] = acc;
            }
        }
        out
    };
    pass(&pass(data, true), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mhclo_parsing() {
        let text = "# CC0\nobj_file x.obj\ntag Hair\nx_scale 1 2 1.5\ny_scale 1 2 1.5\nz_scale 1 2 1.5\nz_depth 5\nverts 0\nmaterial m.mhmat\n3\n 0 1 2 0.2 0.3 0.5 0.1 -0.2 0.3\ndelete_verts\n4 - 6\n7\n";
        let c = parse_mhclo(text, 10).unwrap();
        assert_eq!(c.fit.len(), 2);
        assert_eq!(c.fit[0], Fit::Vertex(3));
        let Fit::Triangle { offset, .. } = c.fit[1] else { panic!() };
        assert!((offset[1] + 0.02).abs() < 1e-6, "offsets convert dm to m");
        assert!((c.scale[0].reference - 0.15).abs() < 1e-6);
        assert!(parse_mhclo(&text.replace("0 1 2 0.2", "0 1 99 0.2"), 10).is_err(), "index past the base mesh");
    }

    #[test]
    fn obj_parsing_splits_uv_seams() {
        let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nvt 1 1\nvt 0.5 0.5\nf 1/1 2/2 4/4 3/3\nf 2/5 4/4 3/3\n";
        let o = parse_part_obj(text).unwrap();
        assert_eq!(o.vertex_count, 4);
        assert_eq!(o.render.indices.len(), 9);
        assert_eq!(o.render.source_vertex.len(), 5, "vertex 2 appears with two UVs");
    }

    #[test]
    fn path_resolution() {
        assert_eq!(resolve("eyes/high-poly", "../materials/brown.mhmat"), "eyes/materials/brown.mhmat");
        assert_eq!(resolve("hair/short02", "short02.mhmat"), "hair/short02/short02.mhmat");
    }
}
