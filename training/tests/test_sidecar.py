"""The helper's answer parser, checked against the shapes models really send."""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts" / "local-challenge"))

from sidecar import mask_prompt, parse  # noqa: E402


def test_a_mask_becomes_cells():
    assert parse('{"mask": "0101"}', 4) == [1, 3]


def test_a_mask_of_the_wrong_length_is_ignored():
    assert parse('{"mask": "0101"}', 9) is None


def test_the_old_cells_answer_still_parses():
    assert parse('{"cells": [0, 4]}') == [0, 4]


def test_prose_around_the_json_is_tolerated():
    assert parse('Sure.\n{"mask": "100"}\nDone.', 3) == [0]


def test_nothing_parses_to_none():
    assert parse("all of them", 4) is None


def test_the_prompt_names_the_row_and_column_count():
    prompt = mask_prompt(4, 4, "crosswalks")
    assert "4x4 CAPTCHA grid" in prompt
    assert "12 13 14 15" in prompt
    assert '"mask": "' + "0" * 16 + '"' in prompt
