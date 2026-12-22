//! Added pose models, with stand-ins written by
//! `tools/train-image-reader/pose_fixtures.py`: they put every joint on the
//! brightest spot.
#![cfg(feature = "onnx")]

use hyuu_core::surface::Image;
use hyuu_vision::labels::keypoint;
use hyuu_vision::pose_model::PoseModel;
use hyuu_vision::reading::{Area, Reading};

#[test]
fn joints_land_where_the_model_saw_them() {
    let (w, h) = (400u32, 700u32);
    let mut img = Image { width: w, height: h, rgba: [40, 40, 40, 255].repeat((w * h) as usize) };
    let spot = [262.0, 215.0];
    for y in 209..221 {
        for x in 256..268 {
            img.rgba[((y * w + x) * 4) as usize..][..3].fill(255);
        }
    }
    let start = Reading::by_hand(Area { x: 90.0, y: 60.0, w: 220.0, h: 560.0 });
    for (name, bytes) in [("rows", &include_bytes!("data/pose_rows.onnx")[..]), ("maps", include_bytes!("data/pose_maps.onnx")), ("axes", include_bytes!("data/pose_axes.onnx"))] {
        let model = PoseModel::new(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut r = start.clone();
        let n = model.improve(&img, &mut r).unwrap();
        assert_eq!(n, 14, "{name}");
        for joint in ["eye_l", "wrist_r", "ankle_l"] {
            let p = r.points[keypoint(joint)];
            assert!((p.x - spot[0]).abs() < 9.0 && (p.y - spot[1]).abs() < 9.0, "{name} {joint}: {p:?}");
        }
        // Points these models don't know stay.
        assert_eq!(r.points[keypoint("pelvis")], start.points[keypoint("pelvis")]);
    }
}

#[test]
fn other_files_are_refused() {
    assert!(PoseModel::new(b"not a model").is_err());
    let e = PoseModel::new(include_bytes!("data/not_pose.onnx")).err().unwrap();
    assert!(e.contains("17 usual joints"), "{e}");
}
