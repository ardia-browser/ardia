#!/usr/bin/env python3
import argparse
import hashlib
import json
import shutil
from pathlib import Path


def load_jsonl(path):
    return [json.loads(line) for line in Path(path).read_text().splitlines() if line.strip()]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--harvest", type=Path, default=Path.home() / ".ardia-proof" / "harvest")
    parser.add_argument("--labels", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    harvest = {row["id"]: row for row in load_jsonl(args.harvest / "harvest.jsonl")}
    labels = load_jsonl(args.labels)
    by_sha = {}
    for case_id, row in harvest.items():
        image = args.harvest / row["image"]
        by_sha[hashlib.sha256(image.read_bytes()).hexdigest()] = (case_id, image)
    args.out.mkdir(parents=True, exist_ok=True)
    images = args.out / "images"
    images.mkdir(exist_ok=True)
    rows = []
    for label in labels:
        found = by_sha.get(label.get("image_sha256"))
        if found is None:
            continue
        case_id, image = found
        target = images / image.name
        if not target.exists():
            shutil.copy(image, target)
        rows.append(
            {
                "id": case_id,
                "image": f"images/{image.name}",
                "image_sha256": label["image_sha256"],
                "instruction": label.get("instruction") or harvest[case_id]["instruction"],
                "rows": label.get("rows", 3),
                "cols": label.get("cols", 3),
                "cells": label["cells"],
                "worker": label.get("worker", "unknown"),
                "confidence": label.get("confidence", 0),
            }
        )
    (args.out / "dataset.jsonl").write_text("\n".join(json.dumps(row) for row in rows) + "\n")
    print(json.dumps({"cases": len(rows), "out": str(args.out)}))


if __name__ == "__main__":
    main()
