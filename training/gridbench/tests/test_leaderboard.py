"""Unit tests for GridBench leaderboard runner and built-in baselines."""

from __future__ import annotations

import csv
import hashlib
import json
import random
import sys
from pathlib import Path

import pytest

from gridbench.leaderboard import (
    CSV_COLUMNS,
    build_command,
    center_cell,
    evaluate_baseline,
    main,
    parse_model_output,
    predict_center,
    predict_random,
    read_results_csv,
    run_leaderboard,
)


def _write_dataset(tmp_path: Path, records: list[dict]) -> Path:
    images_dir = tmp_path / "images"
    images_dir.mkdir(exist_ok=True)
    jsonl_path = tmp_path / "dataset.jsonl"
    lines: list[str] = []
    for idx, rec in enumerate(records):
        img_bytes = f"tile-grid-image-{idx}".encode("utf-8")
        digest = hashlib.sha256(img_bytes).hexdigest()
        (images_dir / f"{digest}.png").write_bytes(img_bytes)
        entry = {
            "image_sha256": digest,
            "instruction": rec["instruction"],
            "rows": rec["rows"],
            "cols": rec["cols"],
            "cells": rec["cells"],
            "worker": "test-worker",
            "confidence": 1.0,
        }
        lines.append(json.dumps(entry))
    jsonl_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return jsonl_path


def test_random_baseline_is_deterministic_with_seed() -> None:
    records = [
        {"rows": 3, "cols": 3, "cells": [0, 4]},
        {"rows": 4, "cols": 4, "cells": [2, 7, 15]},
        {"rows": 3, "cols": 3, "cells": [1]},
        {"rows": 4, "cols": 4, "cells": [5, 10]},
    ]

    rng_a = random.Random(123)
    rng_b = random.Random(123)
    rng_c = random.Random(456)

    preds_a = [predict_random(rec, rng_a) for rec in records]
    preds_b = [predict_random(rec, rng_b) for rec in records]
    preds_c = [predict_random(rec, rng_c) for rec in records]

    assert preds_a == preds_b
    assert preds_a != preds_c

    for rec, cells in zip(records, preds_a):
        total = rec["rows"] * rec["cols"]
        assert 1 <= len(cells) <= total
        assert cells == sorted(set(cells))
        assert all(0 <= idx < total for idx in cells)

    summary_a = evaluate_baseline(records, "random", seed=123)
    summary_b = evaluate_baseline(records, "random", seed=123)
    assert summary_a["exact_matches"] == summary_b["exact_matches"]
    assert summary_a["score"]["cells_accuracy"] == summary_b["score"]["cells_accuracy"]
    assert summary_a["score"]["refusals"] == 0


def test_center_baseline_returns_middle_index() -> None:
    assert center_cell(3, 3) == 4
    assert center_cell(4, 4) == 10
    assert center_cell(5, 5) == 12
    assert center_cell(1, 1) == 0
    assert center_cell(3, 5) == 7

    assert predict_center({"rows": 3, "cols": 3}) == [4]
    assert predict_center({"rows": 4, "cols": 4}) == [10]

    records = [
        {"rows": 3, "cols": 3, "cells": [4]},
        {"rows": 4, "cols": 4, "cells": [10]},
        {"rows": 3, "cols": 3, "cells": [0, 1]},
    ]
    summary = evaluate_baseline(records, "center")
    assert summary["exact_matches"] == 2
    assert summary["score"]["model"] == "center"
    assert summary["score"]["cells_accuracy"] == pytest.approx(2 / 3, abs=1e-6)
    assert summary["score"]["refusals"] == 0


def test_results_csv_has_one_row_per_model(tmp_path: Path) -> None:
    dataset = _write_dataset(
        tmp_path,
        [
            {"instruction": "Select circle tiles", "rows": 3, "cols": 3, "cells": [4]},
            {"instruction": "Select square tiles", "rows": 4, "cols": 4, "cells": [10]},
            {"instruction": "Select star tiles", "rows": 3, "cols": 3, "cells": [0, 2]},
        ],
    )
    out_csv = tmp_path / "results.csv"

    run_leaderboard(
        dataset,
        out_path=out_csv,
        baselines=["random", "center"],
        seed=42,
    )

    with out_csv.open("r", encoding="utf-8", newline="") as handle:
        reader = csv.DictReader(handle)
        assert tuple(reader.fieldnames or ()) == CSV_COLUMNS
        rows = list(reader)

    assert len(rows) == 2
    assert [row["model"] for row in rows] == ["random", "center"]

    # Append a command model and verify one row per model.
    helper_script = tmp_path / "echo_model.py"
    helper_script.write_text(
        "import argparse, json\n"
        "p = argparse.ArgumentParser()\n"
        "p.add_argument('--image', required=True)\n"
        "p.add_argument('--instruction', required=True)\n"
        "p.add_argument('--rows', type=int, required=True)\n"
        "p.add_argument('--cols', type=int, required=True)\n"
        "a = p.parse_args()\n"
        "mid = (a.rows // 2) * a.cols + (a.cols // 2)\n"
        "print(json.dumps({'cells': [mid]}))\n",
        encoding="utf-8",
    )
    cmd = (
        f"{sys.executable} {helper_script} "
        "--image {image} --instruction {instruction} --rows {rows} --cols {cols}"
    )

    run_leaderboard(
        dataset,
        out_path=out_csv,
        model="cmd-center",
        command=cmd,
        size_gb=1.25,
        append=True,
    )

    parsed_rows = read_results_csv(out_csv)
    assert [row["model"] for row in parsed_rows] == ["random", "center", "cmd-center"]
    assert parsed_rows[2]["size_gb"] == pytest.approx(1.25)
    assert parsed_rows[2]["cells_accuracy"] == pytest.approx(2 / 3, abs=1e-6)
    assert parsed_rows[2]["refusals"] == 0

    # Re-running an existing model updates its row rather than duplicating it.
    run_leaderboard(
        dataset,
        out_path=out_csv,
        model="center",
        append=True,
    )
    updated_rows = read_results_csv(out_csv)
    assert len(updated_rows) == 3
    assert [row["model"] for row in updated_rows] == ["random", "center", "cmd-center"]


def test_refusing_command_increments_refusals(tmp_path: Path) -> None:
    dataset = _write_dataset(
        tmp_path,
        [
            {"instruction": "Select circle tiles", "rows": 3, "cols": 3, "cells": [0]},
            {"instruction": "Select star tiles", "rows": 3, "cols": 3, "cells": [4]},
            {"instruction": "Select square tiles", "rows": 4, "cols": 4, "cells": [10]},
        ],
    )

    # Command that refuses on every row with non-JSON refusal text.
    refuse_text_script = tmp_path / "refuse_text.py"
    refuse_text_script.write_text(
        "print('I cannot complete this selection.')\n",
        encoding="utf-8",
    )
    out_text = tmp_path / "refuse_text.csv"
    summaries_text = run_leaderboard(
        dataset,
        out_path=out_text,
        model="refuse-text",
        command=f"{sys.executable} {refuse_text_script} --image {{image}}",
    )
    assert summaries_text[0]["score"]["refusals"] == 3
    assert summaries_text[0]["score"]["cells_accuracy"] == 0.0

    # Command that exits with a non-zero status code.
    refuse_exit_script = tmp_path / "refuse_exit.py"
    refuse_exit_script.write_text("import sys\nsys.exit(2)\n", encoding="utf-8")
    out_exit = tmp_path / "refuse_exit.csv"
    summaries_exit = run_leaderboard(
        dataset,
        out_path=out_exit,
        model="refuse-exit",
        command=f"{sys.executable} {refuse_exit_script}",
    )
    assert summaries_exit[0]["score"]["refusals"] == 3

    # Command that refuses explicitly via JSON on some rows and answers on others.
    mixed_script = tmp_path / "mixed_refuse.py"
    mixed_script.write_text(
        "import argparse, json\n"
        "p = argparse.ArgumentParser()\n"
        "p.add_argument('--instruction', required=True)\n"
        "a = p.parse_args()\n"
        "if 'star' in a.instruction:\n"
        "    print(json.dumps({'refused': True}))\n"
        "else:\n"
        "    print(json.dumps({'cells': [0]}))\n",
        encoding="utf-8",
    )
    out_mixed = tmp_path / "mixed.csv"
    summaries_mixed = run_leaderboard(
        dataset,
        out_path=out_mixed,
        model="mixed-model",
        command=f"{sys.executable} {mixed_script} --instruction {{instruction}}",
    )
    assert summaries_mixed[0]["score"]["refusals"] == 1
    assert summaries_mixed[0]["exact_matches"] == 1
    rows = read_results_csv(out_mixed)
    assert len(rows) == 1
    assert rows[0]["refusals"] == 1


def test_parse_model_output_and_build_command(tmp_path: Path) -> None:
    assert parse_model_output('{"cells": [1, 3]}') == {"cells": [1, 3], "refused": False}
    assert parse_model_output("[0, 4]") == {"cells": [0, 4], "refused": False}
    assert parse_model_output('{"cells": []}') == {"cells": [], "refused": False}
    assert parse_model_output('{"refused": true}') == {"refused": True}
    assert parse_model_output('{"cells": null}') == {"refused": True}
    assert parse_model_output('{"cells": ["bad"]}') == {"refused": True}
    assert parse_model_output('{"cells": [true]}') == {"refused": True}
    assert parse_model_output('{"cells": [-1]}') == {"refused": True}
    assert parse_model_output("not json") == {"refused": True}
    assert parse_model_output("") == {"refused": True}

    record = {
        "image_sha256": "a" * 64,
        "image_path": tmp_path / "grid image.png",
        "instruction": "Select all tiles showing a circle",
        "rows": 3,
        "cols": 3,
        "cells": [0, 4],
    }
    argv = build_command(
        "python3 mymodel.py --image {image} --instruction {instruction} --rows {rows} --cols {cols}",
        record,
    )
    assert argv == [
        "python3",
        "mymodel.py",
        "--image",
        str(tmp_path / "grid image.png"),
        "--instruction",
        "Select all tiles showing a circle",
        "--rows",
        "3",
        "--cols",
        "3",
    ]


def test_cli_runs_baselines_and_writes_csv(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    dataset = _write_dataset(
        tmp_path,
        [
            {"instruction": "Select circle tiles", "rows": 3, "cols": 3, "cells": [4]},
            {"instruction": "Select square tiles", "rows": 4, "cols": 4, "cells": [0, 1]},
        ],
    )
    out_csv = tmp_path / "results.csv"

    exit_code = main(
        [
            "--dataset",
            str(dataset),
            "--baselines",
            "random",
            "center",
            "--seed",
            "42",
            "--out",
            str(out_csv),
        ]
    )
    assert exit_code == 0
    captured = capsys.readouterr()
    assert "random" in captured.out
    assert "center" in captured.out

    rows = read_results_csv(out_csv)
    assert [row["model"] for row in rows] == ["random", "center"]
