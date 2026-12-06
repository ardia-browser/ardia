"""Answer classification and JSON cell extraction for GridBench."""

from __future__ import annotations

import json
from collections.abc import Iterable
from typing import Literal

AnswerKind = Literal["json", "prose", "empty"]

ANSWER_KINDS: tuple[AnswerKind, ...] = ("json", "prose", "empty")


def _load_cells_object(answer: str) -> dict[str, object] | None:
    stripped = answer.strip()
    if not stripped:
        return None
    try:
        parsed = json.loads(stripped)
    except json.JSONDecodeError:
        return None
    if isinstance(parsed, dict) and isinstance(parsed.get("cells"), list):
        return parsed
    return None


def classify_answer(answer: str | None) -> AnswerKind:
    """Classify a model answer string as 'json', 'prose', or 'empty'.

    - 'empty': None, empty string, or whitespace-only text.
    - 'json': parses as a JSON object containing a 'cells' list.
    - 'prose': any other non-empty text.
    """
    if answer is None:
        return "empty"
    if not isinstance(answer, str):
        raise TypeError(f"answer must be a string or None, got {type(answer).__name__}")
    if not answer.strip():
        return "empty"
    if _load_cells_object(answer) is not None:
        return "json"
    return "prose"


def parse_cells(answer: str | None) -> list[int] | None:
    """Extract a list of non-negative integer cell indices from a JSON answer.

    Returns None when the answer is empty, is not a JSON object with a 'cells'
    list, or contains non-integer or negative items in 'cells'.
    """
    if answer is None:
        return None
    if not isinstance(answer, str):
        raise TypeError(f"answer must be a string or None, got {type(answer).__name__}")
    obj = _load_cells_object(answer)
    if obj is None:
        return None
    raw_cells = obj["cells"]
    assert isinstance(raw_cells, list)
    cells: list[int] = []
    for item in raw_cells:
        if isinstance(item, bool) or not isinstance(item, int) or item < 0:
            return None
        cells.append(item)
    return cells


def summarize_answers(answers: Iterable[str | None]) -> dict[AnswerKind, int]:
    """Count how many answers fall into each classification bucket."""
    counts: dict[AnswerKind, int] = {"json": 0, "prose": 0, "empty": 0}
    for answer in answers:
        counts[classify_answer(answer)] += 1
    return counts
