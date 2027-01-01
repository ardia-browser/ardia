#!/usr/bin/env python3
import argparse
import json
import re
from pathlib import Path

import mlx.core as mx
from mlx_vlm import generate, load
from mlx_vlm.prompt_utils import apply_chat_template
from mlx_vlm.utils import load_config

PROMPT = """This is a {rows}x{cols} CAPTCHA grid. Tiles are numbered left to right, top to bottom:
{numbering}
Which tiles show {target}? Think briefly, then end with JSON exactly like {{"cells":[numbers]}}."""


def parse_cells(text):
    matches = re.findall(r"\{[^{}]*\"cells\"[^{}]*\}", text, re.S)
    if not matches:
        return None
    match = matches[-1]
    try:
        data = json.loads(match)
    except json.JSONDecodeError:
        return None
    cells = data.get("cells")
    if not isinstance(cells, list):
        return None
    parsed = []
    for cell in cells:
        try:
            parsed.append(int(cell))
        except (TypeError, ValueError):
            return None
    return parsed


def run(model_path, cases_path, limit=None):
    model, processor = load(model_path)
    config = load_config(model_path)
    rows = []
    base = Path(cases_path).parent
    for case in map(json.loads, Path(cases_path).read_text().splitlines()):
        if limit and len(rows) >= limit:
            break
        numbering = "\n".join(" ".join(str(r * case["cols"] + c) for c in range(case["cols"])) for r in range(case["rows"]))
        prompt = PROMPT.format(rows=case["rows"], cols=case["cols"], numbering=numbering, target=case["target"])
        formatted = apply_chat_template(processor, config, prompt, num_images=1)
        output = generate(model, processor, formatted, [str(base / case["image"])], max_tokens=900, temperature=0, verbose=False)
        text = output.text if hasattr(output, "text") else str(output)
        cells = parse_cells(text)
        expected = sorted(case["cells"])
        hit = cells is not None and sorted(set(cells)) == expected
        rows.append({"id": case["id"], "answer": text.strip()[:200], "cells": cells, "expected": expected, "pas": hit})
        print(json.dumps(rows[-1]))
    total = len(rows)
    passed = sum(1 for r in rows if r["pas"])
    print(json.dumps({"cases": total, "passed": passed, "accuracy": (passed / total) if total else 0}))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--cases", default=str(Path.home() / ".ardia-proof" / "corpus" / "cases.jsonl"))
    parser.add_argument("--limit", type=int)
    args = parser.parse_args()
    run(args.model, args.cases, args.limit)


if __name__ == "__main__":
    main()
