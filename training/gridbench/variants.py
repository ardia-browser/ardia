"""Prompt phrasing variants for the GridBench tile selection question."""

from __future__ import annotations

VARIANT_TEMPLATES: dict[str, str] = {
    "visual_selection": (
        "This web UI widget shows a {rows} by {cols} grid of tiles indexed from 0 "
        "left to right, top to bottom. Visually select every cell that matches: "
        '{target}. Answer with JSON only: {{"cells": [...]}}'
    ),
    "grid_annotation": (
        "Annotate this {rows}x{cols} UI grid widget with cells numbered from 0 "
        "left to right, top to bottom. Record the cell indices for the instruction: "
        '{target}. Respond with JSON only: {{"cells": [...]}}'
    ),
    "target_picking": (
        "Inspect a UI widget with {rows} rows and {cols} columns of tiles, "
        "numbered from 0 left to right, top to bottom. Pick every target cell "
        'matching: {target}. Output JSON only: {{"cells": [...]}}'
    ),
    "tile_counting": (
        "Count through the tiles in this {rows}x{cols} UI widget grid, indexed "
        "from 0 left to right, top to bottom, and list every cell index matching: "
        '{target}. Return JSON only: {{"cells": [...]}}'
    ),
}

VARIANT_NAMES: tuple[str, ...] = tuple(VARIANT_TEMPLATES)


def _validate_inputs(rows: int, cols: int, target: str) -> str:
    if isinstance(rows, bool) or not isinstance(rows, int) or rows < 1:
        raise ValueError("rows must be a positive integer")
    if isinstance(cols, bool) or not isinstance(cols, int) or cols < 1:
        raise ValueError("cols must be a positive integer")
    if not isinstance(target, str):
        raise TypeError(f"target must be a string, got {type(target).__name__}")
    cleaned = target.strip()
    if not cleaned:
        raise ValueError("target must be a non-empty string")
    return cleaned


def render_variant(name: str, rows: int, cols: int, target: str) -> str:
    """Render one named prompt variant for a grid size and target text."""
    if name not in VARIANT_TEMPLATES:
        available = ", ".join(VARIANT_NAMES)
        raise ValueError(f"unknown variant {name!r}; expected one of: {available}")
    cleaned = _validate_inputs(rows, cols, target)
    return VARIANT_TEMPLATES[name].format(rows=rows, cols=cols, target=cleaned)


def render_all_variants(rows: int, cols: int, target: str) -> dict[str, str]:
    """Render all four prompt variants for a grid size and target text."""
    cleaned = _validate_inputs(rows, cols, target)
    return {
        name: template.format(rows=rows, cols=cols, target=cleaned)
        for name, template in VARIANT_TEMPLATES.items()
    }
