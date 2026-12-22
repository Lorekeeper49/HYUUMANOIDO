//! Pose models the user downloaded themselves (ONNX). They only find joints;
//! everything else still comes from the built-in reader and the fit.
//!
//! Understood are single-person models with the 17 COCO key points, in the
//! three usual forms, told apart by the shapes of their inputs and outputs:
//! - one row of (y, x, score) per joint (`1 x 1 x 17 x 3`, MoveNet);
//! - one heat map per joint (`1 x 17 x h x w`, HRNet, ViTPose, SimpleBaseline);
//! - one row over x and one over y per joint (two `1 x 17 x n`, RTMPose).

use std::sync::Mutex;

use hyuu_core::surface::Image;
use ort::session::Session;
use ort::value::TensorElementType;
use ort::value::{Tensor, ValueType};

use crate::labels::keypoint;
use crate::reader::{crop, session};
use crate::reading::{Area, Point, Reading};

const JOINTS: usize = 17;
/// Our name for each COCO key point.
const COCO: [Option<&str>; JOINTS] = [
    None,
    Some("eye_l"),
    Some("eye_r"),
    None,
    None,
    Some("shoulder_l"),
    Some("shoulder_r"),
    Some("elbow_l"),
    Some("elbow_r"),
    Some("wrist_l"),
    Some("wrist_r"),
    Some("hip_l"),
    Some("hip_r"),
    Some("knee_l"),
    Some("knee_r"),
    Some("ankle_l"),
    Some("ankle_r"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Rows,
    Maps,
    Axes,
}

pub struct PoseModel {
    session: Mutex<Session>,
    form: Form,
    /// Width and height of the picture it takes.
    size: (usize, usize),
    /// Colours last (N x H x W x 3) instead of first.
    last: bool,
    kind: TensorElementType,
    input: String,
}

impl PoseModel {
    pub fn new(model: &[u8]) -> Result<PoseModel, String> {
        let s = session(model)?;
        let not = |why: &str| format!("this isn't a pose model the program understands ({why})");
        let shape = |t: &ValueType| t.tensor_shape().map(|s| s.iter().copied().collect::<Vec<i64>>());
        let [input] = s.inputs() else { return Err(not("it needs one picture as its only input")) };
        let dims = shape(input.dtype()).filter(|d| d.len() == 4).ok_or_else(|| not("the input isn't a picture"))?;
        let kind = input.dtype().tensor_type().ok_or_else(|| not("the input isn't a picture"))?;
        if !matches!(kind, TensorElementType::Float32 | TensorElementType::Int32 | TensorElementType::Uint8) {
            return Err(not("the input has an unusual number format"));
        }
        let last = dims[3] == 3;
        if !last && dims[1] != 3 {
            return Err(not("the input isn't a colour picture"));
        }
        let outs: Vec<Vec<i64>> = s.outputs().iter().filter_map(|o| shape(o.dtype())).collect();
        let j = JOINTS as i64;
        let form = match outs.as_slice() {
            [a, ..] if a.len() == 4 && a[2] == j && a[3] == 3 => Form::Rows,
            [a, ..] if a.len() == 4 && a[1] == j => Form::Maps,
            [a, b, ..] if a.len() == 3 && b.len() == 3 && a[1] == j && b[1] == j => Form::Axes,
            _ => return Err(not("it doesn't give the 17 usual joints")),
        };
        // Sizes that are left open get the usual one.
        let (h, w) = if last { (dims[1], dims[2]) } else { (dims[2], dims[3]) };
        let usual = if form == Form::Rows { (192, 192) } else { (256, 192) };
        let side = |v: i64, u: i64| if v > 0 { v } else { u } as usize;
        let size = (side(w, usual.1), side(h, usual.0));
        if size.0.max(size.1) > 2048 {
            return Err(not("the input is too large"));
        }
        let input = input.name().to_string();
        Ok(PoseModel { session: Mutex::new(s), form, size, last, kind, input })
    }

    /// Finds the joints of the figure in `area`, in the picture's pixels.
    fn joints(&self, img: &Image, area: Area) -> Result<Vec<Option<Point>>, String> {
        let (w, h) = self.size;
        // The figure's box, widened to the model's shape.
        let long = w.max(h);
        let sq = (area.w / w as f32).max(area.h / h as f32) * long as f32 * 1.2;
        let square = Area { x: area.x + (area.w - sq) / 2.0, y: area.y + (area.h - sq) / 2.0, w: sq, h: sq };
        let all = crop(img, square, long);
        let (ox, oy) = ((long - w) / 2, (long - h) / 2);
        // These models were trained on ImageNet's colour scale; the first form takes 0..255.
        let (mean, std) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
        let at = |c: usize, x: usize, y: usize| {
            let v = all[(c * long + y + oy) * long + x + ox];
            if self.form == Form::Rows || self.kind != TensorElementType::Float32 { v * 255.0 } else { (v - mean[c]) / std[c] }
        };
        let mut data = Vec::with_capacity(3 * w * h);
        if self.last {
            (0..h).for_each(|y| (0..w).for_each(|x| data.extend((0..3).map(|c| at(c, x, y)))));
        } else {
            (0..3).for_each(|c| (0..h).for_each(|y| data.extend((0..w).map(|x| at(c, x, y)))));
        }
        let shape = if self.last { [1usize, h, w, 3] } else { [1usize, 3, h, w] };
        let fail = |e: ort::Error| format!("the pose model failed: {e}");
        let input: ort::value::DynTensor = match self.kind {
            TensorElementType::Int32 => Tensor::from_array((shape, data.iter().map(|v| *v as i32).collect::<Vec<_>>())).map_err(fail)?.upcast(),
            TensorElementType::Uint8 => Tensor::from_array((shape, data.iter().map(|v| *v as u8).collect::<Vec<_>>())).map_err(fail)?.upcast(),
            _ => Tensor::from_array((shape, data)).map_err(fail)?.upcast(),
        };
        let mut s = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let out = s.run(ort::inputs![self.input.as_str() => input]).map_err(fail)?;
        let get = |i: usize| -> Result<(Vec<usize>, Vec<f32>), String> {
            let (shape, v) = out[i].try_extract_tensor::<f32>().map_err(fail)?;
            Ok((shape.iter().map(|d| *d as usize).collect(), v.to_vec()))
        };
        // Share of the model's picture, and how sure it is.
        let mut found: Vec<Option<(f32, f32, f32)>> = Vec::with_capacity(JOINTS);
        let (dims, a) = get(0)?;
        let damaged = || "the pose model's answer has the wrong size".to_string();
        let peak = |v: &[f32]| v.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).map(|(i, m)| (i, *m)).unwrap_or((0, 0.0));
        match self.form {
            Form::Rows => {
                for r in a.chunks_exact(3).take(JOINTS) {
                    found.push(Some((r[1], r[0], r[2])));
                }
            }
            Form::Maps => {
                let (mh, mw) = (*dims.get(2).ok_or_else(damaged)?, *dims.get(3).ok_or_else(damaged)?);
                for m in a.chunks_exact((mh * mw).max(1)).take(JOINTS) {
                    let (i, v) = peak(m);
                    let (x, y) = (i % mw, i / mw);
                    // A quarter step towards the higher neighbour.
                    let lean = |a: Option<&f32>, b: Option<&f32>| match (a, b) {
                        (Some(a), Some(b)) => 0.25 * (b - a).signum(),
                        _ => 0.0,
                    };
                    let dx = if x > 0 && x + 1 < mw { lean(m.get(i - 1), m.get(i + 1)) } else { 0.0 };
                    let dy = if y > 0 && y + 1 < mh { lean(m.get(i - mw), m.get(i + mw)) } else { 0.0 };
                    found.push(Some(((x as f32 + 0.5 + dx) / mw as f32, (y as f32 + 0.5 + dy) / mh as f32, v)));
                }
            }
            Form::Axes => {
                let (by, b) = get(1)?;
                let (nx, ny) = (*dims.get(2).ok_or_else(damaged)?, *by.get(2).ok_or_else(damaged)?);
                for (x, y) in a.chunks_exact(nx.max(1)).zip(b.chunks_exact(ny.max(1))).take(JOINTS) {
                    let ((i, u), (j, v)) = (peak(x), peak(y));
                    found.push(Some(((i as f32 + 0.5) / nx as f32, (j as f32 + 0.5) / ny as f32, u.min(v))));
                }
            }
        }
        if found.len() != JOINTS {
            return Err(damaged());
        }
        let k = sq / long as f32;
        Ok(found
            .into_iter()
            .map(|f| f.filter(|f| f.0.is_finite() && f.1.is_finite() && f.2.is_finite()))
            .map(|f| f.map(|(x, y, s)| Point { x: square.x + (ox as f32 + x * w as f32) * k, y: square.y + (oy as f32 + y * h as f32) * k, spread: 0.012 * area.w.max(area.h), seen: s.clamp(0.0, 1.0) }))
            .collect())
    }

    /// Puts the model's joints into a reading where it is sure of them.
    pub fn improve(&self, img: &Image, r: &mut Reading) -> Result<usize, String> {
        let area = r.mask.figure().unwrap_or(r.mask.area);
        let joints = self.joints(img, area)?;
        let mut n = 0;
        for (p, name) in joints.iter().zip(COCO) {
            if let (Some(p), Some(name)) = (p, name) {
                if p.seen > 0.3 {
                    r.points[keypoint(name)] = Point { seen: p.seen.max(0.6), ..*p };
                    n += 1;
                }
            }
        }
        Ok(n)
    }
}
