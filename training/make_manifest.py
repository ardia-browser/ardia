#!/usr/bin/env python3
"""Write the model manifest the app and the eval both read."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

WANTED = (
    "config.json",
    "chat_template.jinja",
    "preprocessor_config.json",
    "processor_config.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "video_preprocessor_config.json",
    "vocab.json",
    "model.safetensors",
)


def digest(path: Path) -> str:
    hasher = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            hasher.update(block)
    return hasher.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dir", required=True)
    parser.add_argument("--out", default="training/manifest.json")
    parser.add_argument("--id", default="ardia-challenge-0.8b")
    parser.add_argument("--base", default="Qwen3.5-0.8B-abliterated-VLM-MLX (monyschuk)")
    parser.add_argument("--license", default="Apache-2.0")
    parser.add_argument("--source-commit", default="")
    parser.add_argument("--host", default="")
    parser.add_argument("--passing", action="store_true")
    args = parser.parse_args()

    folder = Path(args.dir)
    files = {}
    total = 0
    for name in WANTED:
        path = folder / name
        if not path.exists():
            continue
        size = path.stat().st_size
        total += size
        files[name] = {"bytes": size, "sha256": digest(path)}

    manifest = {
        "id": args.id,
        "name": "Ardia challenge 0.8B, 4-bit",
        "params": "0.8B",
        "license": args.license,
        "base_weights": args.base,
        "source_commit": args.source_commit,
        "model_path": str(folder.resolve()),
        "host": args.host,
        "files": files,
        "bytes": total,
        "passing": bool(args.passing),
        "gate": {"cell_accuracy": 0.9, "live_providers": 3, "live_runs": 5},
        "evals": [
            {
                "name": "seed grids (real challenge crops)",
                "labels": "training/eval-corpora/seed-grids/labels.jsonl",
                "images": "training/eval-corpora/seed-grids",
            },
            {
                "name": "photo grids (held out)",
                "labels": "training/eval-corpora/photogrid/labels.jsonl",
                "images": "training/eval-corpora/photogrid/images",
            },
        ],
    }
    Path(args.out).write_text(json.dumps(manifest, indent=2) + "\n")
    print(json.dumps({"bytes": total, "files": len(files), "out": args.out}))


if __name__ == "__main__":
    main()
