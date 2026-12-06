"""Fixed prompt template and grid map helper for GridBench."""

from __future__ import annotations

from collections.abc import Iterable

PROMPT_TEMPLATE = (
    "This is a web UI widget with {rows} rows and {cols} columns, "
    "numbered left to right, top to bottom from 0. "
    "Select the cells that show: {target}. "
    'Answer with JSON only: {{"cells": [...]}}'
)


def build_prompt(rows: int, cols: int, target: str) -> str:
    """Render the fixed GridBench prompt for a grid size and target text."""
    if isinstance(rows, bool) or not isinstance(rows, int) or rows < 1:
        raise ValueError("rows must be a positive integer")
    if isinstance(cols, bool) or not isinstance(cols, int) or cols < 1:
        raise ValueError("cols must be a positive integer")
    cleaned_target = target.strip()
    if not cleaned_target:
        raise ValueError("target must be a non-empty string")
    return PROMPT_TEMPLATE.format(rows=rows, cols=cols, target=cleaned_target)


def render_grid_map(
    rows: int,
    cols: int,
    selected: Iterable[int] | None = None,
) -> str:
    """Render a numbered ASCII grid map of 0-based tile indices.

    When ``selected`` is provided, selected cells are marked with ``*``.
    """
    if isinstance(rows, bool) or not isinstance(rows, int) or rows < 1:
        raise ValueError("rows must be a positive integer")
    if isinstance(cols, bool) or not isinstance(cols, int) or cols < 1:
        raise ValueError("cols must be a positive integer")

    total = rows * cols
    selected_set: set[int] = set()
    if selected is not None:
        for idx in selected:
            if isinstance(idx, bool) or not isinstance(idx, int):
                raise TypeError(f"cell index must be an integer, got {idx!r}")
            if idx < 0 or idx >= total:
                raise ValueError(
                    f"cell index {idx} out of range for {rows}x{cols} grid"
                )
            selected_set.add(idx)

    index_width = max(2, len(str(total - 1)))
    cell_width = index_width + (1 if selected is not None else 0)
    border = "+" + "+".join("-" * (cell_width + 2) for _ in range(cols)) + "+"

    lines = [border]
    for r in range(rows):
        row_cells: list[str] = []
        for c in range(cols):
            idx = r * cols + c
            if selected is not None:
                marker = "*" if idx in selected_set else " "
                label = f"{idx:>{index_width}}{marker}"
            else:
                label = f"{idx:>{cell_width}}"
            row_cells.append(f" {label} ")
        lines.append("|" + "|".join(row_cells) + "|")
        lines.append(border)
    return "\n".join(lines)
