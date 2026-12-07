#!/usr/bin/env python3
"""Rows for the yes/no tile classifier."""

from __future__ import annotations

import argparse
import json
import random
import shutil
from pathlib import Path

PLURALS = {
    "bus": "buses",
    "motorcycle": "motorcycles",
    "bicycle": "bicycles",
    "traffic light": "traffic lights",
    "fire hydrant": "fire hydrants",
    "crosswalk": "crosswalks",
    "stairs": "stairs",
    "palm tree": "palm trees",
    "boat": "boats",
    "train": "trains",
    "car": "cars",
    "boat2": "boats",
}

PROMPT = """Does this single CAPTCHA tile show {target}?
Answer yes or no only."""


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tiles", default="training/gpu/tiles")
    parser.add_argument("--out", default="training/gpu/tile-sft")
    parser.add_argument("--count", type=int, default=6000)
    parser.add_argument("--valid", type=float, default=0.06)
    parser.add_argument("--seed", type=int, default=13)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    source = Path(args.tiles)
    records = [json.loads(line) for line in (source / "tiles.jsonl").read_text().splitlines() if line.strip()]
    rng.shuffle(records)
    rows = []
    out = Path(args.out)
    (out / "images").mkdir(parents=True, exist_ok=True)
    for record in records[: args.count]:
        target = PLURALS.get(record["target"], record["target"])
        name = record["image"]
        dst = out / "images" / name
        shutil.copy(source / "images" / name, dst)
        rows.append(
            {
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {"type": "image", "image": str(dst.resolve())},
                            {"type": "text", "text": PROMPT.format(target=target)},
                        ],
                    },
                    {"role": "assistant", "content": "yes" if record["yes"] else "no"},
                ],
                "images": [str(dst.resolve())],
            }
        )
    cut = int(len(rows) * (1 - args.valid))
    for name, part in (("train", rows[:cut]), ("valid", rows[cut:])):
        with (out / f"{name}.jsonl").open("w") as handle:
            for row in part:
                handle.write(json.dumps(row) + "\n")
    print(json.dumps({"train": cut, "valid": len(rows) - cut}))


if __name__ == "__main__":
    main()
