//! MakeHuman's default skeleton (`rigs/default.mhskel`), its skin weights
//! (`rigs/default_weights.mhw`) and the face pose units
//! (`poseunits/face-poseunits.bvh` + `.json`). All three files state CC0.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use hyuu_core::assets::{FaceUnit, RigAssets, RigBone};
use serde_json::Value;

type Result<T> = std::result::Result<T, String>;

fn read_json(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn require_cc0(v: &Value, path: &Path) -> Result<()> {
    match v.get("license").and_then(Value::as_str) {
        Some(l) if l.contains("CC0") => Ok(()),
        other => Err(format!("{}: licence is {other:?}, not CC0; not importing", path.display())),
    }
}

pub fn import(data: &Path, vertex_count: usize) -> Result<RigAssets> {
    let skel_path = data.join("rigs/default.mhskel");
    let skel = read_json(&skel_path)?;
    require_cc0(&skel, &skel_path)?;

    // Joints, in a stable (sorted) order.
    let joints_obj = skel.get("joints").and_then(Value::as_object).ok_or("mhskel has no joints")?;
    let mut joint_names: Vec<&String> = joints_obj.keys().collect();
    joint_names.sort();
    let joint_index: HashMap<&str, u32> = joint_names.iter().enumerate().map(|(i, n)| (n.as_str(), i as u32)).collect();
    let mut joints = Vec::new();
    for name in &joint_names {
        let verts: Vec<u32> = joints_obj[*name]
            .as_array()
            .ok_or_else(|| format!("joint {name} is not a list"))?
            .iter()
            .map(|v| v.as_u64().filter(|&v| (v as usize) < vertex_count).map(|v| v as u32).ok_or_else(|| format!("joint {name} has a bad vertex")))
            .collect::<Result<_>>()?;
        if verts.is_empty() {
            return Err(format!("joint {name} has no vertices"));
        }
        joints.push(verts);
    }
    let joint = |name: &str| joint_index.get(name).copied().ok_or_else(|| format!("unknown joint {name}"));

    // Bones, parents first.
    let bones_obj = skel.get("bones").and_then(Value::as_object).ok_or("mhskel has no bones")?;
    let planes = skel.get("planes").and_then(Value::as_object);
    let mut order: Vec<&str> = Vec::new();
    let mut placed: HashMap<&str, u16> = HashMap::new();
    let mut names: Vec<&String> = bones_obj.keys().collect();
    names.sort();
    while order.len() < names.len() {
        let before = order.len();
        for name in &names {
            if placed.contains_key(name.as_str()) {
                continue;
            }
            let parent = bones_obj[*name].get("parent").and_then(Value::as_str);
            if parent.is_none_or(|p| placed.contains_key(p)) {
                placed.insert(name.as_str(), order.len() as u16);
                order.push(name.as_str());
            }
        }
        if order.len() == before {
            return Err("mhskel bones have a parent loop or a missing parent".into());
        }
    }
    let mut bones = Vec::new();
    for name in &order {
        let b = &bones_obj[*name];
        let field = |k: &str| b.get(k).and_then(Value::as_str).ok_or_else(|| format!("bone {name} has no {k}"));
        let plane = match b.get("rotation_plane").and_then(Value::as_str).and_then(|p| planes?.get(p)).and_then(Value::as_array) {
            Some(js) if js.len() == 3 => {
                let j: Vec<u32> = js.iter().map(|j| joint(j.as_str().unwrap_or_default())).collect::<Result<_>>()?;
                Some([j[0], j[1], j[2]])
            }
            _ => None,
        };
        bones.push(RigBone {
            name: name.to_string(),
            parent: b.get("parent").and_then(Value::as_str).map(|p| placed[p]),
            head: joint(field("head")?)?,
            tail: joint(field("tail")?)?,
            plane,
        });
    }

    // Weights, normalised per vertex.
    let weights_path = data.join("rigs").join(skel.get("weights_file").and_then(Value::as_str).unwrap_or("default_weights.mhw"));
    let mhw = read_json(&weights_path)?;
    require_cc0(&mhw, &weights_path)?;
    let mut weights: Vec<Vec<(u16, f32)>> = vec![Vec::new(); vertex_count];
    for (bone, list) in mhw.get("weights").and_then(Value::as_object).ok_or("mhw has no weights")? {
        let &b = placed.get(bone.as_str()).ok_or_else(|| format!("weights for unknown bone {bone}"))?;
        for pair in list.as_array().into_iter().flatten() {
            let (Some(v), Some(w)) = (pair.get(0).and_then(Value::as_u64), pair.get(1).and_then(Value::as_f64)) else {
                return Err(format!("bad weight entry for {bone}"));
            };
            if (v as usize) < vertex_count && w > 0.0 {
                weights[v as usize].push((b, w as f32));
            }
        }
    }
    for w in &mut weights {
        let total: f32 = w.iter().map(|x| x.1).sum();
        if total > 0.0 {
            w.iter_mut().for_each(|x| x.1 /= total);
        }
        w.sort_by(|a, b| b.1.total_cmp(&a.1));
    }

    let face_units = face_units(data, &placed)?;
    Ok(RigAssets { joints, bones, weights, face_units })
}

/// Converts a BVH (Z up, -Y forward) rotation matrix to ours (Y up, +Z forward).
fn bvh_to_ours(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    // ours = C * bvh with C = [[1,0,0],[0,0,1],[0,-1,0]]; R' = C R C^T.
    let c = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
    let ct = transpose(c);
    mul(mul(c, m), ct)
}

fn transpose(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}

fn mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

fn axis_rotation(axis: char, deg: f64) -> [[f64; 3]; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    match axis {
        'X' => [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]],
        'Y' => [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]],
        _ => [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
    }
}

fn quaternion(m: [[f64; 3]; 3]) -> [f32; 4] {
    let tr = m[0][0] + m[1][1] + m[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    };
    let q = if q[3] < 0.0 { q.map(|v| -v) } else { q };
    q.map(|v| v as f32)
}

fn face_units(data: &Path, bones: &HashMap<&str, u16>) -> Result<Vec<FaceUnit>> {
    let json_path = data.join("poseunits/face-poseunits.json");
    let meta = read_json(&json_path)?;
    require_cc0(&meta, &json_path)?;
    let names: Vec<&str> = meta.get("framemapping").and_then(Value::as_array).ok_or("no framemapping")?.iter().filter_map(Value::as_str).collect();
    let bvh_path = data.join("poseunits/face-poseunits.bvh");
    let text = fs::read_to_string(&bvh_path).map_err(|e| format!("{}: {e}", bvh_path.display()))?;
    let (frames, channels) = parse_bvh(&text)?;
    if frames.len() != names.len() {
        return Err(format!("face pose units: {} frames but {} names", frames.len(), names.len()));
    }
    let rotation_of = |frame: &[f64], joint: usize| -> [[f64; 3]; 3] {
        let (offset, chans) = &channels[joint];
        let mut m = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for (k, ch) in chans.iter().enumerate() {
            if let Some(axis) = ch.strip_suffix("rotation") {
                m = mul(m, axis_rotation(axis.chars().next().unwrap_or('Z'), frame[offset + k]));
            }
        }
        bvh_to_ours(m)
    };
    let joint_names = channel_names(&text);
    if joint_names.len() != channels.len() {
        return Err("BVH joints and channel lists don't match".into());
    }
    let rest = &frames[names.iter().position(|n| *n == "Rest").ok_or("no Rest frame")?];
    let mut units = Vec::new();
    for (name, frame) in names.iter().zip(&frames) {
        if *name == "Rest" {
            continue;
        }
        let mut rotations = Vec::new();
        for (j, bone_name) in joint_names.iter().enumerate() {
            let q = quaternion(mul(rotation_of(frame, j), transpose(rotation_of(rest, j))));
            let angle = 2.0 * (q[3].clamp(-1.0, 1.0) as f64).acos();
            if angle > 1e-4 {
                let &b = bones.get(bone_name.as_str()).ok_or_else(|| format!("pose unit bone {bone_name} not in the skeleton"))?;
                rotations.push((b, q));
            }
        }
        units.push(FaceUnit { name: name.to_string(), rotations });
    }
    Ok(units)
}

/// Joint names in file order.
fn channel_names(text: &str) -> Vec<String> {
    text.lines()
        .map(str::split_whitespace)
        .filter_map(|mut t| match t.next() {
            Some("ROOT") | Some("JOINT") => t.next().map(str::to_string),
            _ => None,
        })
        .collect()
}

/// Returns the frames and, per joint, (offset of its first channel, channel names).
#[allow(clippy::type_complexity)]
fn parse_bvh(text: &str) -> Result<(Vec<Vec<f64>>, Vec<(usize, Vec<String>)>)> {
    let mut channels = Vec::new();
    let mut total = 0;
    let mut lines = text.lines();
    for line in lines.by_ref() {
        let mut t = line.split_whitespace();
        match t.next() {
            Some("CHANNELS") => {
                let n: usize = t.next().and_then(|n| n.parse().ok()).ok_or("bad CHANNELS line")?;
                let names: Vec<String> = t.take(n).map(str::to_string).collect();
                channels.push((total, names));
                total += n;
            }
            Some("MOTION") => break,
            _ => {}
        }
    }
    let mut frames = Vec::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty() || t.starts_with("Frames:") || t.starts_with("Frame Time:") {
            continue;
        }
        let vals: Vec<f64> = t.split_whitespace().map(|v| v.parse::<f64>().map_err(|_| "bad BVH number".to_string())).collect::<Result<_>>()?;
        if vals.len() != total {
            return Err(format!("BVH frame has {} values, expected {total}", vals.len()));
        }
        frames.push(vals);
    }
    Ok((frames, channels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bvh_axes_map_to_ours() {
        // A rotation about BVH Z (up) is a rotation about our Y (up).
        let r = bvh_to_ours(axis_rotation('Z', 90.0));
        let x = [r[0][0], r[1][0], r[2][0]];
        // Our +X goes to BVH +Y = our -Z.
        assert!((x[2] + 1.0).abs() < 1e-9, "{x:?}");
        let q = quaternion(axis_rotation('Y', 90.0));
        assert!((q[1] - (0.5f32).sqrt()).abs() < 1e-6 && (q[3] - (0.5f32).sqrt()).abs() < 1e-6);
    }

    #[test]
    fn parses_bvh_channels_and_frames() {
        let text = "HIERARCHY\nROOT a\n{\n OFFSET 0 0 0\n CHANNELS 6 Xposition Yposition Zposition Xrotation Yrotation Zrotation\n JOINT b\n {\n  OFFSET 0 1 0\n  CHANNELS 3 Xrotation Yrotation Zrotation\n  End Site\n  {\n   OFFSET 0 1 0\n  }\n }\n}\nMOTION\nFrames: 1\nFrame Time: 0.04\n0 0 0 0 0 0 1 2 3\n";
        let (frames, ch) = parse_bvh(text).unwrap();
        assert_eq!(frames, vec![vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0]]);
        assert_eq!(ch[1].0, 6);
        assert_eq!(channel_names(text), vec!["a", "b"]);
    }
}
