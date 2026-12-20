//! Fabric textures for designed garments: a colour pattern plus the fabric's
//! weave (or grain, rings...) as a normal map and an occlusion / roughness /
//! metalness map. Each texture covers one repeat of the pattern
//! ([`tile_m`] metres) and tiles seamlessly; garment UVs are in those units.

use crate::clothing::{FabricKind, FabricValues, Pattern};
use crate::surface::Image;

pub struct FabricMaps {
    /// sRGB colour.
    pub color: Image,
    /// Tangent-space normal map (OpenGL convention).
    pub normal: Image,
    /// Occlusion (R), roughness (G), metalness (B).
    pub orm: Image,
}

/// Size of one texture repeat in metres.
pub fn tile_m(f: &FabricValues) -> f32 {
    match f.pattern {
        Pattern::Solid => 0.04,
        _ => (f.pattern_scale_cm / 100.0).clamp(0.002, 10.0),
    }
}

/// Thread / stitch / grain size in metres (0 = smooth).
fn period_m(k: FabricKind) -> f32 {
    match k {
        FabricKind::Cotton => 0.0009,
        FabricKind::Denim => 0.0013,
        FabricKind::Knit => 0.0045,
        FabricKind::Wool => 0.003,
        FabricKind::Leather => 0.004,
        FabricKind::Silk => 0.0006,
        FabricKind::Latex => 0.0,
        FabricKind::Metal => 0.002,
        FabricKind::ChainMail => 0.009,
    }
}

/// How strongly the weave shows in the normal map.
fn bumpiness(k: FabricKind) -> f32 {
    match k {
        FabricKind::Cotton => 1.2,
        FabricKind::Denim => 1.6,
        FabricKind::Knit => 2.5,
        FabricKind::Wool => 1.8,
        FabricKind::Leather => 1.0,
        FabricKind::Silk => 0.4,
        FabricKind::Latex => 0.0,
        FabricKind::Metal => 0.15,
        FabricKind::ChainMail => 3.0,
    }
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// Value noise that tiles every `period` cells.
fn noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let h = |a: i32, b: i32| hash(a.rem_euclid(period), b.rem_euclid(period), seed);
    let (a, b, c, d) = (h(xi, yi), h(xi + 1, yi), h(xi, yi + 1), h(xi + 1, yi + 1));
    let (u, v) = (s(fx), s(fy));
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

fn frac(x: f32) -> f32 {
    x - x.floor()
}

/// Height (0..1) of the fabric surface at thread coordinates `x, y`
/// (one unit per thread or stitch); `n` = threads per tile.
fn height(k: FabricKind, x: f32, y: f32, n: i32) -> f32 {
    use std::f32::consts::PI;
    let (fx, fy) = (frac(x), frac(y));
    let parity = (x.floor() as i32 + y.floor() as i32).rem_euclid(2);
    match k {
        FabricKind::Cotton | FabricKind::Silk => {
            let warp = (PI * fx).sin();
            let weft = (PI * fy).sin();
            if parity == 0 { warp * (0.55 + 0.45 * weft) } else { weft * (0.55 + 0.45 * warp) }
        }
        FabricKind::Denim => {
            let ridge = 0.5 + 0.5 * (2.0 * PI * (x + y) / 3.0).cos();
            0.55 * (PI * fx).sin().powf(0.8) + 0.45 * ridge + 0.1 * (noise(x * 0.25, y * 4.0, (n / 4).max(1), 7) - 0.5)
        }
        FabricKind::Knit | FabricKind::Wool => {
            let leg = |d: f32| (1.0 - (d / 0.24).powi(2)).max(0.0).sqrt();
            let h = leg(fx - 0.27 - 0.2 * (fy - 0.5)).max(leg(fx - 0.73 + 0.2 * (fy - 0.5)));
            if k == FabricKind::Wool {
                0.7 * h + 0.3 * noise(x * 3.0, y * 3.0, n * 3, 11)
            } else {
                h
            }
        }
        FabricKind::Leather => {
            let a = noise(x, y, n, 3);
            let b = noise(x * 2.3, y * 2.3, (n as f32 * 2.3).round() as i32, 5);
            1.0 - (2.0 * (0.65 * a + 0.35 * b) - 1.0).abs()
        }
        FabricKind::Latex => 0.5,
        FabricKind::Metal => noise(x * 0.02, y * 6.0, ((n as f32) * 0.02).round().max(1.0) as i32, 9),
        FabricKind::ChainMail => {
            // Rings on a brick layout; each overlaps its neighbours.
            let mut h: f32 = 0.0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let row = y.floor() as i32 + dy;
                    let shift = if row.rem_euclid(2) == 1 { 0.5 } else { 0.0 };
                    let cx = (x - shift).floor() + dx as f32 + 0.5 + shift;
                    let cy = row as f32 + 0.5;
                    let r = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                    let d = (r - 0.42).abs();
                    if d < 0.12 {
                        h = h.max((1.0 - (d / 0.12).powi(2)).sqrt());
                    }
                }
            }
            h
        }
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

/// Coverage of a band `[lo, hi)` at `x` with a soft edge `aa` wide.
fn band(x: f32, lo: f32, hi: f32, aa: f32) -> f32 {
    let s = |e: f32| ((x - e) / aa + 0.5).clamp(0.0, 1.0);
    (s(lo) - s(hi)).clamp(0.0, 1.0)
}

/// Pattern colour (sRGB 0..1) at tile position `u, v` (0..1).
fn pattern(f: &FabricValues, picture: Option<&Image>, u: f32, v: f32, aa: f32) -> [f32; 3] {
    let c1 = f.color.0.map(|c| c as f32 / 255.0);
    let c2 = f.pattern_color.0.map(|c| c as f32 / 255.0);
    match f.pattern {
        Pattern::Solid => c1,
        Pattern::Stripes => mix(c1, c2, band(v, 0.0, 0.5, aa) + band(v, 1.0, 1.5, aa)),
        Pattern::VerticalStripes => mix(c1, c2, band(u, 0.0, 0.5, aa) + band(u, 1.0, 1.5, aa)),
        Pattern::Checks => {
            let a = band(u, 0.0, 0.5, aa) + band(u, 1.0, 1.5, aa);
            let b = band(v, 0.0, 0.5, aa) + band(v, 1.0, 1.5, aa);
            mix(c1, c2, (a + b) * 0.5)
        }
        Pattern::Plaid => {
            let dark = c2.map(|x| x * 0.35);
            let sett = |x: f32| -> [f32; 3] {
                let mut c = c1;
                c = mix(c, c2, band(x, 0.35, 0.5, aa));
                c = mix(c, dark, band(x, 0.52, 0.56, aa));
                mix(c, c2, band(x, 0.88, 0.98, aa))
            };
            mix(sett(u), sett(v), 0.5)
        }
        Pattern::PolkaDots => {
            let dot = |cx: f32, cy: f32| {
                let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt();
                ((0.17 - d) / aa + 0.5).clamp(0.0, 1.0)
            };
            mix(c1, c2, dot(0.25, 0.25).max(dot(0.75, 0.75)))
        }
        Pattern::Picture => match picture {
            Some(img) => {
                let x = ((u * img.width as f32) as u32).min(img.width - 1);
                let y = (((1.0 - v) * img.height as f32) as u32).min(img.height - 1);
                let i = ((y * img.width + x) * 4) as usize;
                let a = img.rgba[i + 3] as f32 / 255.0;
                let p = [img.rgba[i] as f32 / 255.0, img.rgba[i + 1] as f32 / 255.0, img.rgba[i + 2] as f32 / 255.0];
                // Transparent parts of the picture show the main colour.
                mix(c1, p, a)
            }
            None => c1,
        },
    }
}

/// Bakes the maps for one tile, `size` pixels square (rows top-down, v up in UV space).
pub fn bake(f: &FabricValues, size: u32) -> FabricMaps {
    let size = size.clamp(16, 4096);
    let tile = tile_m(f);
    let period = period_m(f.material);
    let n = if period > 0.0 { ((tile / period).round() as i32).clamp(1, size as i32 / 5) } else { 1 };
    let picture = if f.pattern == Pattern::Picture { f.picture.as_deref().and_then(|p| crate::decals::decode_data_uri(p).ok()) } else { None };
    let s = size as usize;
    let mut h = vec![0f32; s * s];
    for y in 0..s {
        for x in 0..s {
            let (u, v) = ((x as f32 + 0.5) / size as f32, 1.0 - (y as f32 + 0.5) / size as f32);
            h[y * s + x] = if period > 0.0 { height(f.material, u * n as f32, v * n as f32, n) } else { 0.5 };
        }
    }
    let bump = bumpiness(f.material) * n as f32 / size as f32 * 8.0;
    let aa = 1.5 / size as f32;
    let (base_rough, metal) = (f.roughness, f.metalness);
    let mut color = Vec::with_capacity(s * s * 4);
    let mut normal = Vec::with_capacity(s * s * 4);
    let mut orm = Vec::with_capacity(s * s * 4);
    for y in 0..s {
        for x in 0..s {
            let at = |dx: i32, dy: i32| h[((y as i32 + dy).rem_euclid(s as i32) as usize) * s + (x as i32 + dx).rem_euclid(s as i32) as usize];
            let hv = h[y * s + x];
            // Image rows go down while v goes up, hence the sign on dy.
            let gx = (at(1, 0) - at(-1, 0)) * 0.5 * bump * size as f32 / n as f32;
            let gy = (at(0, -1) - at(0, 1)) * 0.5 * bump * size as f32 / n as f32;
            let l = (gx * gx + gy * gy + 1.0).sqrt();
            let nrm = [-gx / l, -gy / l, 1.0 / l];
            normal.extend_from_slice(&[
                ((nrm[0] * 0.5 + 0.5) * 255.0).round() as u8,
                ((nrm[1] * 0.5 + 0.5) * 255.0).round() as u8,
                ((nrm[2] * 0.5 + 0.5) * 255.0).round() as u8,
                255,
            ]);
            let (u, v) = ((x as f32 + 0.5) / size as f32, 1.0 - (y as f32 + 0.5) / size as f32);
            let mut c = pattern(f, picture.as_ref(), u, v, aa);
            let shade = match f.material {
                FabricKind::ChainMail => 0.2 + 0.8 * hv,
                FabricKind::Latex | FabricKind::Metal => 1.0,
                _ => 0.88 + 0.12 * hv,
            };
            c = c.map(|k| (k * shade).clamp(0.0, 1.0));
            color.extend_from_slice(&[(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8, 255]);
            let occ = match f.material {
                FabricKind::ChainMail => 0.3 + 0.7 * hv,
                FabricKind::Latex | FabricKind::Metal => 1.0,
                _ => 0.75 + 0.25 * hv,
            };
            let rough = (base_rough + (0.5 - hv) * 0.08).clamp(0.02, 1.0);
            orm.extend_from_slice(&[(occ * 255.0).round() as u8, (rough * 255.0).round() as u8, (metal * 255.0).round() as u8, 255]);
        }
    }
    let img = |rgba| Image { width: size, height: size, rgba };
    FabricMaps { color: img(color), normal: img(normal), orm: img(orm) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clothing::{Fabric, GarmentKind};

    #[test]
    fn every_fabric_bakes_and_tiles() {
        for k in FabricKind::ALL {
            let mut f = Fabric::default();
            f.material = Some(k);
            f.pattern = Pattern::Plaid;
            let v = f.resolve(GarmentKind::Shirt);
            let m = bake(&v, 64);
            assert_eq!(m.color.rgba.len(), 64 * 64 * 4);
            // Left and right columns match closely (it tiles).
            let col = |x: usize| (0..64).map(|y| m.color.rgba[(y * 64 + x) * 4] as i32).collect::<Vec<_>>();
            let (a, b) = (col(0), col(63));
            let diff: i32 = a.iter().zip(&b).map(|(p, q)| (p - q).abs()).max().unwrap();
            assert!(diff < 60, "{k:?} {diff}");
        }
    }

    #[test]
    fn stripes_use_both_colours() {
        let mut f = Fabric::default();
        f.material = Some(FabricKind::Latex);
        f.pattern = Pattern::Stripes;
        f.color = Some(crate::color::Rgb::new(255, 255, 255));
        f.pattern_color = crate::color::Rgb::new(0, 0, 0);
        let m = bake(&f.resolve(GarmentKind::TShirt), 32);
        let px = |y: usize| m.color.rgba[(y * 32 + 5) * 4];
        assert!(px(4) > 200 && px(28) < 50, "{} {}", px(4), px(28));
    }
}
