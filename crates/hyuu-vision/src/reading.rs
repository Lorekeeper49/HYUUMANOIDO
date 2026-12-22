//! What was read from a picture, whoever read it: the built-in reader, a
//! downloaded one, or the user by hand.

use hyuu_core::surface::Image;
use serde::{Deserialize, Serialize};

use crate::labels::{Part, KEYPOINTS, NUMBERS};

/// A joint in the picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Pixels from the picture's top left corner.
    pub x: f32,
    pub y: f32,
    /// How far off it may be, pixels.
    pub spread: f32,
    /// How sure it is in the picture at all, 0..1.
    pub seen: f32,
}

/// A rectangle of the picture, pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub fn whole(img: &Image) -> Area {
        Area { x: 0.0, y: 0.0, w: img.width as f32, h: img.height as f32 }
    }

    /// The square with the same middle, `k` times its longer side.
    pub fn square(&self, k: f32) -> Area {
        let s = self.w.max(self.h).max(1.0) * k;
        Area { x: self.x + (self.w - s) / 2.0, y: self.y + (self.h - s) / 2.0, w: s, h: s }
    }
}

/// What each part of an area shows, as rows of [`Part`] numbers from the top.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub area: Area,
    pub width: usize,
    pub height: usize,
    /// Base64 in files and messages.
    #[serde(with = "packed")]
    pub parts: Vec<u8>,
}

mod packed {
    use serde::{Deserialize, Deserializer, Serializer};

    // Runs of (part, count): masks are mostly large areas.
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        let mut runs: Vec<u32> = Vec::new();
        for &p in v {
            let n = runs.len();
            if n >= 2 && runs[n - 2] == p as u32 {
                runs[n - 1] += 1;
            } else {
                runs.extend([p as u32, 1]);
            }
        }
        s.collect_seq(runs)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<u8>, D::Error> {
        let runs = Vec::<u32>::deserialize(d)?;
        let total: u64 = runs.chunks_exact(2).map(|r| r[1] as u64).sum();
        if total > 1 << 24 || runs.iter().step_by(2).any(|p| *p > 255) {
            return Err(serde::de::Error::custom("bad mask"));
        }
        Ok(runs.chunks_exact(2).flat_map(|r| std::iter::repeat_n(r[0] as u8, r[1] as usize)).collect())
    }
}

impl Mask {
    pub fn check(&self) -> Result<(), String> {
        let a = self.area;
        if self.width == 0 || self.height == 0 || self.parts.len() != self.width * self.height || ![a.x, a.y, a.w, a.h].iter().all(|v| v.is_finite()) || a.w <= 0.0 || a.h <= 0.0 {
            return Err("the picture's outline doesn't fit together".into());
        }
        Ok(())
    }

    /// What a point of the picture shows; background outside the mask.
    pub fn at(&self, x: f32, y: f32) -> u8 {
        let u = (x - self.area.x) / self.area.w * self.width as f32;
        let v = (y - self.area.y) / self.area.h * self.height as f32;
        if u < 0.0 || v < 0.0 || u >= self.width as f32 || v >= self.height as f32 {
            return 0;
        }
        self.parts[v as usize * self.width + u as usize]
    }

    /// The box around the largest connected thing that isn't background.
    pub fn figure(&self) -> Option<Area> {
        let (w, h) = (self.width, self.height);
        let mut seen = vec![false; w * h];
        let mut best: Option<(usize, [usize; 4])> = None;
        for start in 0..w * h {
            if seen[start] || self.parts[start] == 0 {
                continue;
            }
            let (mut n, mut b, mut stack) = (0, [w, h, 0, 0], vec![start]);
            seen[start] = true;
            while let Some(i) = stack.pop() {
                let (x, y) = (i % w, i / w);
                n += 1;
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
                for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                    if ok && !seen[j] && self.parts[j] != 0 {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            if best.as_ref().is_none_or(|(m, _)| n > *m) {
                best = Some((n, b));
            }
        }
        let (n, b) = best?;
        if n < 24 {
            return None;
        }
        let (sx, sy) = (self.area.w / w as f32, self.area.h / h as f32);
        Some(Area { x: self.area.x + b[0] as f32 * sx, y: self.area.y + b[1] as f32 * sy, w: (b[2] - b[0] + 1) as f32 * sx, h: (b[3] - b[1] + 1) as f32 * sy })
    }

    /// A mask from an outline drawn by hand (picture pixels): inside it, `of`
    /// tells the part where it saw one, and the rest counts as clothing.
    pub fn from_outline(outline: &[[f32; 2]], area: Area, size: usize, of: Option<&Mask>) -> Mask {
        let k = size as f32 / area.w.max(area.h);
        let (width, height) = (((area.w * k).round() as usize).max(1), ((area.h * k).round() as usize).max(1));
        let mut parts = vec![0u8; width * height];
        for y in 0..height {
            let py = area.y + (y as f32 + 0.5) / height as f32 * area.h;
            let mut cuts: Vec<f32> = (0..outline.len())
                .filter_map(|i| {
                    let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                    ((a[1] <= py) != (b[1] <= py)).then(|| a[0] + (py - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
                })
                .collect();
            cuts.sort_by(f32::total_cmp);
            for x in 0..width {
                let px = area.x + (x as f32 + 0.5) / width as f32 * area.w;
                if cuts.iter().take_while(|c| **c < px).count() % 2 == 1 {
                    let p = of.map_or(0, |m| m.at(px, py));
                    parts[y * width + x] = if p == 0 { Part::Top as u8 } else { p };
                }
            }
        }
        Mask { area, width, height, parts }
    }

    /// The figure's outline as a loop of at most `most` points, picture pixels.
    pub fn outline(&self, most: usize) -> Vec<[f32; 2]> {
        let Some(b) = self.figure() else { return Vec::new() };
        let (w, h) = (self.width as i32, self.height as i32);
        let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && self.parts[(y * w + x) as usize] != 0;
        // Walk around the figure from its top row, keeping it on the right.
        let to = |v: f32, o: f32, s: f32, n: usize| ((v - o) / s * n as f32).round() as i32;
        let (bx, by) = (to(b.x, self.area.x, self.area.w, self.width), to(b.y, self.area.y, self.area.h, self.height));
        let Some(sx) = (bx..w).find(|x| inside(*x, by)) else { return Vec::new() };
        // Corners of cells; direction 0 = right, 1 = down, 2 = left, 3 = up.
        let (mut x, mut y, mut d) = (sx, by, 0);
        let mut loop_ = Vec::new();
        for _ in 0..4 * (w + h) * 8 {
            loop_.push([x as f32, y as f32]);
            // Cells ahead of the corner, to the left and to the right.
            let (l, r) = match d {
                0 => ((x, y - 1), (x, y)),
                1 => ((x, y), (x - 1, y)),
                2 => ((x - 1, y), (x - 1, y - 1)),
                _ => ((x - 1, y - 1), (x, y - 1)),
            };
            d = if inside(l.0, l.1) { (d + 3) % 4 } else if inside(r.0, r.1) { d } else { (d + 1) % 4 };
            match d {
                0 => x += 1,
                1 => y += 1,
                2 => x -= 1,
                _ => y -= 1,
            }
            if (x, y) == (sx, by) {
                break;
            }
        }
        let mut tolerance = 0.8;
        let mut line = simplify(&loop_, tolerance);
        while line.len() > most {
            tolerance *= 1.35;
            line = simplify(&loop_, tolerance);
        }
        line.into_iter().map(|p| [self.area.x + p[0] / w as f32 * self.area.w, self.area.y + p[1] / h as f32 * self.area.h]).collect()
    }
}

/// Douglas-Peucker on a closed loop.
fn simplify(p: &[[f32; 2]], tolerance: f32) -> Vec<[f32; 2]> {
    fn part(p: &[[f32; 2]], t: f32, out: &mut Vec<[f32; 2]>) {
        let (a, b) = (p[0], p[p.len() - 1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt();
        let far = |q: [f32; 2]| if l < 1e-6 { ((q[0] - a[0]).powi(2) + (q[1] - a[1]).powi(2)).sqrt() } else { ((q[0] - a[0]) * dy - (q[1] - a[1]) * dx).abs() / l };
        let i = (1..p.len().saturating_sub(1)).max_by(|i, j| far(p[*i]).total_cmp(&far(p[*j])));
        match i {
            Some(i) if far(p[i]) > t => {
                part(&p[..=i], t, out);
                part(&p[i..], t, out);
            }
            _ => out.push(a),
        }
    }
    if p.len() < 4 {
        return p.to_vec();
    }
    let half = p.len() / 2;
    let mut out = Vec::new();
    part(&p[..=half], tolerance, &mut out);
    let back: Vec<[f32; 2]> = p[half..].iter().chain(&p[..1]).copied().collect();
    part(&back, tolerance, &mut out);
    out
}

/// A value and how far off it may be.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Estimate {
    pub value: f32,
    pub spread: f32,
}

/// Everything read from one picture of a figure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// In the order of [`KEYPOINTS`].
    pub points: Vec<Point>,
    pub mask: Mask,
    /// A finer mask of the head.
    pub head: Option<Mask>,
    /// In the order of [`NUMBERS`], in the network's units; empty without a reader.
    pub numbers: Vec<Estimate>,
    /// Chances of every option of every choice; empty without a reader.
    pub choices: Vec<Vec<f32>>,
    /// Which way it faces, degrees (see [`crate::picture::Camera::yaw`]), and
    /// how far off that may be.
    pub yaw: Estimate,
}

impl Reading {
    pub fn check(&self, img: &Image) -> Result<(), String> {
        let far = 8.0 * (img.width.max(img.height)) as f32;
        let fine = |p: &Point| [p.x, p.y, p.spread, p.seen].iter().all(|v| v.is_finite()) && p.x.abs() < far && p.y.abs() < far;
        if self.points.len() != KEYPOINTS.len() || !self.points.iter().all(fine) {
            return Err("the picture's points are damaged".into());
        }
        if !(self.numbers.is_empty() || self.numbers.len() == NUMBERS.len()) || !self.numbers.iter().all(|e| e.value.is_finite() && e.spread.is_finite() && e.spread > 0.0) || !self.yaw.value.is_finite() || !self.yaw.spread.is_finite() {
            return Err("the picture's values are damaged".into());
        }
        self.mask.check()?;
        self.head.as_ref().map_or(Ok(()), Mask::check)
    }

    pub fn number(&self, key: &str) -> Option<Estimate> {
        NUMBERS.iter().position(|n| n.key == key).and_then(|i| self.numbers.get(i)).copied()
    }

    /// A starting point for reading a picture by hand: a standing figure
    /// that fills `area`.
    pub fn by_hand(area: Area) -> Reading {
        // Middle of a front view: x as a share of the height from the middle.
        const AT: [(f32, f32); 23] = [
            (0.0, 0.01), (0.0, 0.135), (0.0, 0.18), (0.018, 0.07), (-0.018, 0.07), (0.0, 0.25), (0.0, 0.47),
            (0.10, 0.2), (-0.10, 0.2), (0.16, 0.34), (-0.16, 0.34), (0.21, 0.47), (-0.21, 0.47), (0.24, 0.53), (-0.24, 0.53),
            (0.055, 0.5), (-0.055, 0.5), (0.07, 0.72), (-0.07, 0.72), (0.08, 0.95), (-0.08, 0.95), (0.09, 0.99), (-0.09, 0.99),
        ];
        let (cx, h) = (area.x + area.w / 2.0, area.h);
        let points: Vec<Point> = AT.iter().map(|(x, y)| Point { x: cx + x * h, y: area.y + y * h, spread: 0.012 * h, seen: 1.0 }).collect();
        // A rough outline: thick lines along the bones.
        let size = 128usize;
        let sq = area.square(1.1);
        let mut parts = vec![0u8; size * size];
        use crate::labels::keypoint as k;
        let lines = [
            ("head_top", "chin", 0.055), ("chin", "chest", 0.035), ("shoulder_l", "shoulder_r", 0.04), ("chest", "pelvis", 0.075), ("hip_l", "hip_r", 0.05),
            ("shoulder_l", "elbow_l", 0.03), ("shoulder_r", "elbow_r", 0.03), ("elbow_l", "wrist_l", 0.022), ("elbow_r", "wrist_r", 0.022), ("wrist_l", "knuckles_l", 0.02), ("wrist_r", "knuckles_r", 0.02),
            ("hip_l", "knee_l", 0.045), ("hip_r", "knee_r", 0.045), ("knee_l", "ankle_l", 0.03), ("knee_r", "ankle_r", 0.03), ("ankle_l", "toes_l", 0.012), ("ankle_r", "toes_r", 0.012),
        ];
        for (i, p) in parts.iter_mut().enumerate() {
            let q = [sq.x + (i % size) as f32 / size as f32 * sq.w, sq.y + (i / size) as f32 / size as f32 * sq.h];
            let near = lines.iter().any(|(a, b, r)| {
                let (a, b) = (points[k(a)], points[k(b)]);
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                // The head is round: its line ends short of the top.
                let inset = if *r == 0.055 { 0.42 } else { 0.0 };
                let t = (((q[0] - a.x) * dx + (q[1] - a.y) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(inset, 1.0 - inset);
                ((q[0] - a.x - t * dx).powi(2) + (q[1] - a.y - t * dy).powi(2)).sqrt() < r * h
            });
            *p = if near { Part::Top as u8 } else { 0 };
        }
        Reading {
            points,
            mask: Mask { area: sq, width: size, height: size, parts },
            head: None,
            numbers: Vec::new(),
            choices: Vec::new(),
            yaw: Estimate { value: 0.0, spread: 12.0 },
        }
    }
}

/// Finds separate figures on a plain sheet (front, side and back views next
/// to each other). A single figure on plain paper gives its own area, other
/// pictures the whole picture.
pub fn figures(img: &Image) -> Vec<Area> {
    let (w, h) = (img.width as usize, img.height as usize);
    let whole = vec![Area::whole(img)];
    if w < 32 || h < 32 {
        return whole;
    }
    let px = |x: usize, y: usize| {
        let p = &img.rgba[(y * w + x) * 4..][..4];
        // See-through counts as white paper.
        let a = p[3] as f32 / 255.0;
        [0, 1, 2].map(|k| p[k] as f32 * a + 255.0 * (1.0 - a))
    };
    let border: Vec<[f32; 3]> = (0..w).step_by(3).flat_map(|x| [px(x, 0), px(x, h - 1)]).chain((0..h).step_by(3).flat_map(|y| [px(0, y), px(w - 1, y)])).collect();
    let paper: [f32; 3] = std::array::from_fn(|k| {
        let mut v: Vec<f32> = border.iter().map(|p| p[k]).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    });
    let off = |p: [f32; 3]| (0..3).map(|k| (p[k] - paper[k]).abs()).fold(0.0, f32::max);
    if border.iter().filter(|p| off(**p) < 14.0).count() * 100 < border.len() * 88 {
        return whole;
    }
    // Cells with something in them, closed up a little, then joined.
    let n = 160usize;
    let cell = w.max(h) as f32 / n as f32;
    let (cw, ch) = ((w as f32 / cell).ceil() as usize, (h as f32 / cell).ceil() as usize);
    let mut on = vec![0u8; cw * ch];
    for y in 0..h {
        for x in 0..w {
            if off(px(x, y)) > 26.0 {
                on[(y as f32 / cell) as usize * cw + (x as f32 / cell) as usize] = 1;
            }
        }
    }
    // Columns with nothing in them separate the views.
    let used: Vec<bool> = (0..cw).map(|x| (0..ch).any(|y| on[y * cw + x] == 1)).collect();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (x, &u) in used.iter().enumerate() {
        match runs.last_mut() {
            Some(r) if u && r.1 + 1 == x => r.1 = x,
            _ if u => runs.push((x, x)),
            _ => {}
        }
    }
    let mut out: Vec<Area> = runs
        .iter()
        .filter_map(|&(a, b)| {
            let rows: Vec<usize> = (0..ch).filter(|y| (a..=b).any(|x| on[y * cw + x] == 1)).collect();
            let (top, bottom) = (*rows.first()?, *rows.last()?);
            Some(Area { x: a as f32 * cell, y: top as f32 * cell, w: (b - a + 1) as f32 * cell, h: (bottom - top + 1) as f32 * cell })
        })
        .collect();
    let tallest = out.iter().map(|a| a.h).fold(0.0, f32::max);
    // Notes, colour swatches and the like are much smaller than the figures.
    out.retain(|a| a.h > 0.6 * tallest && a.w > 0.08 * a.h && a.h > 0.25 * h as f32);
    if out.is_empty() || out.len() > 8 { whole } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_and_masks_go_back_and_forth() {
        let r = Reading::by_hand(Area { x: 100.0, y: 50.0, w: 300.0, h: 600.0 });
        let line = r.mask.outline(60);
        assert!((12..=60).contains(&line.len()), "{}", line.len());
        let again = Mask::from_outline(&line, r.mask.area, 128, Some(&r.mask));
        let same = again.parts.iter().zip(&r.mask.parts).filter(|(a, b)| (**a > 0) == (**b > 0)).count();
        assert!(same as f32 / again.parts.len() as f32 > 0.97, "{same}");
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Reading>(&json).unwrap(), r);
        let f = r.mask.figure().unwrap();
        assert!((f.h - 600.0).abs() < 25.0, "{f:?}");
    }

    #[test]
    fn finds_the_views_of_a_sheet() {
        let (w, h) = (900u32, 400u32);
        let mut img = Image { width: w, height: h, rgba: vec![245; (w * h * 4) as usize] };
        for (x0, x1) in [(60, 180), (380, 440), (640, 780)] {
            for y in 30..370 {
                for x in x0..x1 {
                    img.rgba[((y * w + x) * 4) as usize] = 90;
                }
            }
        }
        // A caption.
        for x in 500..560 {
            img.rgba[((380 * w + x) * 4) as usize] = 0;
        }
        let f = figures(&img);
        assert_eq!(f.len(), 3, "{f:?}");
        assert!((f[1].x - 380.0).abs() < 8.0);
        // One of them alone.
        let one = Image { width: 300, height: h, rgba: img.rgba.chunks_exact(w as usize * 4).flat_map(|r| &r[..1200]).copied().collect() };
        let f = figures(&one);
        assert!(f.len() == 1 && (f[0].x - 60.0).abs() < 8.0 && (f[0].h - 340.0).abs() < 12.0, "{f:?}");
    }
}
