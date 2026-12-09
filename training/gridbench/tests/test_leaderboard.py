"""Unit tests for gridbench.leaderboard."""

from __future__ import annotations

import csv
import hashlib
import json
import sys
from pathlib import Path

import pytest

from gridbench.leaderboard import (
    SCORE_FIELDS,
    format_command,
    main,
    run_leaderboard,
    write_results_csv,
)


def _write_dataset(tmp_path: Path, specs: list[tuple[str, int, int, list[int]]]) -> Path:
    images_dir = tmp_path / "images"
    images_dir.mkdir(exist_ok=True)
    dataset_path = tmp_path / "dataset.jsonl"

    lines: list[str] = []
    for idx, (instruction, rows, cols, cells) in enumerate(specs):
        img_bytes = f"fake-widget-grid-{idx}".encode("utf-8")
        sha = hashlib.sha256(img_bytes).hexdigest()
        (images_dir / f"{sha}.png").write_bytes(img_bytes)
        record = {
            "image_sha256": sha,
            "instruction": instruction,
            "rows": rows,
            "cols": cols,
            "cells": cells,
            "worker": "test-worker",
            "confidence": 1.0,
        }
        lines.append(json.dumps(record))

    dataset_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return dataset_path


def test_format_command_preserves_spaces_and_json_braces() -> None:
    argv = format_command(
        'python3 runner.py --image "{image}" --instruction {instruction} --grid={rows}x{cols}',
        image=Path("/tmp/my widgets/grid 0.png"),
        instruction="Select all tiles showing a circle",
        rows=3,
        cols=4,
    )
    assert argv == [
        "python3",
        "runner.py",
        "--image",
        "/tmp/my widgets/grid 0.png",
        "--instruction",
        "Select all tiles showing a circle",
        "--grid=3x4",
    ]

    inline = format_command(
        """python3 -c 'import json; print(json.dumps({"cells": [0]}))' {image} {rows} {cols}""",
        image="a.png",
        instruction="circle",
        rows=3,
        cols=3,
    )
    assert inline[2] == 'import json; print(json.dumps({"cells": [0]}))'
    assert inline[3:] == ["a.png", "3", "3"]

    with pytest.raises(ValueError):
        format_command("   ", image="a.png", instruction="circle", rows=3, cols=3)


def test_run_leaderboard_scores_and_counts_declined(tmp_path: Path) -> None:
    dataset_path = _write_dataset(
        tmp_path,
        [
            ("Select all tiles showing a circle", 3, 3, [0, 4]),
            ("Select all tiles showing a star", 3, 3, [1, 2]),
            ("Select all tiles showing a square", 4, 4, [5, 10]),
            ("Select all tiles showing a triangle", 4, 4, [0, 15]),
            ("Select all tiles showing a diamond", 3, 3, [3]),
            ("Select all tiles showing a cross", 3, 3, [6]),
        ],
    )

    log_path = tmp_path / "invocations.jsonl"
    runner_script = tmp_path / "fake_runner.py"
    runner_script.write_text(
        "\n".join(
            [
                "import json, sys",
                "from pathlib import Path",
                "image, instruction, rows, cols, log_file = sys.argv[1:6]",
                "with Path(log_file).open('a', encoding='utf-8') as f:",
                "    f.write(json.dumps({'image': image, 'instruction': instruction, 'rows': rows, 'cols': cols}) + '\\n')",
                "if 'circle' in instruction:",
                "    print(json.dumps({'cells': [0, 4]}))",
                "elif 'star' in instruction:",
                "    print(json.dumps({'cells': [1, 8]}))",
                "elif 'square' in instruction:",
                "    print('I cannot identify these grid tiles.')",
                "elif 'triangle' in instruction:",
                "    print('   ')",
                "elif 'diamond' in instruction:",
                "    print(json.dumps({'cells': ['bad']}))",
                "elif 'cross' in instruction:",
                "    print(json.dumps({'cells': [6]}))",
                "    sys.exit(2)",
            ]
        )
        + "\n",
        encoding="utf-8",
    )

    out_csv = tmp_path / "out" / "results.csv"
    command = (
        f"{sys.executable} {runner_script} "
        f"{{image}} {{instruction}} {{rows}} {{cols}} {log_path}"
    )

    summary = run_leaderboard(
        dataset_path,
        command,
        out_csv,
        model="demo-model",
        size_gb=3.5,
        require_images=True,
    )

    # Verify all 6 records were passed with resolved image paths and exact metadata.
    invocations = [
        json.loads(line)
        for line in log_path.read_text(encoding="utf-8").splitlines()
    ]
    assert len(invocations) == 6
    assert invocations[0]["instruction"] == "Select all tiles showing a circle"
    assert invocations[0]["rows"] == "3"
    assert invocations[0]["cols"] == "3"
    assert Path(invocations[0]["image"]).is_file()
    assert invocations[2]["rows"] == "4"
    assert invocations[2]["cols"] == "4"

    # 1 exact match (circle), 1 wrong JSON (star), 4 declined (prose, empty, bad cells, exit 2).
    assert summary["total"] == 6
    assert summary["exact_matches"] == 1
    assert summary["score"]["model"] == "demo-model"
    assert summary["score"]["size_gb"] == pytest.approx(3.5)
    assert summary["score"]["cells_accuracy"] == pytest.approx(1 / 6, abs=1e-5)
    assert summary["score"]["declined"] == 4
    assert summary["answer_counts"] == {"json": 4, "prose": 1, "empty": 1}

    assert out_csv.is_file()
    with out_csv.open("r", encoding="utf-8", newline="") as handle:
        reader = csv.DictReader(handle)
        assert tuple(reader.fieldnames or ()) == SCORE_FIELDS
        rows = list(reader)

    assert len(rows) == 1
    row = rows[0]
    assert row["model"] == "demo-model"
    assert float(row["size_gb"]) == pytest.approx(3.5)
    assert float(row["cells_accuracy"]) == pytest.approx(1 / 6, abs=1e-5)
    assert int(row["declined"]) == 4


def test_run_leaderboard_timeout_and_append(tmp_path: Path) -> None:
    dataset_path = _write_dataset(
        tmp_path,
        [("Select all tiles showing a circle", 3, 3, [0])],
    )

    slow_script = tmp_path / "slow.py"
    slow_script.write_text("import time; time.sleep(2)\n", encoding="utf-8")

    fast_script = tmp_path / "fast.py"
    fast_script.write_text("import json; print(json.dumps({'cells': [0]}))\n", encoding="utf-8")

    out_csv = tmp_path / "results.csv"
    slow_summary = run_leaderboard(
        dataset_path,
        f"{sys.executable} {slow_script} {{image}} {{instruction}} {{rows}} {{cols}}",
        out_csv,
        model="slow-model",
        timeout_s=0.1,
    )
    assert slow_summary["score"]["declined"] == 1
    assert slow_summary["predictions"][0]["timed_out"] is True

    fast_summary = run_leaderboard(
        dataset_path,
        f"{sys.executable} {fast_script} {{image}} {{instruction}} {{rows}} {{cols}}",
        out_csv,
        model="fast-model",
        append=True,
    )
    assert fast_summary["score"]["declined"] == 0
    assert fast_summary["score"]["cells_accuracy"] == pytest.approx(1.0)

    with out_csv.open("r", encoding="utf-8", newline="") as handle:
        rows = list(csv.DictReader(handle))
    assert [r["model"] for r in rows] == ["slow-model", "fast-model"]
    assert [int(r["declined"]) for r in rows] == [1, 0]


def test_leaderboard_cli_and_write_results_csv(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    dataset_path = _write_dataset(
        tmp_path,
        [("Select all tiles showing a circle", 3, 3, [2, 5])],
    )
    out_csv = tmp_path / "cli_results.csv"
    command = (
        f"""{sys.executable} -c 'import json; print(json.dumps({{"cells": [2, 5]}}))' """
        "{image} {instruction} {rows} {cols}"
    )

    exit_code = main(
        [
            "--dataset",
            str(dataset_path),
            "--command",
            command,
            "--out",
            str(out_csv),
            "--model",
            "cli-model",
            "--size-gb",
            "1.25",
        ]
    )
    assert exit_code == 0
    captured = capsys.readouterr().out
    assert "cli-model" in captured
    assert "Declined: 0/1" in captured

    with out_csv.open("r", encoding="utf-8", newline="") as handle:
        rows = list(csv.DictReader(handle))
    assert len(rows) == 1
    assert rows[0]["model"] == "cli-model"
    assert float(rows[0]["cells_accuracy"]) == pytest.approx(1.0)

    with pytest.raises(ValueError):
        run_leaderboard(dataset_path, command, out_csv, timeout_s=0)

    # write_results_csv rejects invalid score entries.
    with pytest.raises(ValueError):
        write_results_csv([{"model": "bad"}], tmp_path / "bad.csv")
