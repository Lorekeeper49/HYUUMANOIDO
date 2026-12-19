//! Builds `app/public/assets/realistic.hyab` from MakeHuman's CC0 data files.
//!
//!   cargo run --release -p import-makehuman -- --fetch
//!
//! `--fetch` downloads what is missing into `assets/_source/`: the pinned
//! MakeHuman commit (only the data folders this tool reads) and MakeHuman's CC0
//! system assets pack (eyes, teeth, tongue, eyebrows, eyelashes, hair, skins),
//! checked against a pinned SHA-256. Only MakeHuman's data files are read; none
//! of its (AGPL) program code is used.

mod rig;
mod system;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use hyuu_core::assets::{encode_target, AssetPack, FaceGroup, RenderMesh, TargetBlob, VertexGroup};
use system::Imported;

const REPO: &str = "https://github.com/makehumancommunity/makehuman.git";
/// Pinned so imports are reproducible.
const COMMIT: &str = "a8bc2d54ff0ac92e78ff71431b1023eda42bf482";
const DATA_DIRS: &[&str] = &[
    "makehuman/data/3dobjs",
    "makehuman/data/modifiers",
    "makehuman/data/targets",
    "makehuman/data/rigs",
    "makehuman/data/poseunits",
    "makehuman/data/eyes",
];
/// MakeHuman works in decimetres.
const DM_TO_M: f32 = 0.1;

type Result<T> = std::result::Result<T, String>;

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// True when `path` holds a pack in the format this build writes.
fn pack_is_current(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 8];
    let ok = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok();
    ok && &head[..4] == hyuu_core::assets::PACK_MAGIC && u32::from_le_bytes([head[4], head[5], head[6], head[7]]) == hyuu_core::assets::PACK_VERSION
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).expect("workspace root").to_path_buf()
}

fn run() -> Result<()> {
    let root = workspace_root();
    let mut args = std::env::args().skip(1);
    let mut fetch = false;
    let mut if_stale = false;
    let mut checkout = root.join("assets/_source/mh");
    let mut out = root.join("app/public/assets/realistic.hyab");
    let mut dump: Option<PathBuf> = None;
    let mut system_zip = root.join("assets/_source/mhsys").join(system::FILE_NAME);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--fetch" => fetch = true,
            "--if-stale" => if_stale = true,
            "--source" => checkout = PathBuf::from(args.next().ok_or("--source needs a folder")?),
            "--out" => out = PathBuf::from(args.next().ok_or("--out needs a file")?),
            "--system" => system_zip = PathBuf::from(args.next().ok_or("--system needs a file")?),
            "--dump" => dump = Some(PathBuf::from(args.next().ok_or("--dump needs a folder")?)),
            "-h" | "--help" => {
                println!("usage: import-makehuman [--fetch] [--if-stale] [--source <makehuman checkout>] [--system <system assets zip>] [--out <file.hyab>] [--dump <folder for texture PNGs>]");
                return Ok(());
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }

    if if_stale && pack_is_current(&out) {
        println!("asset pack {} is up to date", out.display());
        return Ok(());
    }
    if fetch && !checkout.join("makehuman/data/3dobjs/base.obj").is_file() {
        fetch_makehuman(&checkout)?;
    }
    if fetch {
        system::fetch(&system_zip)?;
    }
    if !system_zip.is_file() {
        return Err(format!("no system assets at {}; run with --fetch", system_zip.display()));
    }
    let data = checkout.join("makehuman/data");
    if !data.join("3dobjs/base.obj").is_file() {
        return Err(format!("no MakeHuman data at {}; run with --fetch", data.display()));
    }
    let licence = verify_licence(&checkout)?;

    println!("reading base mesh");
    let obj = read_obj(&data.join("3dobjs/base.obj"))?;
    println!("  {} vertices, {} UVs, {} quads/tris, {} groups", obj.positions.len(), obj.uvs.len(), obj.faces.len(), obj.group_names.len());

    println!("reading targets");
    let targets = read_targets(&data.join("targets"), obj.positions.len() as u32)?;
    let entries: usize = targets.iter().map(|t| t.1).sum();
    println!("  {} targets, {} offsets", targets.len(), entries);

    println!("reading system assets (eyes, teeth, hair, skins)");
    let body = obj.group_names.iter().position(|g| g == "body").ok_or("base.obj has no body group")?;
    let body_uv_tris: system::UvTriangles = obj
        .faces
        .iter()
        .filter(|f| f.0 == body)
        .flat_map(|(_, c)| (1..c.len() - 1).map(move |k| [c[0], c[k], c[k + 1]]))
        .map(|t| t.map(|(_, uv)| obj.uvs[uv as usize]))
        .collect();
    let imported = system::import(&system_zip, obj.positions.len() as u32, &body_uv_tris)?;
    let tex_bytes: usize = imported.textures.iter().map(|t| t.png.len()).sum();
    println!("  {} parts, {} textures ({:.1} MB)", imported.parts.len(), imported.textures.len(), tex_bytes as f64 / 1e6);

    if let Some(dir) = &dump {
        for t in &imported.textures {
            let path = dir.join(format!("{}.png", t.name.replace('/', "_")));
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            fs::write(&path, &t.png).map_err(|e| e.to_string())?;
        }
        println!("  textures written to {}", dir.display());
    }

    println!("reading skeleton, weights and face poses");
    let rig = rig::import(&data, obj.positions.len())?;
    println!("  {} bones, {} joints, {} face pose units", rig.bones.len(), rig.joints.len(), rig.face_units.len());

    let pack = build_pack(obj, targets, licence, imported, rig);
    let bytes = pack.to_bytes();
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(&out, &bytes).map_err(|e| format!("writing {}: {e}", out.display()))?;
    println!("wrote {} ({:.1} MB)", out.display(), bytes.len() as f64 / 1e6);
    Ok(())
}

fn git(dir: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("git").current_dir(dir).args(args).status().map_err(|e| format!("could not run git: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("git {} failed", args.join(" ")))
    }
}

fn fetch_makehuman(dir: &Path) -> Result<()> {
    println!("downloading MakeHuman data (commit {COMMIT}) into {}", dir.display());
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    git(dir, &["init", "-q"])?;
    let _ = git(dir, &["remote", "add", "origin", REPO]);
    let mut sparse = vec!["sparse-checkout", "set", "--cone"];
    sparse.extend_from_slice(DATA_DIRS);
    git(dir, &sparse)?;
    git(dir, &["fetch", "--depth", "1", "--filter=blob:none", "origin", COMMIT])?;
    git(dir, &["checkout", "-q", "FETCH_HEAD"])
}

/// Refuses to import unless the checkout states that its assets are CC0.
fn verify_licence(checkout: &Path) -> Result<String> {
    let lic = fs::read_to_string(checkout.join("LICENSE.ASSETS.md")).unwrap_or_default();
    let overview = fs::read_to_string(checkout.join("LICENSE.md")).unwrap_or_default();
    if !lic.contains("CC0 1.0 Universal") || !overview.contains("released under CC0") {
        return Err("could not confirm the MakeHuman assets are CC0 (LICENSE.ASSETS.md / LICENSE.md); not importing".into());
    }
    Ok(format!(
        "MakeHuman base mesh hm08 and targets, {REPO} commit {COMMIT}. Released under CC0 1.0 Universal (see LICENSE.ASSETS.md in that repository)."
    ))
}

struct Obj {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    /// (group index, [(vertex, uv)]).
    faces: Vec<(usize, Vec<(u32, u32)>)>,
    group_names: Vec<String>,
}

fn read_obj(path: &Path) -> Result<Obj> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut obj = Obj { positions: vec![], uvs: vec![], faces: vec![], group_names: vec![] };
    let mut group_ids: HashMap<String, usize> = HashMap::new();
    let mut current = usize::MAX;
    for (ln, line) in text.lines().enumerate() {
        let mut it = line.split_whitespace();
        let err = |m: &str| format!("base.obj line {}: {m}", ln + 1);
        let nums = |it: std::str::SplitWhitespace, n: usize| -> Result<Vec<f32>> {
            let v: Vec<f32> = it.take(n).map(|s| s.parse::<f32>().map_err(|_| err("bad number"))).collect::<Result<_>>()?;
            if v.len() == n { Ok(v) } else { Err(err("too few numbers")) }
        };
        match it.next() {
            Some("v") => {
                let v = nums(it, 3)?;
                obj.positions.push([v[0] * DM_TO_M, v[1] * DM_TO_M, v[2] * DM_TO_M]);
            }
            Some("vt") => {
                let v = nums(it, 2)?;
                obj.uvs.push([v[0], v[1]]);
            }
            Some("g") => {
                let name = it.next().unwrap_or("default").to_string();
                let next = group_ids.len();
                current = *group_ids.entry(name.clone()).or_insert_with(|| {
                    obj.group_names.push(name);
                    next
                });
            }
            Some("f") => {
                if current == usize::MAX {
                    return Err(err("face before any group"));
                }
                let mut corners = Vec::with_capacity(4);
                for c in it {
                    let mut parts = c.split('/');
                    let v: u32 = parts.next().and_then(|s| s.parse().ok()).ok_or_else(|| err("bad face"))?;
                    let t: u32 = parts.next().and_then(|s| s.parse().ok()).ok_or_else(|| err("face without UV"))?;
                    if v == 0 || t == 0 {
                        return Err(err("negative or zero face index"));
                    }
                    corners.push((v - 1, t - 1));
                }
                if corners.len() < 3 {
                    return Err(err("face with fewer than 3 corners"));
                }
                obj.faces.push((current, corners));
            }
            _ => {}
        }
    }
    let (nv, nt) = (obj.positions.len() as u32, obj.uvs.len() as u32);
    if obj.faces.iter().flat_map(|f| &f.1).any(|&(v, t)| v >= nv || t >= nt) {
        return Err("base.obj: face index out of range".into());
    }
    Ok(obj)
}

/// Reads every `.target` under `dir`. Returns (name, entry count, encoded blob), sorted by name.
fn read_targets(dir: &Path, vertex_count: u32) -> Result<Vec<(String, usize, Vec<u8>)>> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "target") {
                files.push(p);
            }
        }
    }
    files.sort();

    let mut out = Vec::with_capacity(files.len());
    for path in files {
        let name = path.strip_prefix(dir).unwrap().with_extension("").to_string_lossy().replace('\\', "/");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut entries: BTreeMap<u32, [i32; 3]> = BTreeMap::new();
        for (ln, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let err = || format!("{name}.target line {}: expected \"index dx dy dz\"", ln + 1);
            let mut it = line.split_whitespace();
            let idx: u32 = it.next().and_then(|s| s.parse().ok()).ok_or_else(err)?;
            if idx >= vertex_count {
                return Err(format!("{name}.target line {}: vertex {idx} does not exist", ln + 1));
            }
            let mut d = [0i32; 3];
            for c in &mut d {
                let dm: f64 = it.next().and_then(|s| s.parse().ok()).ok_or_else(err)?;
                // Stored in 0.1 mm units = 0.001 dm; MakeHuman writes three decimals, so this is exact.
                let units = dm * 1000.0;
                if (units - units.round()).abs() > 1e-6 {
                    return Err(format!("{name}.target line {}: more precision than 0.1 mm, refusing to round", ln + 1));
                }
                *c = units.round() as i32;
            }
            if entries.insert(idx, d).is_some() {
                return Err(format!("{name}.target: vertex {idx} listed twice"));
            }
        }
        let list: Vec<(u32, [i32; 3])> = entries.into_iter().filter(|(_, d)| *d != [0, 0, 0]).collect();
        out.push((name, list.len(), encode_target(&list)));
    }
    Ok(out)
}

fn build_pack(obj: Obj, targets: Vec<(String, usize, Vec<u8>)>, provenance: String, imported: Imported, rig: hyuu_core::assets::RigAssets) -> AssetPack {
    // Split base vertices where UVs differ, and order triangles by group.
    let mut render_of: HashMap<(u32, u32), u32> = HashMap::new();
    let mut source_vertex = Vec::new();
    let mut uvs = Vec::new();
    let mut tris_by_group: Vec<Vec<u32>> = vec![Vec::new(); obj.group_names.len()];
    let mut verts_by_group: Vec<Vec<u32>> = vec![Vec::new(); obj.group_names.len()];

    for (g, corners) in &obj.faces {
        let ids: Vec<u32> = corners
            .iter()
            .map(|&(v, t)| {
                *render_of.entry((v, t)).or_insert_with(|| {
                    source_vertex.push(v);
                    uvs.push(obj.uvs[t as usize]);
                    (source_vertex.len() - 1) as u32
                })
            })
            .collect();
        for k in 1..ids.len() - 1 {
            tris_by_group[*g].extend_from_slice(&[ids[0], ids[k], ids[k + 1]]);
        }
        verts_by_group[*g].extend(corners.iter().map(|c| c.0));
    }

    let mut indices = Vec::new();
    let mut face_groups = Vec::new();
    for (g, tris) in tris_by_group.into_iter().enumerate() {
        face_groups.push(FaceGroup { name: obj.group_names[g].clone(), start: indices.len() as u32, count: tris.len() as u32 });
        indices.extend(tris);
    }
    let vertex_groups = verts_by_group
        .into_iter()
        .enumerate()
        .map(|(g, mut v)| {
            v.sort_unstable();
            v.dedup();
            VertexGroup { name: obj.group_names[g].clone(), vertices: v }
        })
        .collect();

    AssetPack {
        provenance: format!("{provenance} {}", imported.provenance),
        positions: obj.positions,
        render: RenderMesh { source_vertex, uvs, indices, face_groups },
        vertex_groups,
        targets: targets.into_iter().map(|(name, _, data)| TargetBlob { name, data }).collect(),
        parts: imported.parts,
        skin: imported.skin,
        eye: imported.eye,
        rig,
        textures: imported.textures,
    }
}
