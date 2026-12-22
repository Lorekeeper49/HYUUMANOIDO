"""The image reader: a small residual network with a light decoder.

Everything is ordinary convolutions, so it exports to plain ONNX and runs
quickly on a CPU. It starts from random weights: nothing here comes from
anyone else's data or model.
"""

import torch
import torch.nn as nn
import torch.nn.functional as F


def conv(a, b, k=3, stride=1):
    return nn.Sequential(nn.Conv2d(a, b, k, stride, k // 2, bias=False), nn.BatchNorm2d(b), nn.SiLU(inplace=True))


class Block(nn.Module):
    def __init__(self, a, b, stride=1):
        super().__init__()
        self.first = conv(a, b, 3, stride)
        self.second = nn.Sequential(nn.Conv2d(b, b, 3, 1, 1, bias=False), nn.BatchNorm2d(b))
        nn.init.zeros_(self.second[1].weight)
        self.short = None if a == b and stride == 1 else nn.Sequential(nn.Conv2d(a, b, 1, bias=False), nn.BatchNorm2d(b))
        self.stride = stride

    def forward(self, x):
        y = self.second(self.first(x))
        if self.short is not None:
            x = self.short(F.avg_pool2d(x, 2) if self.stride == 2 else x)
        return F.silu(x + y)


class Reader(nn.Module):
    """Input: RGB 0..1, 256 x 256, and whether it is a close-up of the head."""

    def __init__(self, layout, widths=(64, 128, 256, 384), depths=(2, 2, 3, 2)):
        super().__init__()
        self.keypoints = len(layout["keypoints"])
        self.parts = len(layout["parts"])
        self.numbers = len(layout["numbers"])
        self.choices = [len(c["options"]) for c in layout["choices"]]
        self.stem = conv(4, 32, 3, 2)
        self.enter = conv(32, widths[0], 3, 2)
        stages, a = [], widths[0]
        for i, (w, d) in enumerate(zip(widths, depths)):
            stages.append(nn.Sequential(*[Block(a if j == 0 else w, w, 2 if i and j == 0 else 1) for j in range(d)]))
            a = w
        self.stages = nn.ModuleList(stages)
        d = 96
        self.sides = nn.ModuleList([nn.Conv2d(w, d, 1) for w in widths])
        self.mix = nn.ModuleList([conv(d, d) for _ in widths[:-1]])
        self.last = conv(d + 32, 48)
        self.mask = nn.Conv2d(48, self.parts, 1)
        self.points = nn.Conv2d(d, self.keypoints, 1)
        self.head = nn.Sequential(nn.Linear(2 * widths[-1] + self.keypoints * 3, 768), nn.SiLU(), nn.Dropout(0.1), nn.Linear(768, 2 * self.numbers + sum(self.choices) + self.keypoints))
        nn.init.normal_(self.head[-1].weight, std=0.01)
        nn.init.zeros_(self.head[-1].bias)

    def forward(self, image, closeup):
        x = image * 2 - 1
        flag = closeup.view(-1, 1, 1, 1).expand(-1, 1, x.shape[2], x.shape[3]) * 2 - 1
        fine = self.stem(torch.cat([x, flag], 1))
        y = self.enter(fine)
        feats = []
        for stage in self.stages:
            y = stage(y)
            feats.append(y)
        z = self.sides[-1](feats[-1])
        for i in range(len(feats) - 2, -1, -1):
            z = self.mix[i](F.interpolate(z, scale_factor=2.0, mode="nearest") + self.sides[i](feats[i]))
        # Key points: the average place of each heat map (64 x 64), and how
        # concentrated it is.
        heat = self.points(z).float()
        n, k, h, w = heat.shape
        p = torch.softmax(heat.reshape(n, k, h * w), 2)
        xs = (torch.arange(w, device=heat.device, dtype=torch.float32) + 0.5) / w
        gx, gy = xs.repeat(h), xs.repeat_interleave(w)
        px, py = (p * gx).sum(2), (p * gy).sum(2)
        # Summed from the middle: the difference of two big sums can come out
        # below zero on a CPU, and its root would spoil everything after it.
        spread = torch.sqrt((p * ((gx - px.unsqueeze(2)) ** 2 + (gy - py.unsqueeze(2)) ** 2)).sum(2) + 1e-6)
        points = torch.stack([px, py, spread], 2)
        mask = self.mask(self.last(torch.cat([F.interpolate(z, scale_factor=2.0, mode="nearest"), fine], 1)))
        top = feats[-1]
        pooled = torch.cat([top.mean((2, 3)), top.amax((2, 3)), points.reshape(n, -1).to(top.dtype)], 1)
        out = self.head(pooled)
        a, b = 2 * self.numbers, 2 * self.numbers + sum(self.choices)
        # The last one: whether each key point is inside the picture.
        return mask, points, out[:, : self.numbers], out[:, self.numbers : a], out[:, a:b], out[:, b:]
