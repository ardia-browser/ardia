#!/usr/bin/env python3
"""Score the tile classifier, alone and assembled back into grids."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts" / "local-challenge"))

from eval_grids import mask_prompt  # noqa: E402

TILE_PROMPT = """Does this single CAPTCHA tile show {target}?
Answer yes or no only."""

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


def load(model_path, adapter):
    from mlx_vlm import load as load_model

    model, processor = load_model(model_path, adapter_path=adapter or None)
    return model, processor


def ask(model, processor, config, image, prompt):
    from mlx_vlm import generate
    from mlx_vlm.prompt_utils import apply_chat_template

    formatted = apply_chat_template(processor, config, prompt, num_images=1)
    output = generate(model, processor, formatted, [str(image)], max_tokens=4, temperature=0, verbose=False)
    text = (output.text if hasattr(output, "text") else str(output)).strip().lower()
    return text.startswith("yes") or text == "y"


def tile_accuracy(args, model, processor, config):
    from mlx_vlm.utils import load_config

    source = Path(args.tiles)
    records = [json.loads(line) for line in (source / "valid.jsonl").read_text().splitlines() if line.strip()]
    wrong = right = 0
    for record in records[: args.limit]:
        content = record["messages"][0]["content"]
        image = next(c["image"] for c in content if c["type"] == "image")
        prompt = next(c["text"] for c in content if c["type"] == "text")
        want = record["messages"][1]["content"] == "yes"
        got = ask(model, processor, config, image, prompt)
        if got == want:
            right += 1
        else:
            wrong += 1
    print(json.dumps({"tile_accuracy": round(right / max(1, right + wrong), 4), "of": right + wrong}))


def grid_accuracy(args, model, processor, config):
    """Ask the shipped helper about whole grids, the way the app does."""
    from sidecar import Sidecar

    helper = Sidecar(args.model, args.adapter and "tiles" or "tiles", args.adapter)
    labels = Path(args.grids) / "labels.jsonl"
    image_dir = Path(args.grids) / "images"
    if not image_dir.exists():
        image_dir = Path(args.grids)
    exact = total = tp = fp = fn = 0
    cells_right = cells_total = 0
    for line in labels.read_text().splitlines():
        record = json.loads(line)
        image = image_dir / record["image"]
        cols, rows = record["cols"], record["rows"]
        name = record.get("target") or record["instruction"].split("with", 1)[-1].strip()
        target = PLURALS.get(name, name)
        answer = helper.answer({"image": str(image), "rows": rows, "cols": cols, "target": target})
        got = set(answer.get("cells") or [])
        want = set(record["cells"])
        total += 1
        exact += got == want
        tp += len(got & want)
        fp += len(got - want)
        fn += len(want - got)
        cells_total += rows * cols
        cells_right += len(got & want) + (rows * cols - len(got | want))
        if args.verbose and got != want:
            print("MISS", name, "want", sorted(want), "got", sorted(got), flush=True)
        if args.limit and total >= args.limit:
            break
    precision = tp / (tp + fp) if tp + fp else 0.0
    recall = tp / (tp + fn) if tp + fn else 0.0
    print(json.dumps({"grid_exact": exact, "total": total, "accuracy": round(exact / max(1, total), 4), "cell_accuracy": round(cells_right / max(1, cells_total), 4), "precision": round(precision, 4), "recall": round(recall, 4)}))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--adapter", default="")
    parser.add_argument("--mode", choices=("tiles", "grids"), default="tiles")
    parser.add_argument("--tiles", default="training/gpu/tile-sft")
    parser.add_argument("--grids", default="training/eval-corpora/photogrid")
    parser.add_argument("--limit", type=int, default=200)
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()

    from mlx_vlm.utils import load_config

    model, processor = load(args.model, args.adapter)
    config = load_config(args.model)
    if args.mode == "tiles":
        tile_accuracy(args, model, processor, config)
    else:
        grid_accuracy(args, model, processor, config)
    return 0


if __name__ == "__main__":
    sys.exit(main())
