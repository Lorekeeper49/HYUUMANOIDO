"""Writes the trained reader for the app: assets/reader/reader.onnx (weights
in half precision, to halve the download) and reader.json.

    python export.py [--name reader]
"""

import argparse
import json
import os
import sys

import numpy as np
import onnx
import onnxruntime
import torch
from onnx import TensorProto, helper, numpy_helper

from data import Pictures
from net import Reader

HERE = os.path.dirname(os.path.abspath(__file__))
OUTPUTS = ["mask", "points", "numbers", "spreads", "choices", "inside"]


def halve(model):
    """Stores big weights as 16-bit floats and widens them when loaded."""
    casts = []
    for w in model.graph.initializer:
        if w.data_type != TensorProto.FLOAT or np.prod(w.dims) < 1024:
            continue
        name = w.name
        half = numpy_helper.from_array(numpy_helper.to_array(w).astype(np.float16), name + "_half")
        w.CopyFrom(half)
        casts.append(helper.make_node("Cast", [name + "_half"], [name], to=TensorProto.FLOAT, name=name + "_widen"))
    nodes = casts + list(model.graph.node)
    del model.graph.node[:]
    model.graph.node.extend(nodes)
    return model


def main():
    # The exporter prints characters the Windows console can't show.
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    a = argparse.ArgumentParser()
    a.add_argument("--name", default="reader")
    a.add_argument("--data", default=os.path.join(HERE, "data/train"))
    a.add_argument("--val", default=os.path.join(HERE, "data/val"))
    a.add_argument("--out", default=os.path.join(HERE, "../../assets/reader"))
    o = a.parse_args()
    layout = json.load(open(os.path.join(o.data, "layout.json")))
    net = Reader(layout)
    net.load_state_dict(torch.load(os.path.join(HERE, "runs", o.name, "last.pt"), map_location="cpu", weights_only=True)["smooth"])
    net.eval()
    os.makedirs(o.out, exist_ok=True)
    path = os.path.join(o.out, "reader.onnx")
    image, close = torch.rand(1, 3, 256, 256), torch.zeros(1)
    torch.onnx.export(net, (image, close), path, input_names=["image", "closeup"], output_names=OUTPUTS, opset_version=18, dynamo=True, external_data=False, verbose=False)
    model = halve(onnx.load(path))
    del model.metadata_props[:]
    for n in model.graph.node:
        # Where the exporter found each step on this computer isn't needed.
        n.doc_string = ""
        del n.metadata_props[:]
    onnx.checker.check_model(model)
    onnx.save(model, path)

    session = onnxruntime.InferenceSession(path, providers=["CPUExecutionProvider"])
    # On real pictures: some faults only show when it is sure of what it sees.
    rgba, _, near, *_ = Pictures(o.val).batch(np.arange(64))
    alpha = rgba[..., 3:].float() / 255
    pictures = (rgba[..., :3].float() / 255 * alpha + 0.6 * (1 - alpha)).permute(0, 3, 1, 2)
    worst = 0.0
    for k in range(len(pictures)):
        image, close = pictures[k : k + 1].contiguous(), near[k : k + 1]
        got = session.run(None, {"image": image.numpy(), "closeup": close.numpy()})
        with torch.no_grad():
            want = net(image, close)
        assert all(np.isfinite(g).all() for g in got), f"picture {k} gives values that aren't numbers"
        worst = max(worst, *(float(np.abs(g - w.numpy()).max()) for g, w in zip(got, want)))
    assert worst < 0.1, f"the exported model differs by {worst}"

    # How far every number usually is from its middle, to judge readings by.
    n = len(layout["numbers"])
    width = n + len(layout["choices"]) + 4 * len(layout["keypoints"])
    rows = np.fromfile(os.path.join(o.data, "part00/labels.f32"), np.float32)
    rows = rows[: len(rows) // width * width].reshape(-1, width)[:, :n]
    usual = np.nanmean(np.abs(rows - np.nanmedian(rows, 0)), 0)
    json.dump({"layout": layout, "usual": [round(float(v), 4) for v in usual]}, open(os.path.join(o.out, "reader.json"), "w", newline="\n"), indent=1)
    print(f"{os.path.getsize(path) / 1e6:.1f} MB, differs by at most {worst:.4f}")


if __name__ == "__main__":
    main()
