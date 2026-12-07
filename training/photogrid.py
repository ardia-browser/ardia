#!/usr/bin/env python3
"""Build photo-realistic challenge grids from Wikimedia Commons.

Every grid is composed from real photographs, so its labels are exact and
free. The point is to teach the small student what a photo tile looks like,
which the shape-only synthetic set never did.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import random
import urllib.parse
import urllib.request
from pathlib import Path

from PIL import Image

UA = {"User-Agent": "ardia-gridbench/1.0 (mvanhorn@gmail.com)"}

TERMS = {
    "bus": "bus city street",
    "motorcycle": "motorcycle street",
    "bicycle": "bicycle street",
    "traffic light": "traffic light street",
    "fire hydrant": "fire hydrant street",
    "crosswalk": "zebra crossing pedestrians",
    "stairs": "outdoor stairs",
    "palm tree": "palm tree sky",
    "boat": "small boat water",
    "train": "train station",
    "car": "parked car street",
    "boat2": "ferry boat",
}

# distractors are street scenes that rarely hold the target
DISTRACTORS = {
    "street": "empty street pavement",
    "building": "building facade",
    "shop": "shop window",
    "tree": "tree branches sky",
    "wall": "brick wall",
    "grass": "grass field",
    "sky": "cloud sky",
    "sign": "road sign",
}


def search(term: str, limit: int) -> list[str]:
    query = {
        "action": "query",
        "generator": "search",
        "gsrsearch": f"filetype:bitmap {term}",
        "gsrlimit": str(limit),
        "gsrnamespace": "6",
        "prop": "imageinfo",
        "iiprop": "url|size",
        "iiurlwidth": "800",
        "format": "json",
    }
    url = "https://commons.wikimedia.org/w/api.php?" + urllib.parse.urlencode(query)
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=40) as reply:
        data = json.load(reply)
    urls = []
    for page in data.get("query", {}).get("pages", {}).values():
        info = page.get("imageinfo", [{}])[0]
        if info.get("width", 0) >= 600 and info.get("height", 0) >= 400:
            urls.append(info.get("thumburl") or info.get("url"))
    return [u for u in urls if u]


def fetch(name: str, term: str, count: int, root: Path) -> int:
    out = root / "raw" / name
    out.mkdir(parents=True, exist_ok=True)
    if len(list(out.glob("*.jpg"))) >= count:
        return len(list(out.glob("*.jpg")))
    urls = search(term, count * 2 + 10)
    kept = len(list(out.glob("*.jpg")))
    for url in urls:
        if kept >= count:
            break
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=40) as reply:
                blob = reply.read()
            image = Image.open(io.BytesIO(blob)).convert("RGB")
        except Exception:
            continue
        if image.width < 500 or image.height < 350:
            continue
        name_hash = hashlib.sha256(blob).hexdigest()[:16]
        image.save(out / f"{name_hash}.jpg", quality=88)
        kept += 1
    return kept


def tile(image: Image.Image, size: int, rng: random.Random) -> Image.Image:
    side = min(image.width, image.height)
    scale = rng.uniform(0.40, 0.85)
    side = max(96, int(side * scale))
    left = rng.randint(0, image.width - side)
    top = rng.randint(0, image.height - side)
    return image.crop((left, top, left + side, top + side)).resize((size, size), Image.LANCZOS)


def canvas(rows: int, cols: int, size: int) -> Image.Image:
    gap = 2
    wide = cols * size + (cols - 1) * gap
    tall = rows * size + (rows - 1) * gap
    return Image.new("RGB", (wide, tall), (235, 235, 235))


def load_pool(root: Path, names: list[str]) -> list[Image.Image]:
    pool = []
    for name in names:
        for path in sorted((root / "raw" / name).glob("*.jpg")):
            try:
                pool.append(Image.open(path).convert("RGB"))
            except Exception:
                continue
    return pool


def compose(root: Path, out: Path, count: int, seed: int) -> int:
    rng = random.Random(seed)
    out.mkdir(parents=True, exist_ok=True)
    (out / "images").mkdir(exist_ok=True)
    targets = {name: load_pool(root, [name]) for name in TERMS}
    targets = {name: pool for name, pool in targets.items() if len(pool) >= 8}
    textures = load_pool(root, list(DISTRACTORS))
    if len(textures) < 50:
        raise SystemExit("not enough distractor images")
    records = []
    for index in range(count):
        name = rng.choice(sorted(targets))
        pool = targets[name]
        others = [image for other, images in targets.items() if other != name for image in images]
        distractor = textures + others
        rows, cols = rng.choice([(3, 3), (4, 4), (4, 4), (3, 3)])
        cells = rows * cols
        if rows == 3:
            count = rng.choice([2, 2, 3, 3, 3, 4, 4, 5])
        else:
            count = rng.choice([2, 3, 3, 4, 4, 5, 5, 6])
        if rng.random() < 0.05:
            count = 0
        hits = sorted(rng.sample(range(cells), count))
        size = 128
        grid = canvas(rows, cols, size)
        for cell in range(cells):
            source = rng.choice(pool) if cell in hits else rng.choice(distractor)
            patch = tile(source, size, rng)
            left = (cell % cols) * (size + 2)
            top = (cell // cols) * (size + 2)
            grid.paste(patch, (left, top))
        blob = io.BytesIO()
        grid.save(blob, format="JPEG", quality=rng.randint(72, 88))
        data = blob.getvalue()
        digest = hashlib.sha256(data).hexdigest()
        (out / "images" / f"{digest}.jpg").write_bytes(data)
        records.append(
            {
                "image_sha256": digest,
                "category": name,
                "rows": rows,
                "cols": cols,
                "cells": hits,
                "worker": "photogrid-v1",
                "confidence": 1.0,
            }
        )
    with (out / "dataset.jsonl").open("w") as handle:
        for record in records:
            handle.write(json.dumps(record) + "\n")
    return len(records)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default="/tmp/photogrid")
    parser.add_argument("--per-term", type=int, default=80)
    parser.add_argument("--count", type=int, default=2400)
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--fetch-only", action="store_true")
    args = parser.parse_args()
    root = Path(args.root)
    for name, term in {**TERMS, **DISTRACTORS}.items():
        got = fetch(name, term, args.per_term, root)
        print(f"{name}: {got}", flush=True)
    if args.fetch_only:
        return
    total = compose(root, root / "grids", args.count, args.seed)
    print(f"wrote {total} grids to {root / 'grids'}")


if __name__ == "__main__":
    main()
