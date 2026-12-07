#!/usr/bin/env python3
"""Score the shipped model against the held-out corpus in the manifest.

`python3 training/eval.py --manifest training/manifest.json` is the gate the
plan names. It prints one row per corpus and exits 1 when the cell accuracy bar
is missed.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from eval_grids import PROMPT, cases, parse


def wilson(hits: int, total: int) -> tuple[float, float]:
    if total == 0:
        return 0.0, 0.0
    z = 1.96
    phat = hits / total
    denom = 1 + z * z / total
    centre = (phat + z * z / (2 * total)) / denom
    spread = z * math.sqrt(phat * (1 - phat) / total + z * z / (4 * total * total)) / denom
    return max(0.0, centre - spread), min(1.0, centre + spread)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest", required=True)
    parser.add_argument("--model", default="")
    parser.add_argument("--adapter", default="")
    parser.add_argument("--limit", type=int, default=0)
    parser.add_argument("--out", default="")
    args = parser.parse_args()

    manifest = json.loads(Path(args.manifest).read_text())
    model = args.model or manifest["model_path"]
    bar = manifest.get("gate", {}).get("cell_accuracy", 0.9)

    from mlx_vlm import generate, load
    from mlx_vlm.prompt_utils import apply_chat_template
    from mlx_vlm.utils import load_config

    model_obj, processor = load(model, adapter_path=args.adapter or None)
    config = load_config(model)

    report = {"model": model, "manifest_id": manifest.get("id"), "corpora": []}
    passes = True
    for corpus in manifest["evals"]:
        exact = total = 0
        tp = fp = fn = 0
        cells_right = cells_total = 0
        misses = []
        for image, rows, cols, target, expected in cases(Path(corpus["labels"]), Path(corpus["images"])):
            if args.limit and total >= args.limit:
                break
            prompt = PROMPT.format(rows=rows, cols=cols, target=target)
            formatted = apply_chat_template(processor, config, prompt, num_images=1)
            output = generate(model_obj, processor, formatted, [str(image)], max_tokens=64, temperature=0, verbose=False)
            text = output.text if hasattr(output, "text") else str(output)
            got = parse(text)
            total += 1
            hit = got is not None and sorted(set(got)) == expected
            exact += hit
            guess, want = set(got or []), set(expected)
            tp += len(guess & want)
            fp += len(guess - want)
            fn += len(want - guess)
            cells_total += rows * cols
            cells_right += len(guess & want) + (rows * cols - len(guess | want))
            if not hit:
                misses.append({"image": str(image), "target": target, "want": expected, "got": got})
        low, high = wilson(exact, total)
        precision = tp / (tp + fp) if tp + fp else 0.0
        recall = tp / (tp + fn) if tp + fn else 0.0
        accuracy = exact / total if total else 0.0
        cell_accuracy = cells_right / cells_total if cells_total else 0.0
        cleared = cell_accuracy >= bar
        passes = passes and cleared
        report["corpora"].append(
            {
                "name": corpus["name"],
                "exact": exact,
                "total": total,
                "accuracy": round(accuracy, 4),
                "cell_accuracy": round(cells_right / cells_total, 4) if cells_total else 0.0,
                "interval": [round(low, 4), round(high, 4)],
                "precision": round(precision, 4),
                "recall": round(recall, 4),
                "bar": bar,
                "cleared": cleared,
                "misses": misses[:20],
            }
        )
        print(f"{corpus['name']}: cells {cell_accuracy:.1%}, exact {exact}/{total} = {accuracy:.1%} [{low:.0%}, {high:.0%}] p={precision:.2f} r={recall:.2f}", flush=True)

    report["passes"] = passes
    print(json.dumps({"passes": passes, "bar": bar}))
    if args.out:
        Path(args.out).write_text(json.dumps(report, indent=2))
    return 0 if passes else 1


if __name__ == "__main__":
    sys.exit(main())
