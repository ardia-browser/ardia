#!/usr/bin/env python3
import argparse
import json
import re
import socket
import sys
from pathlib import Path

PROMPT = """This is a {rows}x{cols} CAPTCHA grid, tiles numbered left to right, top to bottom:
{map}
Pick the tiles that show: {target}
Answer with one digit per tile in that order, 1 for a match and 0 for not, as JSON only: {{"mask": "{zeros}"}}"""


TILE_PROMPT = """Does this single CAPTCHA tile show {target}?
Answer yes or no only."""


def mask_prompt(rows, cols, target):
    grid = "\n".join(" ".join(str(row * cols + col) for col in range(cols)) for row in range(rows))
    return PROMPT.format(rows=rows, cols=cols, map=grid, target=target, zeros="0" * (rows * cols))


def parse(text, count=0):
    mask = re.search(r"\"mask\"\s*:\s*\"([01]+)\"", text)
    if mask:
        digits = mask.group(1)
        if not count or len(digits) == count:
            return [index for index, digit in enumerate(digits) if digit == "1"]
    match = re.search(r"\{[^{}]*\"cells\"[^{}]*\}", text, re.S)
    if not match:
        return None
    try:
        data = json.loads(match.group(0))
    except json.JSONDecodeError:
        return None
    cells = data.get("cells")
    return cells if isinstance(cells, list) and all(isinstance(c, int) for c in cells) else None


class Sidecar:
    def __init__(self, model_path, mode="tiles"):
        self.mode = mode
        from mlx_vlm import load
        from mlx_vlm.utils import load_config

        self.model, self.processor = load(model_path)
        self.config = load_config(model_path)

    def answer_tiles(self, request, rows, cols):
        """Ask about one tile at a time, so the index comes from the crop."""
        from mlx_vlm import generate
        from mlx_vlm.prompt_utils import apply_chat_template
        from PIL import Image

        image = Image.open(request["image"]).convert("RGB")
        width, height = image.size
        prompt = TILE_PROMPT.format(target=request["target"])
        formatted = apply_chat_template(self.processor, self.config, prompt, num_images=1)
        cells = []
        for cell in range(rows * cols):
            left = int(cell % cols * width / cols)
            top = int(cell // cols * height / rows)
            right = int((cell % cols + 1) * width / cols)
            bottom = int((cell // cols + 1) * height / rows)
            tile = image.crop((left, top, right, bottom)).resize((128, 128))
            path = Path(request.get("workdir") or "/tmp") / f"tile-{cell}.jpg"
            tile.save(path)
            output = generate(self.model, self.processor, formatted, [str(path)], max_tokens=4, temperature=0, verbose=False)
            text = (output.text if hasattr(output, "text") else str(output)).strip().lower()
            if text.startswith("yes"):
                cells.append(cell)
        return {"text": "tiles", "cells": cells}

    def answer(self, request):
        rows = int(request.get("rows", 3))
        cols = int(request.get("cols", 3))
        if self.mode == "tiles":
            return self.answer_tiles(request, rows, cols)
        from mlx_vlm import generate
        from mlx_vlm.prompt_utils import apply_chat_template

        prompt = mask_prompt(rows, cols, request["target"])
        formatted = apply_chat_template(self.processor, self.config, prompt, num_images=1)
        output = generate(self.model, self.processor, formatted, [request["image"]], max_tokens=64, temperature=0, verbose=False)
        text = output.text if hasattr(output, "text") else str(output)
        return {"text": text.strip(), "cells": parse(text, rows * cols)}


def serve(path, model_path, mode="tiles"):
    sidecar = Sidecar(model_path, mode)
    socket_path = Path(path)
    socket_path.unlink(missing_ok=True)
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    server.bind(str(socket_path))
    server.listen(4)
    while True:
        connection, _ = server.accept()
        with connection:
            line = connection.makefile().readline()
            try:
                request = json.loads(line)
                connection.sendall((json.dumps(sidecar.answer(request)) + "\n").encode())
            except Exception as error:
                connection.sendall((json.dumps({"error": str(error)}) + "\n").encode())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--mode", default="tiles", choices=("tiles", "grid"))
    parser.add_argument("--socket", default=str(Path.home() / ".ardia-proof" / "local-challenge.sock"))
    parser.add_argument("--once", type=json.loads)
    args = parser.parse_args()
    if args.once is not None:
        sidecar = Sidecar(args.model, args.mode)
        print(json.dumps(sidecar.answer(args.once)))
        return
    serve(args.socket, args.model, args.mode)


if __name__ == "__main__":
    sys.exit(main())
