"""Turns the clean renders into the many looks pictures come in, on the GPU:
backgrounds, photo flaws, flat colour, line art, pencil and paint."""

import math

import torch
import torch.nn.functional as F


def rand(n, lo, hi, dev):
    return torch.rand(n, 1, 1, 1, device=dev) * (hi - lo) + lo


def noise(n, c, size, cells, dev):
    return F.interpolate(torch.rand(n, c, cells, cells, device=dev), size=(size, size), mode="bilinear", align_corners=False)


def blur(x, sigma):
    """One blur strength for the whole batch."""
    r = max(1, int(sigma * 2.5))
    t = torch.arange(-r, r + 1, device=x.device, dtype=x.dtype)
    k = torch.exp(-t * t / (2 * sigma * sigma))
    k = (k / k.sum()).view(1, 1, 1, -1).expand(x.shape[1], 1, 1, -1)
    x = F.conv2d(F.pad(x, (r, r, 0, 0), mode="replicate"), k, groups=x.shape[1])
    return F.conv2d(F.pad(x, (0, 0, r, r), mode="replicate"), k.transpose(2, 3), groups=x.shape[1])


def grey(x):
    return (x * x.new_tensor([0.299, 0.587, 0.114]).view(1, 3, 1, 1)).sum(1, keepdim=True)


def backgrounds(n, size, dev, images):
    kind = torch.rand(n, 1, 1, 1, device=dev)
    base = torch.rand(n, 3, 1, 1, device=dev)
    pale = torch.rand(n, 1, 1, 1, device=dev) < 0.35
    base = torch.where(pale, 1 - 0.12 * base, base)
    out = base.expand(n, 3, size, size).clone()
    # Gradient.
    a = torch.rand(n, 1, 1, 1, device=dev) * 2 * math.pi
    g = torch.linspace(-1, 1, size, device=dev)
    ramp = g.view(1, 1, 1, -1) * torch.cos(a) + g.view(1, 1, -1, 1) * torch.sin(a)
    other = torch.rand(n, 3, 1, 1, device=dev)
    t = (ramp * 0.5 + 0.5).clamp(0, 1)
    out = torch.where((kind > 0.35) & (kind < 0.55), base * (1 - t) + other * t, out)
    # Soft clouds of colour, like an out-of-focus room.
    soft = 0.65 * noise(n, 3, size, 4, dev) + 0.35 * noise(n, 3, size, 11, dev)
    out = torch.where((kind >= 0.55) & (kind < 0.72), soft, out)
    # Hard shapes: thresholded noise in two or three colours.
    cells = noise(n, 2, size, 9, dev)
    hard = torch.where(cells[:, :1] > 0.55, base, torch.where(cells[:, 1:] > 0.6, other, torch.rand(n, 3, 1, 1, device=dev)))
    out = torch.where((kind >= 0.72) & (kind < 0.84), hard, out)
    # Another picture of the batch, mixed up: busy, but no second figure.
    roll = images.roll(1, 0)
    k = size // 4
    bits = roll.reshape(n, 3, 4, k, 4, k)
    bits = bits[:, :, torch.randperm(4, device=dev)][:, :, :, :, torch.randperm(4, device=dev)].reshape(n, 3, size, size)
    return torch.where(kind >= 0.84, blur(bits, 1.5), out)


def look(rgba, closeup):
    """rgba: N x 4 x H x W, 0..1, straight alpha. Returns the picture."""
    n, _, size, _ = rgba.shape
    dev = rgba.device
    col, a = rgba[:, :3], rgba[:, 3:]
    full = col * a
    back = backgrounds(n, size, dev, full + (1 - a) * 0.5)
    pick = torch.rand(n, 1, 1, 1, device=dev)
    drawn_on = torch.rand(n, 1, 1, 1, device=dev) < 0.7

    # Edges of colour and of the figure, for everything drawn with lines.
    whole = full + (1 - a)
    g = grey(whole)
    s = blur(g, 0.8)
    dx, dy = s[..., :, 2:] - s[..., :, :-2], s[..., 2:, :] - s[..., :-2, :]
    edge = torch.sqrt(F.pad(dx, (1, 1, 0, 0)) ** 2 + F.pad(dy, (0, 0, 1, 1)) ** 2 + 1e-8)
    ea = F.max_pool2d(a, 3, 1, 1) + F.max_pool2d(-a, 3, 1, 1)
    strength = rand(n, 3.0, 9.0, dev)
    line = (edge * strength + ea * 0.9 - rand(n, 0.08, 0.3, dev)).clamp(0, 1)
    ink = torch.rand(n, 3, 1, 1, device=dev) * 0.3
    paper = 1 - torch.rand(n, 3, 1, 1, device=dev) * 0.12

    # Flat colour: few tones, clean areas.
    steps = torch.randint(3, 8, (n, 1, 1, 1), device=dev).float()
    smooth = blur(whole, 1.6)
    flat = torch.round(smooth * steps) / steps
    outlined = torch.rand(n, 1, 1, 1, device=dev) < 0.6
    flat = torch.where(outlined, flat * (1 - line) + ink * line, flat)
    # Line art, on paper; sometimes with a light wash of colour.
    wash = rand(n, 0.0, 1.0, dev)
    wash = torch.where(wash < 0.5, torch.zeros_like(wash), (wash - 0.5) * 1.2)
    art = paper * (1 - wash) + (1 - (1 - whole) * 0.6) * wash
    art = art * (1 - line) + ink * line
    # Pencil: grey tones as grain, plus lines.
    grain = torch.rand(n, 1, size, size, device=dev)
    tone = (g + (grain - 0.5) * 0.35).clamp(0, 1) * rand(n, 0.3, 0.7, dev)
    pencil = paper * ((1 - rand(n, 0.3, 0.7, dev)) + tone).clamp(0, 1) * (1 - 0.8 * line * (0.6 + 0.4 * grain))
    # Paint: strokes from blurring along and pushing pixels about.
    w = noise(n, 2, size, 40, dev) - 0.5
    gy, gx = torch.meshgrid(torch.linspace(-1, 1, size, device=dev), torch.linspace(-1, 1, size, device=dev), indexing="ij")
    grid = torch.stack([gx, gy], 2).unsqueeze(0) + (w * 0.05).permute(0, 2, 3, 1)
    paint = F.grid_sample(blur(whole, 1.0), grid, align_corners=True, padding_mode="border")
    paint = paint * (0.92 + 0.16 * noise(n, 1, size, 64, dev))

    fig = col
    fig = torch.where((pick > 0.52) & (pick <= 0.66), flat, fig)
    fig = torch.where((pick > 0.66) & (pick <= 0.76), art, fig)
    fig = torch.where((pick > 0.76) & (pick <= 0.84), pencil, fig)
    fig = torch.where(pick > 0.84, paint, fig)
    lines = (pick > 0.66) & (pick <= 0.84)
    back = torch.where(lines & drawn_on, paper, back)
    x = fig * a + back * (1 - a)

    # Colour cast, exposure, contrast, saturation.
    x = x * (1 + (torch.rand(n, 3, 1, 1, device=dev) - 0.5) * 0.16) * rand(n, 0.82, 1.15, dev)
    m = x.mean((2, 3), keepdim=True)
    x = (x - m) * rand(n, 0.8, 1.2, dev) + m
    gr = grey(x)
    sat = rand(n, 0.75, 1.25, dev)
    sat = torch.where(torch.rand(n, 1, 1, 1, device=dev) < 0.06, torch.zeros_like(sat), sat)
    x = gr + (x - gr) * sat
    # Low resolution (close-ups most of all), blur, noise.
    r = torch.rand(())
    if r < 0.45:
        low = int(size * (0.16 + 0.6 * float(torch.rand(()))))
        small = F.interpolate(x, size=(low, low), mode="area")
        poor = F.interpolate(small, size=(size, size), mode="bilinear", align_corners=False)
        x = torch.where(torch.rand(n, 1, 1, 1, device=dev) < torch.where(closeup.view(-1, 1, 1, 1) > 0.5, 0.75, 0.35), poor, x)
    x = x + torch.randn_like(x) * rand(n, 0.0, 0.04, dev)
    # Something in front of a corner of it now and then.
    if torch.rand(()) < 0.3:
        c = torch.rand(n, 2, 1, 1, device=dev) * 2 - 1
        h = torch.rand(n, 2, 1, 1, device=dev) * 0.18 + 0.05
        hit = ((gx.view(1, 1, size, size) - c[:, :1]).abs() < h[:, :1]) & ((gy.view(1, 1, size, size) - c[:, 1:]).abs() < h[:, 1:])
        hit = hit & (torch.rand(n, 1, 1, 1, device=dev) < 0.4)
        x = torch.where(hit, torch.rand(n, 3, 1, 1, device=dev), x)
    return x.clamp(0, 1)
