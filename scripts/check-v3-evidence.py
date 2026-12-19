#!/usr/bin/env python3
"""Gate for the v3 system-theme preview (theme card 3) evidence.

Recomputes the per-row first-dark-x of the diagonal split directly from
docs/evidence/ui-audit/v3-final/{v3,after}-380-settings.png and fails when the
slope/angle, per-row boundary or 1px border lines drift from the prototype.
Also asserts the fixed seed clock / word-count parity stored in metrics.json.
"""
from __future__ import annotations

import json
import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
EV = ROOT / "docs/evidence/ui-audit/v3-final"
# Clean body rows (skip the three text-line rows and rounded corners).
ROWS = list(range(133, 138)) + list(range(142, 146)) + list(range(149, 153)) + list(range(156, 170))


def load(path: Path) -> np.ndarray:
    return np.array(Image.open(path).convert("RGB")).astype(int)


def luma(px) -> float:
    return px[0] * 0.299 + px[1] * 0.587 + px[2] * 0.114


def first_dark_x(im: np.ndarray, y: int) -> int | None:
    for x in range(265, 358):
        if all(luma(im[y, xx]) < 80 for xx in (x, x + 1, x + 2)):
            return x
    return None


def dark_runs(im: np.ndarray, coords, origin: int) -> list[list[int]]:
    out: list[list[int]] = []
    start = None
    for i, (x, y) in enumerate(coords):
        dark = luma(im[y, x]) < 80
        if dark and start is None:
            start = i
        if not dark and start is not None:
            out.append([start + origin, i - 1 + origin])
            start = None
    if start is not None:
        out.append([start + origin, len(coords) - 1 + origin])
    return out


def measure(path: Path) -> dict:
    im = load(path)
    xs = {str(y): first_dark_x(im, y) for y in ROWS}
    ys = np.array([y for y in ROWS if xs[str(y)] is not None], dtype=float)
    xv = np.array([xs[str(y)] for y in ROWS if xs[str(y)] is not None], dtype=float)
    slope = float(np.linalg.lstsq(np.vstack([ys, np.ones_like(ys)]).T, xv, rcond=None)[0][0])
    edges = {
        "top_y118": dark_runs(im, [(x, 118) for x in range(258, 365)], 258),
        "left_x261": dark_runs(im, [(261, y) for y in range(116, 174)], 116),
        "bottom_y171": dark_runs(im, [(x, 171) for x in range(258, 365)], 258),
        "right_x361": dark_runs(im, [(361, y) for y in range(116, 174)], 116),
    }
    return {
        "xs": xs,
        "slope": slope,
        "angle": math.degrees(math.atan2(1.0, abs(slope))),
        "bottom": xs["168"],
        "edges": edges,
    }


def main() -> int:
    fails: list[str] = []

    def req(ok: bool, msg: str) -> None:
        print(("PASS " if ok else "FAIL ") + msg)
        if not ok:
            fails.append(msg)

    v3 = measure(EV / "v3-380-settings.png")
    cur = measure(EV / "after-380-settings.png")
    dx = {k: cur["xs"][k] - v3["xs"][k] for k in v3["xs"]}
    max_dx = max(abs(v) for v in dx.values())
    req(abs(cur["angle"] - 45.0) <= 1.0, f"theme preview angle {cur['angle']:.2f}deg within 45+-1")
    req(-1.10 <= cur["slope"] <= -0.90, f"theme preview slope dx/dy {cur['slope']:.4f} within [-1.10,-0.90]")
    req(max_dx <= 2, f"theme preview per-row first-dark-x max |dx| {max_dx}px <= 2px")
    req(cur["bottom"] == v3["bottom"], f"bottom boundary y168 x {cur['bottom']} == v3 {v3['bottom']}")
    req(cur["edges"] == v3["edges"], f"1px border dark runs match v3 exactly: {cur['edges']}")

    m = json.loads((EV / "metrics.json").read_text())
    p2 = m.get("p2_closure", {})
    wc = p2.get("word_count", {})
    req(wc.get("v3") == wc.get("cur") == 84, f"word count parity 84/84 (v3={wc.get('v3')}, cur={wc.get('cur')})")
    sc = p2.get("seed_clock", {})
    req(sc.get("fixed_now") == "2026-12-19T09:30:00+08:00", f"fixed seed now {sc.get('fixed_now')}")
    req(
        sc.get("notes_relative_time", {}).get("v3") == sc.get("notes_relative_time", {}).get("cur"),
        f"relative time parity {sc.get('notes_relative_time')}",
    )

    print(f"RESULT {'PASS' if not fails else 'FAIL'} ({len(fails)} failures)")
    return 0 if not fails else 1


if __name__ == "__main__":
    sys.exit(main())
