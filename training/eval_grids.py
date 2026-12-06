#!/usr/bin/env python3
"""Score a helper-side model on labelled grids with the shipped prompt.

Reports exact-set accuracy and per-cell precision/recall, so an over-selecting
model shows up as low precision rather than a bare miss.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

PROMPT = """You are looking at a CAPTCHA grid with {rows} rows and {cols} columns, numbered left to right, top to bottom, starting at 0.
Select every tile that shows: {target}
Answer with JSON only, no prose: {{"cells": [0, 4]}}"""


def parse(text):
    match = re.search(r"\{[^{}]*\"cells\"[^{}]*\}", text, re.S)
    if not match:
        return None
    try:
        data = json.loads(match.group(0))
    except json.JSONDecodeError:
        return None
    cells = data.get("cells")
    return cells if isinstance(cells, list) and all(isinstance(c, int) for c in cells) else None


def cases(path: Path, image_dir: Path):
    for line in path.read_text().splitlines():
        if not line.strip():
            continue
        record = json.loads(line)
        image = image_dir / record["image"]
        if not image.exists():
            image = image_dir / f"{record['image_sha256']}.jpg"
        if not image.exists():
            image = image_dir / f"{record['image_sha256']}.png"
        if not image.exists():
            continue
        target = record.get("target") or record["instruction"].split("with", 1)[-1]
        yield image, record["rows"], record["cols"], target.strip(), sorted(record["cells"])


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--adapter", default="")
    parser.add_argument("--labels", required=True, help="jsonl with image/rows/cols/target/cells")
    parser.add_argument("--images", required=True)
    parser.add_argument("--limit", type=int, default=0)
    parser.add_argument("--dump", default="")
    args = parser.parse_args()

    from mlx_vlm import generate, load
    from mlx_vlm.prompt_utils import apply_chat_template
    from mlx_vlm.utils import load_config

    model, processor = load(args.model, adapter_path=args.adapter or None)
    config = load_config(args.model)

    exact = 0
    total = 0
    tp = fp = fn = 0
    misses = []
    everything = []
    for image, rows, cols, target, expected in cases(Path(args.labels), Path(args.images)):
        if args.limit and total >= args.limit:
            break
        prompt = PROMPT.format(rows=rows, cols=cols, target=target)
        formatted = apply_chat_template(processor, config, prompt, num_images=1)
        output = generate(model, processor, formatted, [str(image)], max_tokens=64, temperature=0, verbose=False)
        text = output.text if hasattr(output, "text") else str(output)
        got = parse(text)
        total += 1
        hit = got is not None and sorted(set(got)) == expected
        exact += hit
        guess = set(got or [])
        want = set(expected)
        tp += len(guess & want)
        fp += len(guess - want)
        fn += len(want - guess)
        line = {"image": str(image), "target": target, "expected": expected, "got": got, "ok": bool(hit), "text": text.strip()[:120]}
        everything.append(line)
        if not hit:
            misses.append(line)

    precision = tp / (tp + fp) if tp + fp else 0.0
    recall = tp / (tp + fn) if tp + fn else 0.0
    print(json.dumps({"exact": exact, "total": total, "accuracy": round(exact / total, 4) if total else 0.0, "precision": round(precision, 4), "recall": round(recall, 4)}))
    for miss in misses[:20]:
        print("MISS", miss["target"], "want", miss["expected"], "got", miss["got"])
    if args.dump:
        Path(args.dump).write_text(json.dumps({"summary": {"exact": exact, "total": total}, "cases": everything}, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
