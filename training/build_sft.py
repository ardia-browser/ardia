#!/usr/bin/env python3
"""Turn labelled grids into the exact rows the shipped helper asks for.

The prompt here is copied from scripts/local-challenge/sidecar.py so that a
student trained on these rows is trained on the prompt it will actually see.
"""

from __future__ import annotations

import argparse
import json
import random
import shutil
from pathlib import Path

PROMPT = """This is a {rows}x{cols} CAPTCHA grid, tiles numbered left to right, top to bottom:
{map}
Pick the tiles that show: {target}
Answer with one digit per tile in that order, 1 for a match and 0 for not, as JSON only: {{"mask": "{zeros}"}}"""

def mask_prompt(rows, cols, target):
    grid = "\n".join(" ".join(str(row * cols + col) for col in range(cols)) for row in range(rows))
    return PROMPT.format(rows=rows, cols=cols, map=grid, target=target, zeros="0" * (rows * cols))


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


def rows_from(dataset: Path, images: Path, limit: int | None = None):
    records = [json.loads(line) for line in dataset.read_text().splitlines() if line.strip()]
    if limit:
        records = records[:limit]
    for record in records:
        image = images / f"{record['image_sha256']}.jpg"
        if not image.exists():
            image = images / f"{record['image_sha256']}.png"
        if not image.exists():
            continue
        yield record, image


def build(args) -> None:
    rng = random.Random(args.seed)
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "images").mkdir(exist_ok=True)
    rows = []

    def add(record, image, target):
        name = f"{len(rows):05d}{image.suffix}"
        dst = out / "images" / name
        shutil.copy(image, dst)
        count = record["rows"] * record["cols"]
        prompt = mask_prompt(record["rows"], record["cols"], target)
        mask = "".join("1" if index in record["cells"] else "0" for index in range(count))
        answer = json.dumps({"mask": mask})
        rows.append(
            {
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            {"type": "image", "image": str(dst.resolve())},
                            {"type": "text", "text": prompt},
                        ],
                    },
                    {"role": "assistant", "content": answer},
                ],
                "images": [str(dst.resolve())],
            }
        )

    for record, image in rows_from(Path(args.photo) / "dataset.jsonl", Path(args.photo) / "images", args.photo_limit):
        target = PLURALS.get(record["category"], record["category"])
        if rng.random() < 0.15:
            target = target[:-1] if target.endswith("s") else target
        add(record, image, target)

    if args.shapes:
        for record, image in rows_from(Path(args.shapes) / "dataset.jsonl", Path(args.shapes) / "images", args.shape_limit):
            text = record["instruction"]
            for marker in ("showing ", "with "):
                if marker in text:
                    text = text.split(marker, 1)[1]
                    break
            add(record, image, text.strip())

    if args.real:
        for line in Path(args.real).read_text().splitlines():
            record = json.loads(line)
            image = Path(args.real_dir) / record["image"]
            if not image.exists():
                continue
            target = record["instruction"].split("with", 1)[-1].strip()
            add(record, image, target)

    rng.shuffle(rows)
    cut = int(len(rows) * (1 - args.valid))
    for name, part in (("train", rows[:cut]), ("valid", rows[cut:])):
        with (out / f"{name}.jsonl").open("w") as handle:
            for row in part:
                handle.write(json.dumps(row) + "\n")
    print(f"train {cut} valid {len(rows) - cut}")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--photo", default="/tmp/photogrid/grids")
    parser.add_argument("--photo-limit", type=int, default=None)
    parser.add_argument("--shapes", default="/tmp/gridbench-big")
    parser.add_argument("--shape-limit", type=int, default=400)
    parser.add_argument("--real", default="")
    parser.add_argument("--real-dir", default="")
    parser.add_argument("--out", default="training/gpu/sft3")
    parser.add_argument("--valid", type=float, default=0.08)
    parser.add_argument("--seed", type=int, default=11)
    build(parser.parse_args())


if __name__ == "__main__":
    main()
