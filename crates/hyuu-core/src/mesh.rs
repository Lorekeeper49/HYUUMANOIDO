//! Mesh helpers shared by every generator.
//!
//! Coordinates are metres, Y up, +Z forward (glTF convention). Exporters
//! convert to other unit systems (for example centimetres for UE's FBX).

/// Height of the vertices that count toward body height, in metres:
/// top of the head minus the lowest point of the soles.
///
/// `counts` marks which vertices count (`None` = all). Hair, horns, crests and
/// other add-on parts are excluded by the caller.
pub fn measure_height_m(positions: &[[f32; 3]], counts: Option<&[bool]>) -> Option<f32> {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for (i, p) in positions.iter().enumerate() {
        if counts.map_or(true, |c| c[i]) {
            lo = lo.min(p[1]);
            hi = hi.max(p[1]);
        }
    }
    (hi > lo).then_some(hi - lo)
}

/// Uniformly scales the body so its measured height equals `target_cm`, and
/// moves it so the soles rest on y = 0. Returns the scale factor used.
///
/// The scale is applied to `positions` (body vertices) and to each slice in
/// `attached` (hair, eyes, horns, skeleton joints...), using the same pivot,
/// so attached parts stay in place on the body.
pub fn fit_to_height(
    positions: &mut [[f32; 3]],
    counts: Option<&[bool]>,
    target_cm: f64,
    attached: &mut [&mut [[f32; 3]]],
) -> Option<f64> {
    let measured_m = measure_height_m(positions, counts)? as f64;
    let sole_y = positions
        .iter()
        .enumerate()
        .filter(|(i, _)| counts.map_or(true, |c| c[*i]))
        .map(|(_, p)| p[1])
        .fold(f32::INFINITY, f32::min) as f64;
    let scale = (target_cm / 100.0) / measured_m;

    let transform = |p: &mut [f32; 3]| {
        p[0] = (p[0] as f64 * scale) as f32;
        p[1] = ((p[1] as f64 - sole_y) * scale) as f32;
        p[2] = (p[2] as f64 * scale) as f32;
    };
    positions.iter_mut().for_each(transform);
    for part in attached.iter_mut() {
        part.iter_mut().for_each(transform);
    }
    Some(scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crude "body": a column of vertices from y=-0.3 to y=1.4, plus a hair
    /// vertex above the head that must not count toward height.
    fn body() -> (Vec<[f32; 3]>, Vec<bool>) {
        let mut pos: Vec<[f32; 3]> = (0..=170).map(|i| [0.1, -0.3 + i as f32 * 0.01, 0.05]).collect();
        let mut counts = vec![true; pos.len()];
        pos.push([0.0, 1.55, 0.0]);
        counts.push(false);
        (pos, counts)
    }

    #[test]
    fn fits_exact_height_within_a_millimetre() {
        for target_cm in [20.0, 91.44, 152.4, 175.26, 182.88, 230.0, 400.0] {
            let (mut pos, counts) = body();
            let mut hair = vec![[0.0f32, 1.6, 0.0]];
            fit_to_height(&mut pos, Some(&counts), target_cm, &mut [&mut hair]).unwrap();
            let h_cm = measure_height_m(&pos, Some(&counts)).unwrap() as f64 * 100.0;
            assert!((h_cm - target_cm).abs() < 0.1, "target {target_cm} got {h_cm}");
            // Soles on the ground.
            let sole = pos.iter().zip(&counts).filter(|(_, c)| **c).map(|(p, _)| p[1]).fold(f32::INFINITY, f32::min);
            assert!(sole.abs() < 1e-5);
            // Attached parts moved with the body, so the hair is still above the head.
            assert!(hair[0][1] > h_cm as f32 / 100.0);
        }
    }

    #[test]
    fn excluded_vertices_do_not_count() {
        let (pos, counts) = body();
        let with = measure_height_m(&pos, None).unwrap();
        let without = measure_height_m(&pos, Some(&counts)).unwrap();
        assert!(with > without);
        assert!((without - 1.7).abs() < 1e-4);
    }
}
