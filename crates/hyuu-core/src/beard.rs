//! Beards and moustaches as real hair: strips of strands growing out of the
//! face, over a thin layer of strands close to the skin.
//!
//! Where hair grows comes from the unmorphed face (so every head shape grows
//! the same style); the strips are built on the finished body. Length and
//! density are the character's own values, and long beards hang down in front
//! of the chest. Only stubble is still drawn on the skin.

use std::sync::{Arc, OnceLock};

use crate::assets::AlphaMode;
use crate::fantasy::{perp, Body, Builder, FantasyMesh, PartTexture, NO_BONES};
use crate::morph::MorphModel;
use crate::random::Rng;
use crate::spec::CharacterSpec;
use crate::surface::{smoothstep, vnoise, Image, Landmarks};
use crate::vecmath::{add, cross, dot, len, lerp, mul, norm, sub, V3};

/// Beard styles, as `(id, name)`.
pub const STYLES: &[(&str, &str)] = &[
    ("builtin:mustache", "Mustache"),
    ("builtin:handlebar", "Handlebar mustache"),
    ("builtin:goatee", "Goatee"),
    ("builtin:chin_curtain", "Chin curtain"),
    ("builtin:mutton_chops", "Mutton chops"),
    ("builtin:full_beard", "Full beard"),
];

pub fn is_beard(id: &str) -> bool {
    STYLES.iter().any(|(i, _)| *i == id)
}

/// How far facial hair has grown in: none at 12, all at 20.
pub(crate) fn maturity(age_years: f64) -> f32 {
    (((age_years - 12.0) / 8.0) as f32).clamp(0.0, 1.0)
}

/// Whether the character has a beard or moustache made of hair.
pub fn grows(spec: &CharacterSpec) -> bool {
    let f = &spec.hair.facial;
    f.style.as_deref().is_some_and(is_beard) && f.density > 0.0 && maturity(spec.global.age_years as f64) > 0.0
}

/// Hair length on the chin in metres for the length option (0..1 and past it).
fn chin_length(length: f32) -> f32 {
    0.005 + 0.24 * length.max(0.0).powf(2.5)
}

// ------------------------------------------------------------------ texture

/// Share of the texture's height, from the bottom, used by the layer on the skin.
const LAYER_V: f32 = 0.22;
const COLUMNS: usize = 4;

/// Strands: the bottom band thins out downwards (coverage), the rest holds
/// four different strips with their roots at the bottom and tips at the top.
fn texture() -> PartTexture {
    static T: OnceLock<Arc<Image>> = OnceLock::new();
    let image = T.get_or_init(|| {
        const N: usize = 512;
        let mut g = vec![0.62f32; N * N];
        let mut a = vec![0.0f32; N * N];
        let band = (LAYER_V * N as f32) as usize;
        // Rows count from the bottom here.
        for y in 0..band {
            let cover = (y as f32 / (band as f32 * 0.94)).min(1.0);
            for x in 0..N {
                // Wraps around, so the layer can repeat across the face.
                let ang = std::f32::consts::TAU * x as f32 / N as f32;
                let n = vnoise([ang.cos() * 26.0 + 40.0, ang.sin() * 26.0 + 40.0, y as f32 / 60.0], 11);
                let shade = vnoise([ang.cos() * 17.0 + 40.0, ang.sin() * 17.0 + 40.0, 3.0], 12);
                let i = y * N + x;
                a[i] = if cover >= 0.97 { 1.0 } else { smoothstep(-0.12, 0.12, cover * 1.15 - 0.05 - n) };
                g[i] = 0.50 + 0.28 * shade;
            }
        }
        let mut rng = Rng::new(77);
        let (w, top) = (N / COLUMNS, N - 1);
        let bottom = band + 8;
        for c in 0..COLUMNS {
            for s in 0..46 {
                let root = rng.range(0.10, 0.90);
                // Strands gather towards the middle of the strip at the tip.
                let tip = 0.5 + (root - 0.5) * rng.range(0.15, 0.75) + rng.normal(0.05);
                let end = rng.range(0.55, 0.99);
                let shade = rng.range(0.58, 1.0) * if s < 14 { 0.75 } else { 1.0 };
                let thick = rng.range(1.6, 3.0);
                let wave = rng.range(-0.035, 0.035);
                for y in bottom..top {
                    let t = (y - bottom) as f32 / (top - bottom) as f32;
                    if t > end {
                        break;
                    }
                    let x = (root + (tip - root) * t.powf(1.4) + wave * (t * 7.0).sin()) * w as f32;
                    let half = thick * (1.0 - 0.75 * (t / end).powi(3));
                    for px in (x - half - 1.0).floor().max(2.0) as usize..=((x + half + 1.0).ceil() as usize).min(w - 3) {
                        let cover = (half + 0.5 - (px as f32 - x).abs()).clamp(0.0, 1.0);
                        if cover <= 0.0 {
                            continue;
                        }
                        let i = y * N + c * w + px;
                        // Rounded strands: lighter along the middle.
                        let tone = shade * (0.82 + 0.18 * (1.0 - ((px as f32 - x) / (half + 0.5)).abs())) * (0.86 + 0.14 * t);
                        g[i] = g[i] * (1.0 - cover) + tone * cover;
                        a[i] = a[i].max(cover);
                    }
                }
            }
        }
        let mut rgba = vec![0u8; N * N * 4];
        for y in 0..N {
            for x in 0..N {
                let (s, d) = (y * N + x, ((N - 1 - y) * N + x) * 4);
                let v = (g[s].clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[d..d + 4].copy_from_slice(&[v, v, v, (a[s] * 255.0).round() as u8]);
            }
        }
        Arc::new(Image { width: N as u32, height: N as u32, rgba })
    });
    PartTexture { key: "beard", image: image.clone(), mean: 0.72, hair: true }
}

// ------------------------------------------------------------------ growing

/// How the hair lies at one place on the face.
struct Lay {
    /// Direction it is combed (roughly along the skin).
    comb: V3,
    length: f32,
    /// How far it stands off the skin, 0..1.
    lift: f32,
    /// Curls up at the end (handlebar).
    curl: f32,
}

/// The front of the body below the chin, so long beards lie on it.
struct Chest {
    x0: f32,
    y0: f32,
    cell: f32,
    n: usize,
    z: Vec<f32>,
}

impl Chest {
    fn new(b: &Body, top: f32, reach: f32) -> Chest {
        let n = 28;
        let half = 0.14 * b.height / 1.7;
        let cell = (2.0 * half / n as f32).max(reach / n as f32);
        let (x0, y0) = (-cell * n as f32 / 2.0, top - cell * n as f32);
        let mut z = vec![f32::MIN; n * n];
        for (p, &on) in b.positions.iter().zip(b.body_mask()) {
            let (i, j) = (((p[0] - x0) / cell).floor(), ((p[1] - y0) / cell).floor());
            if on && i >= 0.0 && j >= 0.0 && i < n as f32 && j < n as f32 {
                let c = &mut z[j as usize * n + i as usize];
                *c = c.max(p[2]);
            }
        }
        // Fill gaps between vertices from their neighbours.
        for _ in 0..3 {
            let old = z.clone();
            for j in 0..n {
                for i in 0..n {
                    let around = (j.saturating_sub(1)..=(j + 1).min(n - 1)).flat_map(|y| (i.saturating_sub(1)..=(i + 1).min(n - 1)).map(move |x| (x, y)));
                    let m = around.map(|(x, y)| old[y * n + x]).fold(f32::MIN, f32::max);
                    if old[j * n + i] == f32::MIN {
                        z[j * n + i] = m;
                    }
                }
            }
        }
        Chest { x0, y0, cell, n, z }
    }

    fn front(&self, x: f32, y: f32) -> f32 {
        let at = |v: f32| (v.max(0.0) as usize).min(self.n - 1);
        self.z[at((y - self.y0) / self.cell) * self.n + at((x - self.x0) / self.cell)]
    }
}

pub(crate) fn build(model: &MorphModel, b: &Body, spec: &CharacterSpec, color: [f32; 3]) -> Option<FantasyMesh> {
    let hair = &spec.hair.facial;
    let style = hair.style.as_deref()?;
    let pack = model.pack();
    let marks = Landmarks::new(pack).ok()?;
    let src = &pack.render.source_vertex;
    let rest = &pack.positions;
    let k = b.head_r / 0.1;
    let age = maturity(spec.global.age_years as f64);
    let density = (hair.density * (0.25 + 0.75 * age)).min(3.0);
    let chin = chin_length(hair.length) * k * age.max(0.3);

    // The faces hair grows on, by base vertex.
    let tris: Vec<[u32; 3]> = model
        .group_indices("body")?
        .chunks_exact(3)
        .map(|t| [src[t[0] as usize], src[t[1] as usize], src[t[2] as usize]])
        .filter(|t| t.iter().any(|&v| marks.beard(style, rest[v as usize]) > 0.02))
        .collect();
    if tris.is_empty() {
        return None;
    }
    let mut normals = std::collections::HashMap::<u32, V3>::new();
    for t in &tris {
        let [p, q, r] = t.map(|v| b.positions[v as usize]);
        let n = cross(sub(q, p), sub(r, p));
        for &v in t {
            let e = normals.entry(v).or_insert([0.0; 3]);
            *e = add(*e, n);
        }
    }
    normals.values_mut().for_each(|n| *n = norm(*n));

    let lay = |p: V3, side: f32| -> Lay {
        let m = marks.beard_place(p);
        let down = [0.0, -1.0, 0.0];
        if m.moustache > 0.5 {
            let handlebar = style == "builtin:handlebar";
            let length = if handlebar { chin.clamp(0.022 * k, 0.09 * k) } else { chin.clamp(0.006 * k, 0.013 * k) + 0.12 * (chin - 0.05 * k).max(0.0) };
            // Thinner towards the ends.
            let length = if handlebar { length } else { length * (1.0 - 0.35 * smoothstep(0.012, 0.030, p[0].abs())) };
            // Out from the middle, and down more towards the corners of the mouth.
            let drop = if handlebar { 0.35 } else { 0.75 };
            Lay { comb: norm([side * 0.9, -drop, 0.1]), length, lift: 0.2, curl: if handlebar { 1.0 } else { 0.0 } }
        } else {
            // Full length on the chin, short up the cheeks.
            let share = 0.05 + 0.95 * m.chin;
            let short = 0.010 * k;
            let length = chin.min(short) + (chin - short).max(0.0) * share;
            Lay { comb: norm(add(down, [side * 0.12 * (1.0 - m.chin), 0.0, 0.25 * m.chin])), length, lift: 0.08 + 0.42 * m.chin, curl: 0.0 }
        }
    };

    // The middle of the moustache, which a handlebar's strands gather around.
    let (mut lip, mut lips) = ([0.0f32; 3], 0.0f32);
    for &v in tris.iter().flatten() {
        let r = rest[v as usize];
        if marks.beard_place(r).moustache > 0.5 && marks.beard("builtin:mustache", r) > 0.5 {
            lip = add(lip, b.positions[v as usize]);
            lips += 1.0;
        }
    }
    let lip = mul(lip, 1.0 / lips.max(1.0));

    let mut mesh = Builder::default();
    let mut shade: Vec<V3> = Vec::new();

    // ---- the layer on the skin
    let thin = density.min(1.0).sqrt();
    let mut ids = std::collections::HashMap::<u32, u32>::new();
    for t in &tris {
        let ix = t.map(|v| {
            *ids.entry(v).or_insert_with(|| {
                let r = rest[v as usize];
                let cover = marks.beard(style, r) * thin;
                let around = r[0].atan2(r[2].max(0.01) + 0.02);
                let p = add(b.positions[v as usize], mul(normals[&v], 0.0012 * k * cover));
                shade.push(normals[&v]);
                mesh.vertex(p, [around * 1.9, LAYER_V * (0.02 + 0.90 * cover)], v, NO_BONES)
            })
        });
        mesh.indices.extend_from_slice(&ix);
    }

    // ---- strips of strands
    let top = b.head_center[1];
    let chest = Chest::new(b, top, chin + 0.12 * k);
    // Wider strips for longer hair, so the number stays reasonable.
    let width = (0.0045 + 0.045 * (chin / k).min(0.2)) * k;
    let spacing = 0.62 * width / density.max(0.05).sqrt();
    let mut rng = Rng::new(0xBEA2D);
    let mut owed = 0.0f32;
    for t in &tris {
        let [p0, p1, p2] = t.map(|v| b.positions[v as usize]);
        let area = 0.5 * len(cross(sub(p1, p0), sub(p2, p0)));
        owed += area / (spacing * spacing);
        while owed >= 1.0 {
            owed -= 1.0;
            let (mut u, mut v) = (rng.unit(), rng.unit());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            let w = [1.0 - u - v, u, v];
            let mix = |f: &dyn Fn(u32) -> V3| -> V3 { (0..3).fold([0.0; 3], |a, i| add(a, mul(f(t[i]), w[i]))) };
            let r = mix(&|v| rest[v as usize]);
            let cover = marks.beard(style, r);
            if rng.unit() > cover * 1.1 {
                continue;
            }
            let root = mix(&|v| b.positions[v as usize]);
            let n = norm(mix(&|v| normals[&v]));
            let side = if r[0].abs() < 0.002 { if rng.chance(0.5) { 1.0 } else { -1.0 } } else { r[0].signum() };
            let l = lay(r, side);
            let length = l.length * rng.range(0.72, 1.08) * (0.35 + 0.65 * cover);
            // Hair on top of other hair stands further off the skin.
            let level = rng.unit();
            let attach = t[(0..3).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap()];
            let segments = ((length / (0.007 * k)).ceil() as usize).clamp(2, 14);
            let h = length / segments as f32;
            let along = norm(sub(l.comb, mul(n, dot(l.comb, n))));
            let along = norm(add(along, mul(cross(n, along), rng.normal(0.14))));
            let mut d = norm(add(along, mul(n, l.lift * (0.35 + 0.9 * level))));
            let mut p = add(root, mul(n, 0.0006 * k));
            let mut line = vec![(p, d)];
            let hang = 0.03 * k;
            for i in 0..segments {
                let s = (i + 1) as f32 * h;
                if l.curl > 0.0 {
                    // Out along the lip, a little down, then up at the ends.
                    let x = (p[0] * side + h) / k;
                    let y = lip[1] + k * (-0.16 * x + 9.0 * (x - 0.034).max(0.0).powi(2) * l.curl) + 0.18 * (root[1] - lip[1]) * (1.0 - s / length);
                    let f = (s / length).min(1.0);
                    let aim = norm([side, (y - p[1]) / h.max(1e-5) * 0.5, -0.35 * f]);
                    d = norm(lerp(d, aim, 0.25 + 0.45 * f));
                } else {
                    // Weight takes over with length; the beard narrows towards its tip.
                    let pull = 1.0 - (-h / hang).exp();
                    let gather = [-p[0] * 7.0 * (s / (0.6 * chin + 0.03)).min(1.0) / k, -1.0, 0.10];
                    d = norm(lerp(d, norm(gather), pull));
                }
                p = add(p, mul(d, h));
                // Never into the face, throat or chest.
                let off = dot(sub(p, root), n);
                let free = (0.0006 + 0.0022 * level + 0.05 * chin.min(0.08)) * k;
                if s < 0.03 * k && off < free {
                    p = add(p, mul(n, free - off));
                }
                if s > 0.012 * k && l.curl == 0.0 {
                    let z = chest.front(p[0], p[1]) + (0.004 + 0.012 * level) * k;
                    if p[2] < z && p[1] < root[1] && z - p[2] < 0.12 * k {
                        p[2] += (z - p[2]) * (s / (0.03 * k)).min(1.0);
                    }
                }
                line.push((p, d));
            }
            // The strip, facing away from the skin.
            let column = (rng.unit() * COLUMNS as f32) as usize % COLUMNS;
            let (u0, u1) = (column as f32 / COLUMNS as f32, (column + 1) as f32 / COLUMNS as f32);
            let (u0, u1) = if rng.chance(0.5) { (u0, u1) } else { (u1, u0) };
            let first = mesh.positions.len() as u32;
            let twist = rng.normal(0.35);
            let wide = width * rng.range(0.8, 1.2);
            for (i, &(p, d)) in line.iter().enumerate() {
                let f = i as f32 / segments as f32;
                let out = norm(add(mul(n, 1.0 - 0.7 * (f * length / hang).min(1.0)), [p[0] * 4.0 / k, 0.05, 0.75 * (f * length / hang).min(1.0)]));
                let across = norm(cross(perp(out, d), d));
                let across = norm(add(across, mul(perp(out, d), twist)));
                let half = mul(across, 0.5 * wide * (1.0 - 0.35 * f));
                let v = LAYER_V + 0.02 + (0.97 - LAYER_V - 0.02) * f;
                // Shaded like one soft mass, not like separate cards.
                let soft = norm(add(out, mul(across, 0.12 * twist)));
                mesh.vertex(sub(p, half), [u0, v], attach, NO_BONES);
                mesh.vertex(add(p, half), [u1, v], attach, NO_BONES);
                shade.extend([soft, soft]);
            }
            for i in 0..segments as u32 {
                let q = first + i * 2;
                mesh.indices.extend_from_slice(&[q, q + 1, q + 2, q + 1, q + 3, q + 2]);
            }
        }
    }
    let mut out = mesh.finish("Beard", color, 0.62);
    out.normals = shade;
    out.texture = Some(texture());
    out.alpha = AlphaMode::Clip;
    out.double_sided = true;
    // Strips face the way they are lit.
    for t in out.indices.chunks_exact_mut(3) {
        let [p, q, r] = [t[0], t[1], t[2]].map(|i| out.positions[i as usize]);
        if dot(cross(sub(q, p), sub(r, p)), out.normals[t[0] as usize]) < 0.0 {
            t.swap(1, 2);
        }
    }
    Some(out)
}
