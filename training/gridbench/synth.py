"""Deterministic synthetic grid image generator for GridBench."""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import math
import random
from collections.abc import Sequence
from pathlib import Path
from typing import Any

from PIL import Image, ImageDraw

from gridbench.loader import validate_record

SHAPES = ("circle", "triangle", "star", "square")
GRID_SIZES = ((3, 3), (4, 4))
DEFAULT_COUNT = 48
DEFAULT_SEED = 42
WORKER_ID = "synth-v1"

TILE_SIZE = 96
GRID_GAP = 6
OUTER_PADDING = 10

BG_COLOR = (244, 246, 249)
TILE_BG_COLOR = (255, 255, 255)
TILE_BORDER_COLOR = (196, 204, 214)
SHAPE_OUTLINE = (34, 42, 54)
SHAPE_PALETTE = (
    (52, 118, 208),
    (214, 92, 68),
    (56, 158, 108),
    (224, 166, 48),
    (138, 92, 186),
    (66, 158, 174),
)


def _draw_shape(
    draw: ImageDraw.ImageDraw,
    shape: str,
    cx: float,
    cy: float,
    radius: float,
    fill: tuple[int, int, int],
) -> None:
    if shape == "circle":
        bbox = [cx - radius, cy - radius, cx + radius, cy + radius]
        draw.ellipse(bbox, fill=fill, outline=SHAPE_OUTLINE, width=2)
    elif shape == "square":
        half = radius * 0.9
        bbox = [cx - half, cy - half, cx + half, cy + half]
        draw.rectangle(bbox, fill=fill, outline=SHAPE_OUTLINE, width=2)
    elif shape == "triangle":
        top = (cx, cy - radius)
        bottom_left = (cx - radius * 0.95, cy + radius * 0.82)
        bottom_right = (cx + radius * 0.95, cy + radius * 0.82)
        draw.polygon(
            [top, bottom_right, bottom_left],
            fill=fill,
            outline=SHAPE_OUTLINE,
            width=2,
        )
    elif shape == "star":
        inner = radius * 0.44
        points: list[tuple[float, float]] = []
        for idx in range(10):
            angle = -math.pi / 2.0 + idx * (math.pi / 5.0)
            r = radius if idx % 2 == 0 else inner
            points.append((cx + r * math.cos(angle), cy + r * math.sin(angle)))
        draw.polygon(points, fill=fill, outline=SHAPE_OUTLINE, width=2)
    else:
        raise ValueError(f"Unsupported shape: {shape}")


def render_grid_image(
    rows: int,
    cols: int,
    tile_shapes: Sequence[str],
    rng: random.Random,
) -> bytes:
    """Render a grid widget image as deterministic PNG bytes."""
    if len(tile_shapes) != rows * cols:
        raise ValueError("tile_shapes length must equal rows * cols")

    width = OUTER_PADDING * 2 + cols * TILE_SIZE + (cols - 1) * GRID_GAP
    height = OUTER_PADDING * 2 + rows * TILE_SIZE + (rows - 1) * GRID_GAP
    image = Image.new("RGB", (width, height), BG_COLOR)
    draw = ImageDraw.Draw(image)

    for idx, shape in enumerate(tile_shapes):
        r = idx // cols
        c = idx % cols
        x0 = OUTER_PADDING + c * (TILE_SIZE + GRID_GAP)
        y0 = OUTER_PADDING + r * (TILE_SIZE + GRID_GAP)
        x1 = x0 + TILE_SIZE - 1
        y1 = y0 + TILE_SIZE - 1

        draw.rectangle(
            [x0, y0, x1, y1],
            fill=TILE_BG_COLOR,
            outline=TILE_BORDER_COLOR,
            width=2,
        )

        jitter_x = rng.randint(-6, 6)
        jitter_y = rng.randint(-6, 6)
        radius = rng.uniform(22.0, 29.0)
        fill = rng.choice(SHAPE_PALETTE)
        cx = x0 + TILE_SIZE / 2.0 + jitter_x
        cy = y0 + TILE_SIZE / 2.0 + jitter_y
        _draw_shape(draw, shape, cx, cy, radius, fill)

    buffer = io.BytesIO()
    image.save(buffer, format="PNG", compress_level=6)
    return buffer.getvalue()


def generate_dataset(
    out_dir: str | Path,
    *,
    count: int = DEFAULT_COUNT,
    seed: int = DEFAULT_SEED,
) -> list[dict[str, Any]]:
    """Generate a deterministic synthetic dataset of 3x3 and 4x4 grid images."""
    if count < 1:
        raise ValueError("count must be at least 1")

    root = Path(out_dir)
    images_dir = root / "images"
    images_dir.mkdir(parents=True, exist_ok=True)

    rng = random.Random(seed)
    records: list[dict[str, Any]] = []

    for i in range(count):
        rows, cols = GRID_SIZES[i % len(GRID_SIZES)]
        total_cells = rows * cols
        target_shape = SHAPES[i % len(SHAPES)]
        distractors = [s for s in SHAPES if s != target_shape]

        min_targets = 1
        max_targets = 4 if total_cells == 9 else 6
        target_count = rng.randint(min_targets, max_targets)
        target_cells = sorted(rng.sample(range(total_cells), target_count))
        target_set = set(target_cells)

        tile_shapes = [
            target_shape if idx in target_set else rng.choice(distractors)
            for idx in range(total_cells)
        ]

        png_bytes = render_grid_image(rows, cols, tile_shapes, rng)
        digest = hashlib.sha256(png_bytes).hexdigest()

        image_path = images_dir / f"{digest}.png"
        image_path.write_bytes(png_bytes)

        record = {
            "image_sha256": digest,
            "instruction": f"Select all tiles showing a {target_shape}",
            "rows": rows,
            "cols": cols,
            "cells": target_cells,
            "worker": WORKER_ID,
            "confidence": 1.0,
        }
        validate_record(record)
        records.append(record)

    jsonl_path = root / "dataset.jsonl"
    with jsonl_path.open("w", encoding="utf-8") as handle:
        for record in records:
            handle.write(json.dumps(record, separators=(",", ":")) + "\n")

    return records


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate a synthetic GridBench dataset with simple shapes."
    )
    parser.add_argument(
        "--out",
        required=True,
        help="Output directory for dataset.jsonl and images/.",
    )
    parser.add_argument(
        "--count",
        type=int,
        default=DEFAULT_COUNT,
        help=f"Number of records to generate (default: {DEFAULT_COUNT}).",
    )
    parser.add_argument(
        "--seed",
        type=int,
        default=DEFAULT_SEED,
        help=f"Random seed for deterministic output (default: {DEFAULT_SEED}).",
    )
    args = parser.parse_args(argv)

    records = generate_dataset(args.out, count=args.count, seed=args.seed)
    out_path = Path(args.out) / "dataset.jsonl"
    print(f"Wrote {len(records)} records to {out_path} (seed={args.seed})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
