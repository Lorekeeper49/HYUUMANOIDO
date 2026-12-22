"""Trains the image reader on pictures from tools/render-training.

    python train.py --epochs 8            (resumes from runs/<name>/last.pt)
    python train.py --measure              (only measures the best model)
"""

import argparse
import copy
import json
import math
import os
import time

import numpy as np
import torch
import torch.nn.functional as F

from data import Pictures, feed
from looks import look
from net import Reader

HERE = os.path.dirname(os.path.abspath(__file__))


def losses(out, mask, numbers, chosen, points, sizes):
    m, p, mean, logsd, logits, inside = out
    total = {}
    # Thin parts (eyes, beards) would be drowned out by the background.
    w = torch.ones(m.shape[1], device=m.device)
    w[0], w[4] = 0.6, 3.0
    total["mask"] = F.cross_entropy(m.float(), mask, weight=w)
    isin = ((points > 0) & (points < 1)).all(2)
    d = (p[..., :2] - points).abs().sum(2)
    s = p[..., 2].clamp(0.004, 1)
    k = isin.float()
    total["points"] = ((d / s + torch.log(s / 0.02)) * k).sum() / k.sum().clamp(min=1) * 0.25 + (d * k).sum() / k.sum().clamp(min=1) * 4
    total["inside"] = F.binary_cross_entropy_with_logits(inside.float(), k) * 0.5
    known = ~torch.isnan(numbers)
    y = torch.where(known, numbers, torch.zeros_like(numbers))
    ls = logsd.float().clamp(-4, 1)
    e = (mean.float() - y).abs()
    # Laplace: how sure it is comes out as a calibrated spread.
    total["numbers"] = ((e * torch.exp(-ls) + ls) * known).sum() / known.sum() + 0.5 * (e * known).sum() / known.sum()
    c, at = 0.0, 0
    for i, n in enumerate(sizes):
        t = chosen[:, i]
        if (t >= 0).any():
            c = c + F.cross_entropy(logits[:, at : at + n].float(), t, ignore_index=-1)
        at += n
    total["choices"] = c / len(sizes) * 1.5
    return total


@torch.no_grad()
def measure(model, pictures, limit=4000, batch=64):
    """Errors on pictures it never saw, separately for whole pictures and close-ups."""
    model.eval()
    L = pictures.layout
    order = np.random.default_rng(0).permutation(len(pictures))[:limit]
    torch.manual_seed(0)
    dev = next(model.parameters()).device
    err, seen, right, asked, pts, ins = {}, {}, {}, {}, {0: [], 1: []}, []
    inter, union = torch.zeros(len(L["parts"]), device=dev), torch.zeros(len(L["parts"]), device=dev)
    for rgba, mask, near, numbers, chosen, points in feed(pictures, order, batch):
        rgba, mask, near, numbers, chosen, points = [t.to(dev) for t in (rgba, mask, near, numbers, chosen, points)]
        x = look(rgba.permute(0, 3, 1, 2).float() / 255, near).contiguous(memory_format=torch.channels_last)
        with torch.autocast("cuda", torch.bfloat16):
            m, p, mean, _, logits, inside = model(x, near)
        got = m.argmax(1)
        for k in range(len(L["parts"])):
            inter[k] += ((got == k) & (mask == k)).sum()
            union[k] += ((got == k) | (mask == k)).sum()
        isin = ((points > 0) & (points < 1)).all(2)
        ins.append(((inside > 0) == isin).float().mean().item())
        d = torch.linalg.vector_norm(p[..., :2] - points, dim=2)
        known = ~torch.isnan(numbers)
        for v in (0, 1):
            sel = near == v
            pts[v].append(d[sel][isin[sel]].cpu())
            e = torch.where(known, (mean.float() - numbers).abs(), torch.zeros_like(numbers))[sel]
            err[v] = err.get(v, 0) + e.sum(0)
            seen[v] = seen.get(v, 0) + known[sel].sum(0)
            at = 0
            for i, c in enumerate(L["choices"]):
                t = chosen[sel, i]
                g = logits[sel, at : at + len(c["options"])].argmax(1)
                right[v, i] = right.get((v, i), 0) + ((g == t) & (t >= 0)).sum().item()
                asked[v, i] = asked.get((v, i), 0) + (t >= 0).sum().item()
                at += len(c["options"])
    lab = pictures.labels[:, : len(L["numbers"])]
    base = np.nanmean(np.abs(lab - np.nanmedian(lab, 0)), 0)
    r = {"parts": {p: round((inter[k] / union[k].clamp(min=1)).item(), 3) for k, p in enumerate(L["parts"])}, "inside": round(float(np.mean(ins)), 3)}
    for v, name in ((0, "whole"), (1, "head")):
        q = torch.cat(pts[v])
        e = (err[v] / seen[v].clamp(min=1)).cpu().numpy()
        r[name] = {
            "points_median": round(q.median().item(), 4),
            "points_90": round(q.quantile(0.9).item(), 4) if len(q) < 2**24 else None,
            # Share of the usual spread that is explained: 0 = a guess, 1 = perfect.
            "numbers": {n: round(float(1 - e[i] / base[i]), 3) for i, n in enumerate(L["numbers"])},
            "choices": {c["key"]: round(right[v, i] / max(asked[v, i], 1), 3) for i, c in enumerate(L["choices"])},
        }
    model.train()
    return r


def brief(r):
    f = lambda d: sum(d.values()) / len(d)
    return " ".join([f"parts {f(r['parts']):.3f} inside {r['inside']:.3f}"] + [f"| {n}: points {r[n]['points_median']:.4f}/{r[n]['points_90']:.4f} numbers {f(r[n]['numbers']):.3f} choices {f(r[n]['choices']):.3f}" for n in ("whole", "head")])


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--data", default=os.path.join(HERE, "data/train"))
    a.add_argument("--val", default=os.path.join(HERE, "data/val"))
    a.add_argument("--name", default="reader")
    a.add_argument("--epochs", type=float, default=8)
    a.add_argument("--batch", type=int, default=64)
    a.add_argument("--rate", type=float, default=1.5e-3)
    a.add_argument("--measure", action="store_true")
    o = a.parse_args()
    run = os.path.join(HERE, "runs", o.name)
    os.makedirs(run, exist_ok=True)
    torch.backends.cudnn.benchmark = True
    # Better to stop than to swap video memory and crawl.
    torch.cuda.set_per_process_memory_fraction(0.92)
    val = Pictures(o.val)
    L = val.layout
    # Colours next to each other in memory: 10-30% faster here.
    model = Reader(L).cuda().to(memory_format=torch.channels_last)
    smooth = copy.deepcopy(model).eval().requires_grad_(False)
    if o.measure:
        smooth.load_state_dict(torch.load(os.path.join(run, "last.pt"), weights_only=True)["smooth"])
        r = measure(smooth, val)
        json.dump(r, open(os.path.join(run, "report.json"), "w"), indent=1)
        print(brief(r))
        return
    train = Pictures(o.data)
    assert train.layout == L, "the two sets were made by different versions"
    decay = [p for p in model.parameters() if p.dim() > 1]
    plain = [p for p in model.parameters() if p.dim() <= 1]
    opt = torch.optim.AdamW([{"params": decay, "weight_decay": 0.04}, {"params": plain, "weight_decay": 0}], lr=o.rate, betas=(0.9, 0.99), fused=True)
    per = len(train) // o.batch
    total = int(per * o.epochs)
    step = 0
    last = os.path.join(run, "last.pt")
    if os.path.exists(last):
        c = torch.load(last, weights_only=True)
        model.load_state_dict(c["model"]), smooth.load_state_dict(c["smooth"]), opt.load_state_dict(c["opt"])
        step = c["step"]
        print(f"resuming at step {step}")
    print(f"{len(train)} pictures, {total} steps", flush=True)
    start, first, sums = time.time(), step, {}
    save_every = max(200, per // 2)
    while step < total:
        order = np.random.default_rng(step).permutation(len(train))[: per * o.batch]
        for rgba, mask, near, numbers, chosen, points in feed(train, order, o.batch):
            rate = o.rate * min(1, (step + 1) / 600) * (0.02 + 0.98 * 0.5 * (1 + math.cos(math.pi * step / total)))
            for g in opt.param_groups:
                g["lr"] = rate
            rgba, mask, near, numbers, chosen, points = [t.cuda(non_blocking=True) for t in (rgba, mask, near, numbers, chosen, points)]
            with torch.no_grad():
                x = look(rgba.permute(0, 3, 1, 2).float() / 255, near).contiguous(memory_format=torch.channels_last)
            with torch.autocast("cuda", torch.bfloat16):
                out = model(x, near)
            parts = losses(out, mask.long(), numbers, chosen, points, model.choices)
            loss = sum(parts.values())
            opt.zero_grad(set_to_none=True)
            loss.backward()
            norm = torch.nn.utils.clip_grad_norm_(model.parameters(), 3.0)
            if torch.isfinite(norm):
                opt.step()
            step += 1
            with torch.no_grad():
                k = min(0.9995, 1 - 1 / (step + 10))
                for s, m in zip(smooth.state_dict().values(), model.state_dict().values()):
                    s.lerp_(m, 1 - k) if s.is_floating_point() else s.copy_(m)
            for n, v in parts.items():
                sums[n] = sums.get(n, 0) + v.detach()
            if step % 200 == 0:
                speed = (step - first) * o.batch / (time.time() - start)
                print(f"step {step}/{total} {speed:.0f}/s left {(total - step) * o.batch / speed / 60:.0f} min " + " ".join(f"{n} {v.item() / 200:.3f}" for n, v in sums.items()), flush=True)
                sums = {}
            if step % save_every == 0 or step == total:
                torch.save({"model": model.state_dict(), "smooth": smooth.state_dict(), "opt": opt.state_dict(), "step": step}, last + ".new")
                os.replace(last + ".new", last)
                r = measure(smooth, val, 1500 if step < total else 4000)
                json.dump(r, open(os.path.join(run, "report.json"), "w"), indent=1)
                print("measured:", brief(r), flush=True)
            if step >= total:
                break


if __name__ == "__main__":
    main()
