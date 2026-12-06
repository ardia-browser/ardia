#!/usr/bin/env python3
import argparse
import json
import re
import socket
import sys
from pathlib import Path

from mlx_vlm import generate, load
from mlx_vlm.prompt_utils import apply_chat_template
from mlx_vlm.utils import load_config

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


class Sidecar:
    def __init__(self, model_path):
        self.model, self.processor = load(model_path)
        self.config = load_config(model_path)

    def answer(self, request):
        rows = int(request.get("rows", 3))
        cols = int(request.get("cols", 3))
        prompt = PROMPT.format(rows=rows, cols=cols, target=request["target"])
        formatted = apply_chat_template(self.processor, self.config, prompt, num_images=1)
        output = generate(self.model, self.processor, formatted, [request["image"]], max_tokens=64, temperature=0, verbose=False)
        text = output.text if hasattr(output, "text") else str(output)
        return {"text": text.strip(), "cells": parse(text)}


def serve(path, model_path):
    sidecar = Sidecar(model_path)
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
    parser.add_argument("--socket", default=str(Path.home() / ".ardia-proof" / "local-challenge.sock"))
    parser.add_argument("--once", type=json.loads)
    args = parser.parse_args()
    if args.once is not None:
        sidecar = Sidecar(args.model)
        print(json.dumps(sidecar.answer(args.once)))
        return
    serve(args.socket, args.model)


if __name__ == "__main__":
    sys.exit(main())
