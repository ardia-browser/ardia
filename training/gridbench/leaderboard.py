"""Leaderboard runner and built-in baselines for GridBench."""

from __future__ import annotations

import argparse
import csv
import json
import random
import re
import shlex
import subprocess
import time
from collections.abc import Sequence
from pathlib import Path
from typing import Any

from gridbench.loader import load_jsonl, validate_score
from gridbench.prompts import build_prompt
from gridbench.scorer import evaluate_predictions, print_score_table

CSV_COLUMNS = (
    "model",
    "size_gb",
    "cells_accuracy",
    "text_accuracy",
    "drag_error",
    "latency_ms",
    "refusals",
)
BASELINES = ("random", "center")
DEFAULT_SEED = 42
DEFAULT_TIMEOUT_SEC = 60.0

_PLACEHOLDER_RE = re.compile(
    r"\{(image|instruction|rows|cols|prompt|image_sha256)\}"
)


def center_cell(rows: int, cols: int) -> int:
    """Return the 0-based index of the middle tile in a rows x cols grid."""
    if isinstance(rows, bool) or not isinstance(rows, int) or rows < 1:
        raise ValueError("rows must be a positive integer")
    if isinstance(cols, bool) or not isinstance(cols, int) or cols < 1:
        raise ValueError("cols must be a positive integer")
    return (rows // 2) * cols + (cols // 2)


def predict_center(record: dict[str, Any]) -> list[int]:
    """Predict the single middle tile index for a dataset record."""
    return [center_cell(record["rows"], record["cols"])]


def predict_random(
    record: dict[str, Any],
    rng: random.Random,
) -> list[int]:
    """Predict a deterministic seeded random subset of cell indices."""
    rows = record["rows"]
    cols = record["cols"]
    if isinstance(rows, bool) or not isinstance(rows, int) or rows < 1:
        raise ValueError("rows must be a positive integer")
    if isinstance(cols, bool) or not isinstance(cols, int) or cols < 1:
        raise ValueError("cols must be a positive integer")
    total_cells = rows * cols
    count = rng.randint(1, total_cells)
    return sorted(rng.sample(range(total_cells), count))


def build_command(
    command_template: str,
    record: dict[str, Any],
) -> list[str]:
    """Format a model command template into an argv list for one record."""
    tokens = shlex.split(command_template)
    if not tokens:
        raise ValueError("command_template must not be empty")

    image_value = (
        record.get("image_path")
        or record.get("image")
        or f"{record['image_sha256']}.png"
    )
    prompt_text = build_prompt(
        record["rows"],
        record["cols"],
        record["instruction"],
    )
    values = {
        "image": str(image_value),
        "instruction": str(record["instruction"]),
        "rows": str(record["rows"]),
        "cols": str(record["cols"]),
        "prompt": prompt_text,
        "image_sha256": str(record["image_sha256"]),
    }

    def _replace(match: re.Match[str]) -> str:
        return values[match.group(1)]

    return [_PLACEHOLDER_RE.sub(_replace, token) for token in tokens]


def _extract_valid_cells(raw_cells: Any) -> list[int] | None:
    if not isinstance(raw_cells, list):
        return None
    cells: list[int] = []
    for item in raw_cells:
        if isinstance(item, bool) or not isinstance(item, int) or item < 0:
            return None
        cells.append(item)
    return cells


def parse_model_output(stdout: str) -> dict[str, Any]:
    """Parse model command stdout into a GridBench prediction dictionary.

    Accepts either a JSON object containing ``{"cells": [...]}`` or a bare
    JSON list of non-negative cell integers. Invalid JSON, missing cells, or
    explicit ``{"refused": true}`` responses are returned as refusals.
    """
    text = stdout.strip()
    if not text:
        return {"refused": True}

    try:
        parsed = json.loads(text)
    except json.JSONDecodeError:
        return {"refused": True}

    if isinstance(parsed, list):
        cells = _extract_valid_cells(parsed)
        if cells is None:
            return {"refused": True}
        return {"cells": cells, "refused": False}

    if isinstance(parsed, dict):
        if parsed.get("refused") is True:
            return {"refused": True}
        if "cells" not in parsed or parsed["cells"] is None:
            return {"refused": True}
        cells = _extract_valid_cells(parsed["cells"])
        if cells is None:
            return {"refused": True}
        prediction: dict[str, Any] = {"cells": cells, "refused": False}
        for optional_key in (
            "predicted_text",
            "expected_text",
            "predicted_drag",
            "expected_drag",
        ):
            if optional_key in parsed:
                prediction[optional_key] = parsed[optional_key]
        return prediction

    return {"refused": True}


def run_command_prediction(
    command_template: str,
    record: dict[str, Any],
    *,
    timeout: float = DEFAULT_TIMEOUT_SEC,
) -> dict[str, Any]:
    """Run a model command for one record and return its parsed prediction."""
    argv = build_command(command_template, record)
    start = time.perf_counter()
    try:
        completed = subprocess.run(
            argv,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except (subprocess.TimeoutExpired, OSError):
        latency_ms = (time.perf_counter() - start) * 1000.0
        return {"refused": True, "latency_ms": latency_ms}

    latency_ms = (time.perf_counter() - start) * 1000.0
    if completed.returncode != 0:
        return {"refused": True, "latency_ms": latency_ms}

    prediction = parse_model_output(completed.stdout)
    prediction["latency_ms"] = latency_ms
    return prediction


def evaluate_baseline(
    records: Sequence[dict[str, Any]],
    baseline: str,
    *,
    seed: int = DEFAULT_SEED,
    model: str | None = None,
    size_gb: float = 0.0,
    drag_tolerance_px: float = 5.0,
) -> dict[str, Any]:
    """Run a built-in baseline ('random' or 'center') and score predictions."""
    if baseline not in BASELINES:
        raise ValueError(
            f"Unsupported baseline {baseline!r}; expected one of {', '.join(BASELINES)}"
        )

    rng = random.Random(seed)
    predictions: list[dict[str, Any]] = []
    for record in records:
        start = time.perf_counter()
        if baseline == "random":
            cells = predict_random(record, rng)
        else:
            cells = predict_center(record)
        latency_ms = (time.perf_counter() - start) * 1000.0
        predictions.append(
            {
                "cells": cells,
                "refused": False,
                "latency_ms": latency_ms,
            }
        )

    return evaluate_predictions(
        records,
        predictions,
        model=model or baseline,
        size_gb=size_gb,
        drag_tolerance_px=drag_tolerance_px,
    )


def evaluate_command(
    records: Sequence[dict[str, Any]],
    command_template: str,
    *,
    model: str,
    size_gb: float = 0.0,
    timeout: float = DEFAULT_TIMEOUT_SEC,
    drag_tolerance_px: float = 5.0,
) -> dict[str, Any]:
    """Run an external model command per record and score its predictions."""
    predictions = [
        run_command_prediction(command_template, record, timeout=timeout)
        for record in records
    ]
    return evaluate_predictions(
        records,
        predictions,
        model=model,
        size_gb=size_gb,
        drag_tolerance_px=drag_tolerance_px,
    )


def read_results_csv(path: str | Path) -> list[dict[str, Any]]:
    """Read and validate score rows from an existing results.csv file."""
    csv_path = Path(path)
    if not csv_path.is_file():
        return []

    rows: list[dict[str, Any]] = []
    with csv_path.open("r", encoding="utf-8", newline="") as handle:
        reader = csv.DictReader(handle)
        for raw in reader:
            score = {
                "model": raw["model"],
                "size_gb": float(raw["size_gb"]),
                "cells_accuracy": float(raw["cells_accuracy"]),
                "text_accuracy": float(raw["text_accuracy"]),
                "drag_error": float(raw["drag_error"]),
                "latency_ms": float(raw["latency_ms"]),
                "refusals": int(raw["refusals"]),
            }
            validate_score(score)
            rows.append(score)
    return rows


def write_results_csv(
    path: str | Path,
    scores: Sequence[dict[str, Any]],
    *,
    append: bool = False,
) -> list[dict[str, Any]]:
    """Write validated score rows to results.csv with one row per model."""
    csv_path = Path(path)
    combined: list[dict[str, Any]] = []
    index_by_model: dict[str, int] = {}

    if append and csv_path.is_file():
        for existing in read_results_csv(csv_path):
            index_by_model[existing["model"]] = len(combined)
            combined.append(existing)

    for entry in scores:
        validated = dict(validate_score(entry))
        model_name = validated["model"]
        if model_name in index_by_model:
            combined[index_by_model[model_name]] = validated
        else:
            index_by_model[model_name] = len(combined)
            combined.append(validated)

    csv_path.parent.mkdir(parents=True, exist_ok=True)
    with csv_path.open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(
            handle,
            fieldnames=CSV_COLUMNS,
            lineterminator="\n",
        )
        writer.writeheader()
        for row in combined:
            writer.writerow({col: row[col] for col in CSV_COLUMNS})

    return combined


def run_leaderboard(
    dataset_path: str | Path,
    *,
    out_path: str | Path = "results.csv",
    baselines: Sequence[str] = (),
    model: str | None = None,
    command: str | None = None,
    size_gb: float = 0.0,
    seed: int = DEFAULT_SEED,
    timeout: float = DEFAULT_TIMEOUT_SEC,
    drag_tolerance_px: float = 5.0,
    append: bool = False,
    require_images: bool = False,
    verify_sha256: bool = False,
) -> list[dict[str, Any]]:
    """Run selected baselines and/or a model command and write results.csv."""
    records = load_jsonl(
        dataset_path,
        require_images=require_images,
        verify_sha256=verify_sha256,
    )

    summaries: list[dict[str, Any]] = []
    for name in baselines:
        summaries.append(
            evaluate_baseline(
                records,
                name,
                seed=seed,
                size_gb=0.0,
                drag_tolerance_px=drag_tolerance_px,
            )
        )

    if command is not None:
        if not model:
            raise ValueError("model name is required when command is provided")
        summaries.append(
            evaluate_command(
                records,
                command,
                model=model,
                size_gb=size_gb,
                timeout=timeout,
                drag_tolerance_px=drag_tolerance_px,
            )
        )
    elif model is not None:
        if model not in BASELINES:
            raise ValueError(
                f"command is required for non-baseline model {model!r}"
            )
        summaries.append(
            evaluate_baseline(
                records,
                model,
                seed=seed,
                size_gb=size_gb,
                drag_tolerance_px=drag_tolerance_px,
            )
        )

    if not summaries:
        raise ValueError("Select at least one baseline or a model command")

    write_results_csv(
        out_path,
        [summary["score"] for summary in summaries],
        append=append,
    )
    return summaries


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Run GridBench models or built-in baselines and write results.csv."
    )
    parser.add_argument(
        "--dataset",
        required=True,
        help="Path to dataset JSONL.",
    )
    parser.add_argument(
        "--out",
        default="results.csv",
        help="Output CSV path (default: results.csv).",
    )
    parser.add_argument(
        "--baselines",
        nargs="+",
        choices=BASELINES,
        default=[],
        help="Built-in baselines to run (random, center).",
    )
    parser.add_argument(
        "--model",
        default=None,
        help="Model name for --command or a single built-in baseline.",
    )
    parser.add_argument(
        "--command",
        default=None,
        help=(
            "Command template run per record, e.g. "
            "'python3 mymodel.py --image {image} --instruction {instruction} "
            "--rows {rows} --cols {cols}'."
        ),
    )
    parser.add_argument(
        "--size-gb",
        type=float,
        default=0.0,
        help="Model size in GB (default: 0.0).",
    )
    parser.add_argument(
        "--seed",
        type=int,
        default=DEFAULT_SEED,
        help=f"Random seed for the random baseline (default: {DEFAULT_SEED}).",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=DEFAULT_TIMEOUT_SEC,
        help=f"Per-record command timeout in seconds (default: {DEFAULT_TIMEOUT_SEC}).",
    )
    parser.add_argument(
        "--drag-tolerance",
        type=float,
        default=5.0,
        help="Pixel tolerance for drag targets (default: 5.0).",
    )
    parser.add_argument(
        "--append",
        action="store_true",
        help="Merge into an existing results.csv instead of overwriting.",
    )
    parser.add_argument(
        "--require-images",
        action="store_true",
        help="Fail if any dataset image file is missing.",
    )
    parser.add_argument(
        "--verify-sha256",
        action="store_true",
        help="Verify SHA-256 digests of dataset image files.",
    )
    args = parser.parse_args(argv)

    if not args.baselines and args.command is None and args.model is None:
        parser.error("provide --baselines and/or --model with --command")
    if args.command is not None and not args.model:
        parser.error("--model is required when --command is set")

    summaries = run_leaderboard(
        args.dataset,
        out_path=args.out,
        baselines=args.baselines,
        model=args.model,
        command=args.command,
        size_gb=args.size_gb,
        seed=args.seed,
        timeout=args.timeout,
        drag_tolerance_px=args.drag_tolerance,
        append=args.append,
        require_images=args.require_images,
        verify_sha256=args.verify_sha256,
    )

    scores = [summary["score"] for summary in summaries]
    ci_by_model = {
        summary["score"]["model"]: summary["cells_accuracy_ci_95"]
        for summary in summaries
    }
    print_score_table(scores, ci_by_model=ci_by_model)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
