#!/usr/bin/env python3
"""Cut photo grids into single tiles with a yes/no label each.

A whole-grid answer makes one 0.8B model do indexing and recognition at once.
A tile crop asks only the recognition question, and the index comes from the
crop we took, so the two never get confused.
"""

from __future__ import annotations

import argparse
import json
import random
from pathlib import Path

from PIL import Image


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--grids", default="/tmp/photogrid/grids")
    parser.add_argument("--out", default="training/gpu/tiles")
    parser.add_argument("--per-label", type=int, default=9000)
    parser.add_argument("--seed", type=int, default=3)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    source = Path(args.grids)
    records = [json.loads(line) for line in (source / "dataset.jsonl").read_text().splitlines() if line.strip()]
    rng.shuffle(records)

    out = Path(args.out)
    (out / "images").mkdir(parents=True, exist_ok=True)
    yes = no = 0
    rows = []
    for record in records:
        path = source / "images" / f"{record['image_sha256']}.jpg"
        if not path.exists():
            continue
        image = Image.open(path).convert("RGB")
        cols, tall = record["cols"], record["rows"]
        width, height = image.size
        hit = set(record["cells"])
        for cell in range(cols * tall):
            positive = cell in hit
            if positive and yes >= args.per_label:
                continue
            if not positive and no >= args.per_label:
                continue
            left = int(cell % cols * width / cols)
            top = int(cell // cols * height / tall)
            right = int((cell % cols + 1) * width / cols)
            bottom = int((cell // cols + 1) * height / tall)
            patch = image.crop((left, top, right, bottom))
            name = f"t{len(rows):06d}.jpg"
            patch.save(out / "images" / name, quality=88)
            rows.append({"image": name, "target": record["category"], "yes": positive})
            if positive:
                yes += 1
            else:
                no += 1
        if yes >= args.per_label and no >= args.per_label:
            break
    (out / "tiles.jsonl").write_text("\n".join(json.dumps(row) for row in rows) + "\n")
    print(json.dumps({"tiles": len(rows), "yes": yes, "no": no}))


if __name__ == "__main__":
    main()
