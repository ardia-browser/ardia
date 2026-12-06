"""Unit tests for gridbench.variants."""

from __future__ import annotations

import pytest

from gridbench.variants import (
    VARIANT_NAMES,
    VARIANT_TEMPLATES,
    render_all_variants,
    render_variant,
)

EXPECTED_VARIANTS = (
    "visual_selection",
    "grid_annotation",
    "target_picking",
    "tile_counting",
)


def test_variant_templates_define_four_phrasings_with_placeholders() -> None:
    assert VARIANT_NAMES == EXPECTED_VARIANTS
    assert len(VARIANT_TEMPLATES) == 4
    for name, template in VARIANT_TEMPLATES.items():
        assert "{rows}" in template, f"{name} missing {{rows}}"
        assert "{cols}" in template, f"{name} missing {{cols}}"
        assert "{target}" in template, f"{name} missing {{target}}"


def test_render_variant_and_render_all_variants() -> None:
    rendered = render_all_variants(3, 4, "  Select all tiles showing a star  ")
    assert tuple(rendered.keys()) == EXPECTED_VARIANTS
    assert len(set(rendered.values())) == 4

    for name, prompt in rendered.items():
        assert prompt == render_variant(name, 3, 4, "Select all tiles showing a star")
        assert "3" in prompt
        assert "4" in prompt
        assert "Select all tiles showing a star" in prompt
        assert '{"cells": [...]}' in prompt
        assert "{rows}" not in prompt
        assert "{cols}" not in prompt
        assert "{target}" not in prompt


def test_render_variant_validation() -> None:
    with pytest.raises(ValueError, match="unknown variant"):
        render_variant("missing_variant", 3, 3, "circle")

    for bad_rows, bad_cols in [(0, 3), (-1, 3), (3, 0), (True, 3), (3, False)]:
        with pytest.raises(ValueError):
            render_variant("visual_selection", bad_rows, bad_cols, "circle")
        with pytest.raises(ValueError):
            render_all_variants(bad_rows, bad_cols, "circle")

    with pytest.raises(ValueError):
        render_variant("tile_counting", 3, 3, "   ")
    with pytest.raises(TypeError):
        render_all_variants(3, 3, 123)  # type: ignore[arg-type]
