"""Unit tests for gridbench.answers."""

from __future__ import annotations

import pytest

from gridbench.answers import (
    ANSWER_KINDS,
    classify_answer,
    parse_cells,
    summarize_answers,
)


@pytest.mark.parametrize(
    "raw",
    [
        '{"cells": [0, 4, 8]}',
        '  {"cells": []} \n',
        '{"cells": [2], "note": "grid tile"}',
    ],
)
def test_classify_answer_json(raw: str) -> None:
    assert classify_answer(raw) == "json"


@pytest.mark.parametrize(
    "raw",
    [
        "Select tile 0 and tile 4.",
        "I cannot read this widget.",
        "[0, 1, 2]",
        '{"tiles": [0, 1]}',
        '{"cells": "0, 1"}',
        '{"cells": null}',
        '{"cells": 3}',
        "123",
        '"just a string"',
        "null",
        '{"cells": [0, 1]',
        'Result: {"cells": [0, 1]}',
    ],
)
def test_classify_answer_prose(raw: str) -> None:
    assert classify_answer(raw) == "prose"


@pytest.mark.parametrize("raw", [None, "", " ", "\n\t  \r\n"])
def test_classify_answer_empty(raw: str | None) -> None:
    assert classify_answer(raw) == "empty"


def test_classify_answer_rejects_non_string() -> None:
    with pytest.raises(TypeError):
        classify_answer(42)  # type: ignore[arg-type]


def test_parse_cells_valid_and_invalid() -> None:
    assert parse_cells('{"cells": [0, 3, 7]}') == [0, 3, 7]
    assert parse_cells('  {"cells": []}  ') == []
    assert parse_cells('{"cells": [1], "extra": true}') == [1]

    assert parse_cells(None) is None
    assert parse_cells("") is None
    assert parse_cells("tile 1 and 2") is None
    assert parse_cells("[0, 1]") is None
    assert parse_cells('{"cells": ["0"]}') is None
    assert parse_cells('{"cells": [true]}') is None
    assert parse_cells('{"cells": [1.5]}') is None
    assert parse_cells('{"cells": [-1]}') is None

    with pytest.raises(TypeError):
        parse_cells(["0"])  # type: ignore[arg-type]


def test_summarize_answers() -> None:
    counts = summarize_answers(
        [
            '{"cells": [0]}',
            '{"cells": []}',
            "Unable to select tiles.",
            '{"other": [1]}',
            "",
            "   ",
            None,
        ]
    )
    assert tuple(counts) == ANSWER_KINDS
    assert counts == {"json": 2, "prose": 2, "empty": 3}
