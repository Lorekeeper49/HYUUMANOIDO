"""Writes tiny stand-ins for downloaded pose models, one per form that
crates/hyuu-vision/src/pose_model.rs understands. Each "finds" all 17 joints
at the brightest spot of the picture, so tests can check where that ends up.

    python pose_fixtures.py
"""

import os

import numpy as np
import onnx
from onnx import TensorProto as T
from onnx import helper as h
from onnx import numpy_helper as nh

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../crates/hyuu-vision/tests/data")


def save(name, nodes, inputs, outputs, consts):
    g = h.make_graph(nodes, name, inputs, outputs, [nh.from_array(np.asarray(v), k) for k, v in consts.items()])
    m = h.make_model(g, opset_imports=[h.make_opsetid("", 13)], ir_version=8)
    onnx.checker.check_model(m)
    onnx.save(m, os.path.join(OUT, name + ".onnx"))


def main():
    os.makedirs(OUT, exist_ok=True)
    # MoveNet: whole numbers 0..255, colours last; answers rows of y, x, score.
    n = 192
    at = ((np.arange(n) + 0.5) / n).astype(np.float32)
    save(
        "pose_rows",
        [
            h.make_node("Cast", ["input"], ["f"], to=T.FLOAT),
            h.make_node("ReduceMean", ["f"], ["m"], axes=[3], keepdims=0),
            # Only what is brighter than 200 counts.
            h.make_node("Sub", ["m", "two"], ["s"]),
            h.make_node("Relu", ["s"], ["b"]),
            h.make_node("ReduceSum", ["b"], ["sum"], keepdims=0),
            h.make_node("Mul", ["b", "ys"], ["by"]),
            h.make_node("Mul", ["b", "xs"], ["bx"]),
            h.make_node("ReduceSum", ["by"], ["sy"], keepdims=0),
            h.make_node("ReduceSum", ["bx"], ["sx"], keepdims=0),
            h.make_node("Div", ["sy", "sum"], ["y"]),
            h.make_node("Div", ["sx", "sum"], ["x"]),
            h.make_node("Reshape", ["y", "one"], ["y1"]),
            h.make_node("Reshape", ["x", "one"], ["x1"]),
            h.make_node("Concat", ["y1", "x1", "score"], ["row"], axis=3),
            h.make_node("Expand", ["row", "all"], ["output"]),
        ],
        [h.make_tensor_value_info("input", T.INT32, [1, n, n, 3])],
        [h.make_tensor_value_info("output", T.FLOAT, [1, 1, 17, 3])],
        {
            "two": np.float32(200),
            "ys": at.reshape(1, n, 1),
            "xs": at.reshape(1, 1, n),
            "one": np.array([1, 1, 1, 1], np.int64),
            "score": np.full((1, 1, 1, 1), 0.9, np.float32),
            "all": np.array([1, 1, 17, 3], np.int64),
        },
    )
    # HRNet and the like: colours first, a quarter size heat map per joint.
    save(
        "pose_maps",
        [
            h.make_node("AveragePool", ["input"], ["p"], kernel_shape=[4, 4], strides=[4, 4]),
            h.make_node("ReduceMean", ["p"], ["m"], axes=[1], keepdims=1),
            h.make_node("Expand", ["m", "all"], ["output"]),
        ],
        [h.make_tensor_value_info("input", T.FLOAT, [1, 3, 256, 192])],
        [h.make_tensor_value_info("output", T.FLOAT, [1, 17, 64, 48])],
        {"all": np.array([1, 17, 64, 48], np.int64)},
    )
    # RTMPose: one row over x and one over y per joint; the batch size is left open.
    save(
        "pose_axes",
        [
            h.make_node("ReduceMean", ["input"], ["m"], axes=[1], keepdims=0),
            h.make_node("ReduceMax", ["m"], ["mx"], axes=[1], keepdims=1),
            h.make_node("ReduceMax", ["m"], ["my"], axes=[2], keepdims=0),
            h.make_node("Reshape", ["my", "flat"], ["my1"]),
            h.make_node("Expand", ["mx", "allx"], ["simcc_x"]),
            h.make_node("Expand", ["my1", "ally"], ["simcc_y"]),
        ],
        [h.make_tensor_value_info("input", T.FLOAT, ["batch", 3, 256, 192])],
        [h.make_tensor_value_info("simcc_x", T.FLOAT, ["batch", 17, 192]), h.make_tensor_value_info("simcc_y", T.FLOAT, ["batch", 17, 256])],
        {"flat": np.array([1, 1, 256], np.int64), "allx": np.array([1, 17, 192], np.int64), "ally": np.array([1, 17, 256], np.int64)},
    )
    # Something else entirely.
    save(
        "not_pose",
        [h.make_node("Relu", ["input"], ["output"])],
        [h.make_tensor_value_info("input", T.FLOAT, [1, 3, 256, 256])],
        [h.make_tensor_value_info("output", T.FLOAT, [1, 3, 256, 256])],
        {},
    )


if __name__ == "__main__":
    main()
