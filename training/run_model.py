#!/usr/bin/env python3
import argparse
import json
import re

from mlx_vlm import generate, load
from mlx_vlm.prompt_utils import apply_chat_template
from mlx_vlm.utils import load_config


def parse(text):
    matches = re.findall(r"\{[^{}]*\"cells\"[^{}]*\}", text, re.S)
    if not matches:
        lists = re.findall(r"\[\s*([0-9][0-9,\s]*)\]", text)
        if not lists:
            return None
        return [int(part) for part in re.split(r"[,\s]+", lists[-1].strip()) if part]

    try:
        data = json.loads(matches[-1])
    except json.JSONDecodeError:
        return None
    cells = data.get("cells")
    return cells if isinstance(cells, list) else None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--image", required=True)
    parser.add_argument("--instruction", required=True)
    parser.add_argument("--rows", type=int, default=3)
    parser.add_argument("--cols", type=int, default=3)
    args = parser.parse_args()
    model, processor = load(args.model)
    config = load_config(args.model)
    target = args.instruction.split("with")[-1] if "with" in args.instruction else args.instruction
    numbering = "\n".join(
        " ".join(str(r * args.cols + c) for c in range(args.cols)) for r in range(args.rows)
    )
    prompt = (
        "/no_think\n"
        f"This is a {args.rows}x{args.cols} web widget grid. Tiles are numbered left to right, top to bottom:\n"
        f"{numbering}\nWhich tiles show {target.strip()}? Think briefly, then end with JSON exactly like "
        '{"cells":[numbers]}.'
    )
    formatted = apply_chat_template(processor, config, prompt, num_images=1)
    output = generate(model, processor, formatted, [args.image], max_tokens=1600, temperature=0, verbose=False)
    text = output.text if hasattr(output, "text") else str(output)
    cells = parse(text)
    if cells is None:
        print(json.dumps({"cells": [], "raw": text[:200]}))
    else:
        print(json.dumps({"cells": cells}))


if __name__ == "__main__":
    main()
