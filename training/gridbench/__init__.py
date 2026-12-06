"""GridBench: a small public benchmark for UI grid grounding."""

from gridbench.loader import (
    SCHEMA_PATH,
    ValidationError,
    load_jsonl,
    load_schema,
    resolve_image_path,
    validate_record,
    validate_score,
)
from gridbench.prompts import PROMPT_TEMPLATE, build_prompt, render_grid_map
from gridbench.scorer import (
    CellScore,
    DragScore,
    cell_accuracy_ci,
    evaluate_predictions,
    format_score_table,
    print_score_table,
    score_cells,
    score_drag,
    score_text,
)

__all__ = [
    "PROMPT_TEMPLATE",
    "SCHEMA_PATH",
    "CellScore",
    "DragScore",
    "ValidationError",
    "build_prompt",
    "cell_accuracy_ci",
    "evaluate_predictions",
    "format_score_table",
    "load_jsonl",
    "load_schema",
    "print_score_table",
    "render_grid_map",
    "resolve_image_path",
    "score_cells",
    "score_drag",
    "score_text",
    "validate_record",
    "validate_score",
]
