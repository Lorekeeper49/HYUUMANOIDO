"""Reads what tools/render-training wrote."""

import glob
import json
import os

import numpy as np
import torch

S, M = 256, 128


class Pictures:
    def __init__(self, folder):
        self.layout = json.load(open(os.path.join(folder, "layout.json")))
        L = self.layout
        self.numbers, self.choices, self.points = len(L["numbers"]), len(L["choices"]), len(L["keypoints"])
        width = self.numbers + self.choices + 4 * self.points
        self.parts = []
        labels = []
        for d in sorted(glob.glob(os.path.join(folder, "part*"))):
            size = lambda f, row: os.path.getsize(os.path.join(d, f)) // row
            # Stops at the last complete row of every file.
            n = min(size("labels.f32", 4 * width), size("body.rgba", S * S * 4), size("head.rgba", S * S * 4), size("body.mask", M * M), size("head.mask", M * M))
            if n == 0:
                continue
            m = lambda f, *shape: np.memmap(os.path.join(d, f), np.uint8, "r", shape=(n, *shape))
            self.parts.append(((m("body.rgba", S, S, 4), m("head.rgba", S, S, 4)), (m("body.mask", M, M), m("head.mask", M, M))))
            labels.append(np.fromfile(os.path.join(d, "labels.f32"), np.float32, n * width).reshape(n, width))
        self.where = np.array([(p, i) for p, l in enumerate(labels) for i in range(len(l))], np.int64)
        self.labels = np.concatenate(labels)

    def __len__(self):
        """Every picture counts twice: whole and close up."""
        return 2 * len(self.where)

    def batch(self, ids):
        rgba = np.empty((len(ids), S, S, 4), np.uint8)
        mask = np.empty((len(ids), M, M), np.uint8)
        rows = np.empty((len(ids), self.labels.shape[1]), np.float32)
        near = np.empty(len(ids), np.float32)
        for k, j in enumerate(ids):
            j, c = int(j) // 2, int(j) % 2
            p, i = self.where[j]
            rgba[k], mask[k] = self.parts[p][0][c][i], self.parts[p][1][c][i]
            rows[k], near[k] = self.labels[j], c
        a, b = self.numbers, self.numbers + self.choices
        k = 2 * self.points
        points = np.where(near[:, None] > 0.5, rows[:, b + k : b + 2 * k], rows[:, b : b + k]).reshape(len(ids), self.points, 2)
        t = torch.from_numpy
        return t(rgba), t(mask), t(near), t(rows[:, :a].copy()), t(rows[:, a:b].astype(np.int64)), t(points.copy())


def feed(pictures, order, size, workers=5, ahead=10):
    """Batches read by a few threads, in order."""
    from collections import deque
    from concurrent.futures import ThreadPoolExecutor

    with ThreadPoolExecutor(workers) as pool:
        queue, at = deque(), 0
        while at < len(order) or queue:
            while at < len(order) and len(queue) < ahead:
                queue.append(pool.submit(pictures.batch, np.sort(order[at : at + size])))
                at += size
            yield queue.popleft().result()
