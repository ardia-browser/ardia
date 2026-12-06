"""Scoring metrics, confidence intervals, and table output for GridBench."""

from __future__ import annotations

import argparse
import json
import math
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from gridbench.loader import load_jsonl, validate_score

Z_95 = 1.959963984540054


@dataclass(frozen=True)
class CellScore:
    exact_match: bool
    precision: float
    recall: float
    over_selections: int
    missed: int


@dataclass(frozen=True)
class DragScore:
    error_px: float
    within_tolerance: bool
    tolerance_px: float


def score_cells(
    predicted: Iterable[int],
    expected: Iterable[int],
) -> CellScore:
    """Score predicted cell indices against expected cell indices."""
    pred_set = set(predicted)
    exp_set = set(expected)

    exact_match = pred_set == exp_set
    true_positives = len(pred_set & exp_set)
    over_selections = len(pred_set - exp_set)
    missed = len(exp_set - pred_set)

    if not pred_set:
        precision = 1.0 if not exp_set else 0.0
    else:
        precision = true_positives / len(pred_set)

    if not exp_set:
        recall = 1.0
    else:
        recall = true_positives / len(exp_set)

    return CellScore(
        exact_match=exact_match,
        precision=precision,
        recall=recall,
        over_selections=over_selections,
        missed=missed,
    )


def score_text(predicted: str, expected: str) -> bool:
    """Compare predicted and expected text case-insensitively."""
    return predicted.strip().casefold() == expected.strip().casefold()


def score_drag(
    predicted: float | Sequence[float],
    expected: float | Sequence[float],
    tolerance_px: float = 5.0,
) -> DragScore:
    """Score a predicted drag position against expected within pixel tolerance.

    Accepts either 1D scalar pixel offsets or 2D (x, y) pixel coordinates.
    """
    if tolerance_px < 0:
        raise ValueError("tolerance_px must be non-negative")

    if isinstance(predicted, (int, float)) and not isinstance(predicted, bool):
        if not (isinstance(expected, (int, float)) and not isinstance(expected, bool)):
            raise TypeError("predicted and expected must both be scalars or both be 2D points")
        error_px = abs(float(predicted) - float(expected))
    elif isinstance(predicted, Sequence) and isinstance(expected, Sequence):
        if len(predicted) != 2 or len(expected) != 2:
            raise ValueError("2D drag coordinates must have length 2")
        error_px = math.hypot(
            float(predicted[0]) - float(expected[0]),
            float(predicted[1]) - float(expected[1]),
        )
    else:
        raise TypeError("predicted and expected must both be scalars or both be 2D points")

    return DragScore(
        error_px=error_px,
        within_tolerance=error_px <= tolerance_px,
        tolerance_px=float(tolerance_px),
    )


def cell_accuracy_ci(
    exact_matches: int,
    total: int,
    z: float = Z_95,
) -> tuple[float, float]:
    """Compute the 95% Wilson score confidence interval for cell accuracy."""
    if total < 0 or exact_matches < 0 or exact_matches > total:
        raise ValueError(
            f"invalid counts: exact_matches={exact_matches}, total={total}"
        )
    if total == 0:
        return (0.0, 0.0)

    p = exact_matches / total
    z2 = z * z
    denom = 1.0 + z2 / total
    center = (p + z2 / (2.0 * total)) / denom
    margin = (z * math.sqrt((p * (1.0 - p) + z2 / (4.0 * total)) / total)) / denom
    return (max(0.0, center - margin), min(1.0, center + margin))


def evaluate_predictions(
    records: Sequence[dict[str, Any]],
    predictions: Sequence[dict[str, Any]],
    *,
    model: str,
    size_gb: float = 0.0,
    drag_tolerance_px: float = 5.0,
) -> dict[str, Any]:
    """Evaluate a sequence of model predictions against dataset records.

    Returns a dictionary containing the schema-valid ``score`` dict plus
    detailed breakdown metrics and the 95% confidence interval.
    """
    if len(records) != len(predictions):
        raise ValueError(
            f"record count ({len(records)}) does not match prediction count ({len(predictions)})"
        )

    total = len(records)
    exact_matches = 0
    precision_sum = 0.0
    recall_sum = 0.0
    over_selection_total = 0

    text_total = 0
    text_matches = 0

    drag_errors: list[float] = []
    drag_within = 0

    latencies: list[float] = []
    refusals = 0

    for record, pred in zip(records, predictions):
        if pred.get("refused"):
            refusals += 1
            pred_cells: list[int] = []
        else:
            raw_cells = pred.get("cells")
            if raw_cells is None:
                refusals += 1
                pred_cells = []
            else:
                pred_cells = list(raw_cells)

        cell_res = score_cells(pred_cells, record["cells"])
        if cell_res.exact_match:
            exact_matches += 1
        precision_sum += cell_res.precision
        recall_sum += cell_res.recall
        over_selection_total += cell_res.over_selections

        if "expected_text" in pred and "predicted_text" in pred:
            text_total += 1
            if score_text(str(pred["predicted_text"]), str(pred["expected_text"])):
                text_matches += 1

        if "expected_drag" in pred and "predicted_drag" in pred:
            drag_res = score_drag(
                pred["predicted_drag"],
                pred["expected_drag"],
                tolerance_px=drag_tolerance_px,
            )
            drag_errors.append(drag_res.error_px)
            if drag_res.within_tolerance:
                drag_within += 1

        if "latency_ms" in pred and pred["latency_ms"] is not None:
            latencies.append(float(pred["latency_ms"]))

    cells_accuracy = exact_matches / total if total else 0.0
    text_accuracy = text_matches / text_total if text_total else 0.0
    mean_drag_error = sum(drag_errors) / len(drag_errors) if drag_errors else 0.0
    mean_latency_ms = sum(latencies) / len(latencies) if latencies else 0.0
    ci_low, ci_high = cell_accuracy_ci(exact_matches, total)

    score = {
        "model": model,
        "size_gb": round(float(size_gb), 4),
        "cells_accuracy": round(cells_accuracy, 6),
        "text_accuracy": round(text_accuracy, 6),
        "drag_error": round(mean_drag_error, 4),
        "latency_ms": round(mean_latency_ms, 2),
        "refusals": refusals,
    }
    validate_score(score)

    return {
        "score": score,
        "total": total,
        "exact_matches": exact_matches,
        "cells_accuracy_ci_95": (ci_low, ci_high),
        "mean_precision": precision_sum / total if total else 0.0,
        "mean_recall": recall_sum / total if total else 0.0,
        "over_selections": over_selection_total,
        "drag_within_tolerance": drag_within,
        "drag_total": len(drag_errors),
    }


def format_score_table(
    scores: Sequence[dict[str, Any]],
    ci_by_model: dict[str, tuple[float, float]] | None = None,
) -> str:
    """Format score entries and 95% cell-accuracy intervals as a plain text table."""
    headers = [
        "model",
        "size_gb",
        "cells_acc",
        "cells_95_ci",
        "text_acc",
        "drag_err_px",
        "latency_ms",
        "refusals",
    ]
    rows: list[list[str]] = []
    for entry in scores:
        validate_score(entry)
        model_name = entry["model"]
        ci = ci_by_model.get(model_name) if ci_by_model else None
        ci_str = f"[{ci[0]:.3f}, {ci[1]:.3f}]" if ci is not None else "n/a"
        rows.append(
            [
                model_name,
                f"{entry['size_gb']:.2f}",
                f"{entry['cells_accuracy']:.3f}",
                ci_str,
                f"{entry['text_accuracy']:.3f}",
                f"{entry['drag_error']:.2f}",
                f"{entry['latency_ms']:.1f}",
                str(entry["refusals"]),
            ]
        )

    widths = [len(h) for h in headers]
    for row in rows:
        for i, cell in enumerate(row):
            widths[i] = max(widths[i], len(cell))

    def fmt_row(items: Sequence[str]) -> str:
        return " | ".join(
            item.ljust(widths[i]) if i == 0 else item.rjust(widths[i])
            for i, item in enumerate(items)
        )

    sep = "-+-".join("-" * w for w in widths)
    lines = [fmt_row(headers), sep]
    lines.extend(fmt_row(row) for row in rows)
    return "\n".join(lines)


def print_score_table(
    scores: Sequence[dict[str, Any]],
    ci_by_model: dict[str, tuple[float, float]] | None = None,
) -> str:
    """Print the formatted score table and return the rendered string."""
    table = format_score_table(scores, ci_by_model=ci_by_model)
    print(table)
    return table


def _load_predictions_jsonl(path: Path) -> list[dict[str, Any]]:
    items: list[dict[str, Any]] = []
    with path.open("r", encoding="utf-8") as handle:
        for line in handle:
            stripped = line.strip()
            if stripped:
                items.append(json.loads(stripped))
    return items


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Score GridBench JSONL predictions against a dataset."
    )
    parser.add_argument("--dataset", required=True, help="Path to dataset JSONL.")
    parser.add_argument(
        "--predictions", required=True, help="Path to predictions JSONL."
    )
    parser.add_argument("--model", required=True, help="Model name for the score row.")
    parser.add_argument(
        "--size-gb", type=float, default=0.0, help="Model size in GB."
    )
    parser.add_argument(
        "--drag-tolerance",
        type=float,
        default=5.0,
        help="Pixel tolerance for drag targets.",
    )
    args = parser.parse_args(argv)

    records = load_jsonl(args.dataset)
    predictions = _load_predictions_jsonl(Path(args.predictions))
    result = evaluate_predictions(
        records,
        predictions,
        model=args.model,
        size_gb=args.size_gb,
        drag_tolerance_px=args.drag_tolerance,
    )
    ci = result["cells_accuracy_ci_95"]
    print_score_table([result["score"]], ci_by_model={args.model: ci})
    print(
        f"Exact matches: {result['exact_matches']}/{result['total']} | "
        f"95% CI: [{ci[0]:.3f}, {ci[1]:.3f}] | "
        f"Precision: {result['mean_precision']:.3f} | "
        f"Recall: {result['mean_recall']:.3f} | "
        f"Over-selections: {result['over_selections']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
