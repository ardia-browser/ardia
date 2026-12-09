"""Command-based leaderboard runner for GridBench."""

from __future__ import annotations

import argparse
import csv
import shlex
import subprocess
import time
from collections.abc import Sequence
from pathlib import Path
from typing import Any

from gridbench.answers import classify_answer, parse_cells
from gridbench.loader import load_jsonl, validate_score
from gridbench.scorer import evaluate_predictions, print_score_table

SCORE_FIELDS: tuple[str, ...] = (
    "model",
    "size_gb",
    "cells_accuracy",
    "text_accuracy",
    "drag_error",
    "latency_ms",
    "declined",
)

COMMAND_PLACEHOLDERS: tuple[str, ...] = ("image", "instruction", "rows", "cols")


def format_command(
    command_template: str,
    *,
    image: str | Path,
    instruction: str,
    rows: int,
    cols: int,
) -> list[str]:
    """Split a runner command template and substitute record placeholders."""
    if not isinstance(command_template, str) or not command_template.strip():
        raise ValueError("command_template must be a non-empty string")
    tokens = shlex.split(command_template)
    if not tokens:
        raise ValueError("command_template must contain a command")

    values = {
        "image": str(image),
        "instruction": str(instruction),
        "rows": str(rows),
        "cols": str(cols),
    }
    formatted: list[str] = []
    for token in tokens:
        updated = token
        for key, value in values.items():
            updated = updated.replace("{" + key + "}", value)
        formatted.append(updated)
    return formatted


def write_results_csv(
    scores: Sequence[dict[str, Any]],
    output_path: str | Path,
    *,
    append: bool = False,
) -> Path:
    """Write validated score rows to a CSV file using the schema score fields."""
    dest = Path(output_path)
    dest.parent.mkdir(parents=True, exist_ok=True)

    for score in scores:
        validate_score(score)

    write_header = not (append and dest.is_file() and dest.stat().st_size > 0)
    mode = "a" if append else "w"
    with dest.open(mode, encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(SCORE_FIELDS))
        if write_header:
            writer.writeheader()
        for score in scores:
            writer.writerow({field: score[field] for field in SCORE_FIELDS})
    return dest


def run_leaderboard(
    dataset_path: str | Path,
    command_template: str,
    output_csv: str | Path = "results.csv",
    *,
    model: str = "model",
    size_gb: float = 0.0,
    timeout_s: float | None = 60.0,
    require_images: bool = False,
    append: bool = False,
) -> dict[str, Any]:
    """Run a command template on each dataset record, score outputs, and write CSV."""
    if timeout_s is not None and timeout_s <= 0:
        raise ValueError("timeout_s must be positive or None")

    records = load_jsonl(dataset_path, require_images=require_images)
    predictions: list[dict[str, Any]] = []
    answer_counts = {"json": 0, "prose": 0, "empty": 0}

    for record in records:
        argv = format_command(
            command_template,
            image=record["image_path"],
            instruction=record["instruction"],
            rows=record["rows"],
            cols=record["cols"],
        )
        start = time.perf_counter()
        timed_out = False
        try:
            completed = subprocess.run(
                argv,
                capture_output=True,
                text=True,
                timeout=timeout_s,
                check=False,
            )
            raw_output = completed.stdout
            returncode = completed.returncode
        except subprocess.TimeoutExpired:
            raw_output = ""
            returncode = -1
            timed_out = True
        latency_ms = (time.perf_counter() - start) * 1000.0

        kind = classify_answer(raw_output)
        answer_counts[kind] += 1

        cells = parse_cells(raw_output) if returncode == 0 else None
        declined = returncode != 0 or cells is None

        predictions.append(
            {
                "cells": cells,
                "latency_ms": latency_ms,
                "declined": declined,
                "answer_kind": kind,
                "returncode": returncode,
                "timed_out": timed_out,
            }
        )

    evaluation = evaluate_predictions(
        records,
        predictions,
        model=model,
        size_gb=size_gb,
    )
    csv_path = write_results_csv([evaluation["score"]], output_csv, append=append)

    return {
        **evaluation,
        "answer_counts": answer_counts,
        "predictions": predictions,
        "results_csv": csv_path,
    }


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Run a model command over a GridBench JSONL dataset, score JSON cell "
            "answers, and write results.csv."
        )
    )
    parser.add_argument("--dataset", required=True, help="Path to dataset JSONL.")
    parser.add_argument(
        "--command",
        required=True,
        help="Runner command template using {image} {instruction} {rows} {cols}.",
    )
    parser.add_argument(
        "--out",
        default="results.csv",
        help="Output CSV path (default: results.csv).",
    )
    parser.add_argument(
        "--model",
        default="model",
        help="Model name recorded in the score row (default: model).",
    )
    parser.add_argument(
        "--size-gb",
        type=float,
        default=0.0,
        help="Model size in GB (default: 0.0).",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=60.0,
        help="Per-record command timeout in seconds (default: 60.0).",
    )
    parser.add_argument(
        "--require-images",
        action="store_true",
        help="Require image files referenced by the dataset to exist on disk.",
    )
    parser.add_argument(
        "--append",
        action="store_true",
        help="Append to an existing results CSV instead of overwriting.",
    )
    args = parser.parse_args(argv)

    summary = run_leaderboard(
        args.dataset,
        args.command,
        args.out,
        model=args.model,
        size_gb=args.size_gb,
        timeout_s=args.timeout,
        require_images=args.require_images,
        append=args.append,
    )
    ci = summary["cells_accuracy_ci_95"]
    print_score_table([summary["score"]], ci_by_model={args.model: ci})
    counts = summary["answer_counts"]
    print(
        f"Wrote {summary['results_csv']} | "
        f"Declined: {summary['score']['declined']}/{summary['total']} | "
        f"Answers: json={counts['json']} prose={counts['prose']} empty={counts['empty']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
