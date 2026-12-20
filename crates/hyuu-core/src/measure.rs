//! Tape-measure style body measurements on the evaluated mesh.
//!
//! A tape goes around the body and bridges hollows, so a circumference is
//! the perimeter of the convex hull of a horizontal slice through the torso.
//! Arms are left out of the slice, as they would be when measuring someone.

use crate::assets::AssetPack;

/// Bust measurements, in centimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BustMeasure {
    /// Around the fullest part of the chest.
    pub bust_cm: f32,
    /// Around the ribcage, just under the breasts.
    pub underbust_cm: f32,
}

impl BustMeasure {
    /// Bust minus underbust: what cup sizes are based on.
    pub fn difference_cm(&self) -> f32 {
        self.bust_cm - self.underbust_cm
    }
}

/// Cup letters (US sizing), one inch of bust-underbust difference apart,
/// starting at a difference under 1 in ("AA").
pub const CUPS: [&str; 18] = ["AA", "A", "B", "C", "D", "DD", "DDD", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q"];

/// The cup for a bust-underbust difference in centimetres. Past the last
/// letter the size keeps growing by an inch per step ("Q+3").
pub fn cup_for_difference(diff_cm: f32) -> String {
    let steps = (diff_cm / 2.54).floor().max(0.0) as usize;
    match CUPS.get(steps) {
        Some(c) => c.to_string(),
        None => format!("{}+{}", CUPS[CUPS.len() - 1], steps - (CUPS.len() - 1)),
    }
}

/// The middle of a cup's inch, as a bust-underbust difference in centimetres.
/// Accepts the letters of [`CUPS`] (any case) and "Q+n".
pub fn difference_for_cup(cup: &str) -> Option<f32> {
    let c = cup.trim().to_ascii_uppercase();
    let c = c.strip_suffix("CUP").unwrap_or(&c).trim();
    let steps = if let Some((base, extra)) = c.split_once('+') {
        let i = CUPS.iter().position(|x| *x == base.trim())?;
        if i != CUPS.len() - 1 {
            return None;
        }
        i + extra.trim().parse::<usize>().ok()?
    } else {
        // UK-style names that mean the same inch as a US letter.
        let c = match c {
            "E" => "DD",
            "F" => "DDD",
            other => other,
        };
        CUPS.iter().position(|x| *x == c)?
    };
    Some((steps as f32 + 0.5) * 2.54)
}

fn bone_index(pack: &AssetPack, name: &str) -> Option<u16> {
    pack.rig.bones.iter().position(|b| b.name == name).map(|i| i as u16)
}

/// Measures the bust of an evaluated body (positions in metres, as from
/// [`crate::morph::MorphModel::evaluate`]).
///
/// `reference` is the same body without its breast shapes: the underbust is
/// taken on it, around the ribcage just under where the breasts start, so a
/// large or low bust can't drag the tape down with it. `None` if the pack has
/// no rig.
pub fn bust(pack: &AssetPack, positions: &[[f32; 3]], reference: &[[f32; 3]]) -> Option<BustMeasure> {
    let rig = &pack.rig;
    if rig.weights.len() != positions.len() || reference.len() != positions.len() {
        return None;
    }
    let breasts = [bone_index(pack, "breast.L")?, bone_index(pack, "breast.R")?];
    let arm = |name: &str| ["shoulder", "upperarm", "lowerarm", "wrist", "finger", "metacarpal"].iter().any(|p| name.starts_with(p));
    let body = pack.vertex_group("body")?;
    let mut in_body = vec![false; positions.len()];
    for &v in &body.vertices {
        in_body[v as usize] = true;
    }

    // Each vertex goes with the bone that moves it most.
    let dominant: Vec<Option<u16>> =
        rig.weights.iter().map(|w| w.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(b, _)| b)).collect();
    let torso: Vec<bool> = (0..positions.len())
        .map(|v| in_body[v] && dominant[v].map_or(false, |b| !arm(&rig.bones[b as usize].name)))
        .collect();
    let is_breast = |v: usize| dominant[v].map_or(false, |b| breasts.contains(&b));
    let breast_verts: Vec<usize> = (0..positions.len()).filter(|&v| in_body[v] && is_breast(v)).collect();

    // Fullest point: the height of the most forward breast vertices, as a
    // soft maximum so a flat chest where several are nearly level doesn't
    // make the reading jump.
    let z_max = breast_verts.iter().map(|&v| positions[v][2]).fold(f32::NEG_INFINITY, f32::max);
    if !z_max.is_finite() {
        return None;
    }
    let (mut wy, mut wsum) = (0.0f32, 0.0f32);
    for &v in &breast_verts {
        let w = ((positions[v][2] - z_max) / 0.005).exp();
        wy += w * positions[v][1];
        wsum += w;
    }
    let apex_y = wy / wsum;
    // Where the breasts start, on the body without breast shapes.
    let fold_y = breast_verts.iter().map(|&v| reference[v][1]).fold(f32::INFINITY, f32::min);

    let triangles = body_triangles(pack);
    let bust_m = slice_girth(positions, &torso, &triangles, apex_y)?;
    let ribcage: Vec<bool> = (0..positions.len()).map(|v| torso[v] && !is_breast(v)).collect();
    let under_m = slice_girth(reference, &ribcage, &triangles, fold_y)?;
    Some(BustMeasure { bust_cm: bust_m * 100.0, underbust_cm: under_m * 100.0 })
}

/// Body triangles as base-mesh vertex triples.
fn body_triangles(pack: &AssetPack) -> Vec<[u32; 3]> {
    let r = &pack.render;
    let Some(g) = r.face_groups.iter().find(|g| g.name == "body") else { return Vec::new() };
    let idx = &r.indices[g.start as usize..(g.start + g.count) as usize];
    idx.chunks_exact(3).map(|t| [0, 1, 2].map(|k| r.source_vertex[t[k] as usize])).collect()
}

/// Convex-hull perimeter of the torso cut at height `y`, in metres.
fn slice_girth(positions: &[[f32; 3]], torso: &[bool], triangles: &[[u32; 3]], y: f32) -> Option<f32> {
    let mut pts: Vec<[f32; 2]> = Vec::new();
    for t in triangles {
        if !t.iter().all(|&v| torso[v as usize]) {
            continue;
        }
        let p = t.map(|v| positions[v as usize]);
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (pa, pb) = (p[a], p[b]);
            if (pa[1] - y) * (pb[1] - y) < 0.0 {
                let s = (y - pa[1]) / (pb[1] - pa[1]);
                pts.push([pa[0] + s * (pb[0] - pa[0]), pa[2] + s * (pb[2] - pa[2])]);
            }
        }
    }
    let hull = convex_hull(pts);
    if hull.len() < 3 {
        return None;
    }
    Some((0..hull.len()).map(|i| dist(hull[i], hull[(i + 1) % hull.len()])).sum())
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Andrew's monotone chain.
fn convex_hull(mut pts: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut hull: Vec<[f32; 2]> = Vec::with_capacity(pts.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &[f32; 2]>> = if pass == 0 { Box::new(pts.iter()) } else { Box::new(pts.iter().rev()) };
        for &p in iter {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_of_a_square_with_a_dent() {
        let pts = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.5, 0.9], [0.5, 0.5]];
        let h = convex_hull(pts);
        assert_eq!(h.len(), 4);
        let per: f32 = (0..4).map(|i| dist(h[i], h[(i + 1) % 4])).sum();
        assert!((per - 4.0).abs() < 1e-6);
    }

    #[test]
    fn cups_round_trip() {
        assert_eq!(cup_for_difference(0.5), "AA");
        assert_eq!(cup_for_difference(3.0 * 2.54 + 0.1), "C");
        assert_eq!(cup_for_difference(5.5 * 2.54), "DD");
        assert_eq!(cup_for_difference(19.5 * 2.54), "Q+2");
        for (i, c) in CUPS.iter().enumerate() {
            assert_eq!(cup_for_difference(difference_for_cup(c).unwrap()), *c, "{i}");
        }
        assert_eq!(cup_for_difference(difference_for_cup("q+4").unwrap()), "Q+4");
        assert_eq!(difference_for_cup("E"), difference_for_cup("DD"));
        assert_eq!(difference_for_cup("c cup"), difference_for_cup("C"));
        assert_eq!(difference_for_cup("Z"), None);
        assert_eq!(difference_for_cup("A+1"), None);
    }
}
