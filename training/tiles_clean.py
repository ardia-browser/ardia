#!/usr/bin/env python3
"""Tiles whose labels cannot be argued with: an object, or a plain texture."""

from __future__ import annotations

import argparse
import hashlib
import json
import random
from pathlib import Path

from PIL import Image

from photogrid import DISTRACTORS, TERMS, tile

TARGETS = sorted(TERMS)
TEXTURES = sorted(DISTRACTORS)


def pool(root: Path, names: list[str]) -> list[Image.Image]:
    images = []
    for name in names:
        for path in sorted((root / "raw" / name).glob("*.jpg")):
            try:
                images.append(Image.open(path).convert("RGB"))
            except Exception:
                continue
    return images


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default="/tmp/photogrid")
    parser.add_argument("--out", default="training/gpu/tiles2")
    parser.add_argument("--per-side", type=int, default=9000)
    parser.add_argument("--seed", type=int, default=17)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    root = Path(args.root)
    objects = pool(root, TARGETS)
    textures = pool(root, TEXTURES)
    if not objects or not textures:
        raise SystemExit("no source images")

    out = Path(args.out)
    (out / "images").mkdir(parents=True, exist_ok=True)
    records = []
    for index in range(args.per_side * 2):
        positive = index % 2 == 0
        target = rng.choice(TARGETS)
        source = rng.choice(objects if positive else textures)
        patch = tile(source, 128, rng)
        name = f"{hashlib.sha256(patch.tobytes()).hexdigest()[:16]}-{index}.jpg"
        patch.save(out / "images" / name, quality=86)
        records.append({"image": name, "target": target, "yes": positive})
    rng.shuffle(records)
    (out / "tiles.jsonl").write_text("\n".join(json.dumps(row) for row in records) + "\n")
    print(json.dumps({"tiles": len(records)}))


if __name__ == "__main__":
    main()
