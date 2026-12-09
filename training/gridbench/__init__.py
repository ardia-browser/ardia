"""GridBench: a small public benchmark for UI grid grounding."""

from gridbench.answers import (
    ANSWER_KINDS,
    AnswerKind,
    classify_answer,
    parse_cells,
    summarize_answers,
)
from gridbench.leaderboard import (
    COMMAND_PLACEHOLDERS,
    SCORE_FIELDS,
    format_command,
    run_leaderboard,
    write_results_csv,
)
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
from gridbench.variants import (
    VARIANT_NAMES,
    VARIANT_TEMPLATES,
    render_all_variants,
    render_variant,
)

__all__ = [
    "ANSWER_KINDS",
    "COMMAND_PLACEHOLDERS",
    "PROMPT_TEMPLATE",
    "SCHEMA_PATH",
    "SCORE_FIELDS",
    "VARIANT_NAMES",
    "VARIANT_TEMPLATES",
    "AnswerKind",
    "CellScore",
    "DragScore",
    "ValidationError",
    "build_prompt",
    "cell_accuracy_ci",
    "classify_answer",
    "evaluate_predictions",
    "format_command",
    "format_score_table",
    "load_jsonl",
    "load_schema",
    "parse_cells",
    "print_score_table",
    "render_all_variants",
    "render_grid_map",
    "render_variant",
    "resolve_image_path",
    "run_leaderboard",
    "score_cells",
    "score_drag",
    "score_text",
    "summarize_answers",
    "validate_record",
    "validate_score",
    "write_results_csv",
]
