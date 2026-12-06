"""Unit tests for GridBench loader, prompts, scorer, and synthetic generator."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import pytest

from gridbench.loader import (
    ValidationError,
    load_jsonl,
    validate_record,
    validate_score,
)
from gridbench.prompts import build_prompt, render_grid_map
from gridbench.scorer import (
    cell_accuracy_ci,
    evaluate_predictions,
    format_score_table,
    score_cells,
    score_drag,
    score_text,
)
from gridbench.synth import SHAPES, generate_dataset


def _sample_record(sha: str = "a" * 64, **overrides) -> dict:
    base = {
        "image_sha256": sha,
        "instruction": "Select all tiles showing a circle",
        "rows": 3,
        "cols": 3,
        "cells": [0, 4, 8],
        "worker": "labeler-1",
        "confidence": 0.95,
    }
    base.update(overrides)
    return base


def test_loader_validates_and_resolves_relative_paths(tmp_path: Path) -> None:
    images_dir = tmp_path / "images"
    images_dir.mkdir()
    img_bytes = b"fake-grid-image-bytes"
    digest = hashlib.sha256(img_bytes).hexdigest()
    (images_dir / f"{digest}.png").write_bytes(img_bytes)

    explicit_bytes = b"another-grid-image"
    explicit_digest = hashlib.sha256(explicit_bytes).hexdigest()
    custom_rel = Path("tiles/widget.png")
    (tmp_path / custom_rel).parent.mkdir(parents=True)
    (tmp_path / custom_rel).write_bytes(explicit_bytes)

    dataset = tmp_path / "dataset.jsonl"
    rec1 = _sample_record(sha=digest)
    rec2 = _sample_record(sha=explicit_digest, image="tiles/widget.png", cells=[2, 5])
    dataset.write_text(
        json.dumps(rec1) + "\n" + json.dumps(rec2) + "\n",
        encoding="utf-8",
    )

    loaded = load_jsonl(dataset, require_images=True, verify_sha256=True)
    assert len(loaded) == 2
    assert loaded[0]["image_path"] == (images_dir / f"{digest}.png").resolve()
    assert loaded[1]["image_path"] == (tmp_path / custom_rel).resolve()


@pytest.mark.parametrize(
    "bad_record",
    [
        {"instruction": "missing fields"},
        _sample_record(image_sha256="not-a-sha"),
        _sample_record(image_sha256="A" * 64),
        _sample_record(rows=0),
        _sample_record(cols=True),
        _sample_record(confidence=1.5),
        _sample_record(confidence=-0.1),
        _sample_record(cells=[1, 1]),
        _sample_record(cells=[9]),
        _sample_record(cells=[-1]),
        _sample_record(extra_key="not-allowed"),
        _sample_record(instruction=""),
    ],
)
def test_loader_rejects_invalid_records(tmp_path: Path, bad_record: dict) -> None:
    dataset = tmp_path / "bad.jsonl"
    dataset.write_text(json.dumps(bad_record) + "\n", encoding="utf-8")
    with pytest.raises(ValidationError):
        load_jsonl(dataset)


def test_loader_rejects_escaping_or_absolute_image_path(tmp_path: Path) -> None:
    for bad_path in ("/etc/passwd", "../outside.png"):
        dataset = tmp_path / "bad_path.jsonl"
        dataset.write_text(
            json.dumps(_sample_record(image=bad_path)) + "\n",
            encoding="utf-8",
        )
        with pytest.raises(ValidationError):
            load_jsonl(dataset)


def test_loader_detects_sha256_mismatch(tmp_path: Path) -> None:
    images_dir = tmp_path / "images"
    images_dir.mkdir()
    declared_sha = "b" * 64
    (images_dir / f"{declared_sha}.png").write_bytes(b"different-content")

    dataset = tmp_path / "mismatch.jsonl"
    dataset.write_text(json.dumps(_sample_record(sha=declared_sha)) + "\n", encoding="utf-8")
    with pytest.raises(ValidationError, match="image_sha256 mismatch"):
        load_jsonl(dataset, verify_sha256=True)


def test_score_schema_validation() -> None:
    valid = {
        "model": "tiny-grid-v1",
        "size_gb": 2.5,
        "cells_accuracy": 0.75,
        "text_accuracy": 0.9,
        "drag_error": 3.2,
        "latency_ms": 145.0,
        "declined": 1,
    }
    assert validate_score(valid) == valid

    invalid = dict(valid, declined=-1)
    with pytest.raises(ValidationError):
        validate_score(invalid)


def test_prompt_template_and_grid_map() -> None:
    prompt = build_prompt(3, 3, "circle")
    assert prompt == (
        "This is a web UI widget with 3 rows and 3 columns, "
        "numbered left to right, top to bottom from 0. "
        "Select the cells that show: circle. "
        'Answer with JSON only: {"cells": [...]}'
    )

    grid_text = render_grid_map(3, 3)
    assert "|  0 |  1 |  2 |" in grid_text
    assert "|  6 |  7 |  8 |" in grid_text

    marked = render_grid_map(3, 3, selected=[0, 4])
    assert "0*" in marked
    assert "4*" in marked


def test_exact_set_scoring() -> None:
    exact = score_cells([4, 0, 8], [0, 4, 8])
    assert exact.exact_match is True
    assert exact.precision == pytest.approx(1.0)
    assert exact.recall == pytest.approx(1.0)
    assert exact.over_selections == 0
    assert exact.missed == 0

    partial = score_cells([0, 4], [0, 4, 8])
    assert partial.exact_match is False
    assert partial.precision == pytest.approx(1.0)
    assert partial.recall == pytest.approx(2 / 3)
    assert partial.over_selections == 0
    assert partial.missed == 1

    both_empty = score_cells([], [])
    assert both_empty.exact_match is True
    assert both_empty.precision == pytest.approx(1.0)
    assert both_empty.recall == pytest.approx(1.0)


def test_over_selection_scoring() -> None:
    res = score_cells([1, 4, 5, 7], [1, 4])
    assert res.exact_match is False
    assert res.over_selections == 2
    assert res.missed == 0
    assert res.precision == pytest.approx(0.5)
    assert res.recall == pytest.approx(1.0)


def test_text_scoring_case_insensitive() -> None:
    assert score_text("Select Star", "select star") is True
    assert score_text("  TRIANGLE  ", "triangle") is True
    assert score_text("circle", "square") is False


def test_drag_tolerance_scoring() -> None:
    one_d_ok = score_drag(102.5, 100.0, tolerance_px=3.0)
    assert one_d_ok.within_tolerance is True
    assert one_d_ok.error_px == pytest.approx(2.5)

    one_d_miss = score_drag(106.0, 100.0, tolerance_px=5.0)
    assert one_d_miss.within_tolerance is False
    assert one_d_miss.error_px == pytest.approx(6.0)

    two_d_boundary = score_drag((3.0, 4.0), (0.0, 0.0), tolerance_px=5.0)
    assert two_d_boundary.within_tolerance is True
    assert two_d_boundary.error_px == pytest.approx(5.0)

    two_d_miss = score_drag((3.1, 4.0), (0.0, 0.0), tolerance_px=5.0)
    assert two_d_miss.within_tolerance is False
    assert two_d_miss.error_px > 5.0


def test_ci_and_score_table() -> None:
    low, high = cell_accuracy_ci(30, 40)
    assert 0.0 < low < 0.75 < high < 1.0

    records = [
        _sample_record(cells=[0, 1]),
        _sample_record(cells=[2, 3]),
        _sample_record(cells=[4]),
        _sample_record(cells=[5, 6]),
    ]
    predictions = [
        {
            "cells": [0, 1],
            "predicted_text": "Circle",
            "expected_text": "circle",
            "predicted_drag": (10, 10),
            "expected_drag": (13, 14),
            "latency_ms": 100.0,
        },
        {
            "cells": [2, 3, 7],
            "predicted_text": "STAR",
            "expected_text": "star",
            "predicted_drag": (20, 20),
            "expected_drag": (20, 22),
            "latency_ms": 120.0,
        },
        {
            "cells": [4],
            "predicted_text": "wrong",
            "expected_text": "square",
            "latency_ms": 80.0,
        },
        {
            "refused": True,
            "latency_ms": 50.0,
        },
    ]

    summary = evaluate_predictions(
        records,
        predictions,
        model="model-alpha",
        size_gb=1.8,
        drag_tolerance_px=5.0,
    )
    assert summary["exact_matches"] == 2
    assert summary["over_selections"] == 1
    assert summary["score"]["cells_accuracy"] == pytest.approx(0.5)
    assert summary["score"]["text_accuracy"] == pytest.approx(2 / 3, abs=1e-5)
    assert summary["score"]["drag_error"] == pytest.approx(3.5)
    assert summary["score"]["declined"] == 1

    table = format_score_table(
        [summary["score"]],
        ci_by_model={"model-alpha": summary["cells_accuracy_ci_95"]},
    )
    assert "model-alpha" in table
    assert "cells_95_ci" in table
    assert "[" in table and "]" in table


def test_synth_determinism_and_coverage(tmp_path: Path) -> None:
    out_a = tmp_path / "run_a"
    out_b = tmp_path / "run_b"
    out_c = tmp_path / "run_c"

    records_a = generate_dataset(out_a, seed=42)
    records_b = generate_dataset(out_b, seed=42)
    records_c = generate_dataset(out_c, seed=99)

    assert len(records_a) >= 40
    assert records_a == records_b
    assert (out_a / "dataset.jsonl").read_bytes() == (
        out_b / "dataset.jsonl"
    ).read_bytes()

    for rec in records_a:
        validate_record(rec)
        img_a = (out_a / "images" / f"{rec['image_sha256']}.png").read_bytes()
        img_b = (out_b / "images" / f"{rec['image_sha256']}.png").read_bytes()
        assert img_a == img_b

    grid_dims = {(r["rows"], r["cols"]) for r in records_a}
    assert grid_dims == {(3, 3), (4, 4)}

    instructions = " ".join(r["instruction"] for r in records_a)
    for shape in SHAPES:
        assert shape in instructions

    loaded = load_jsonl(
        out_a / "dataset.jsonl", require_images=True, verify_sha256=True
    )
    assert len(loaded) == len(records_a)
    assert records_a != records_c
