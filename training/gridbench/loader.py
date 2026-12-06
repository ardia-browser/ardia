"""JSONL loader, schema validator, and relative image path resolver."""

from __future__ import annotations

import hashlib
import json
import re
from functools import lru_cache
from pathlib import Path
from typing import Any

SCHEMA_PATH = Path(__file__).with_name("schema.json")


class ValidationError(ValueError):
    """Raised when a record or score fails schema or grid validation."""


@lru_cache(maxsize=1)
def load_schema() -> dict[str, Any]:
    """Load the bundled schema.json document."""
    with SCHEMA_PATH.open("r", encoding="utf-8") as handle:
        return json.load(handle)


def _matches_json_type(value: Any, expected_type: str) -> bool:
    if expected_type == "object":
        return isinstance(value, dict)
    if expected_type == "array":
        return isinstance(value, list)
    if expected_type == "string":
        return isinstance(value, str)
    if expected_type == "integer":
        return isinstance(value, int) and not isinstance(value, bool)
    if expected_type == "number":
        return isinstance(value, (int, float)) and not isinstance(value, bool)
    if expected_type == "boolean":
        return isinstance(value, bool)
    if expected_type == "null":
        return value is None
    raise ValidationError(f"Unsupported schema type: {expected_type}")


def _validate_value(value: Any, spec: dict[str, Any], path: str) -> None:
    expected_type = spec.get("type")
    if expected_type is not None:
        allowed = (
            expected_type if isinstance(expected_type, list) else [expected_type]
        )
        if not any(_matches_json_type(value, t) for t in allowed):
            raise ValidationError(
                f"{path}: expected type {expected_type}, got {type(value).__name__}"
            )

    if isinstance(value, str):
        min_length = spec.get("minLength")
        if min_length is not None and len(value) < min_length:
            raise ValidationError(
                f"{path}: string length {len(value)} is less than {min_length}"
            )
        pattern = spec.get("pattern")
        if pattern is not None and re.search(pattern, value) is None:
            raise ValidationError(
                f"{path}: value {value!r} does not match pattern {pattern!r}"
            )

    if isinstance(value, (int, float)) and not isinstance(value, bool):
        minimum = spec.get("minimum")
        if minimum is not None and value < minimum:
            raise ValidationError(f"{path}: value {value} is less than {minimum}")
        maximum = spec.get("maximum")
        if maximum is not None and value > maximum:
            raise ValidationError(
                f"{path}: value {value} is greater than {maximum}"
            )

    if isinstance(value, list):
        item_spec = spec.get("items")
        if item_spec is not None:
            for index, item in enumerate(value):
                _validate_value(item, item_spec, f"{path}[{index}]")
        if spec.get("uniqueItems"):
            seen: list[Any] = []
            for item in value:
                if any(
                    item == existing and type(item) is type(existing)
                    for existing in seen
                ):
                    raise ValidationError(f"{path}: duplicate item {item!r}")
                seen.append(item)

    if isinstance(value, dict):
        required = spec.get("required", [])
        for key in required:
            if key not in value:
                raise ValidationError(f"{path}: missing required field {key!r}")

        properties = spec.get("properties", {})
        if spec.get("additionalProperties") is False:
            extras = sorted(set(value) - set(properties))
            if extras:
                raise ValidationError(
                    f"{path}: unexpected field(s): {', '.join(extras)}"
                )

        for key, prop_spec in properties.items():
            if key in value:
                _validate_value(value[key], prop_spec, f"{path}.{key}")


def validate_record(
    record: dict[str, Any],
    schema: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Validate one dataset record against schema.json and grid bounds."""
    active_schema = schema if schema is not None else load_schema()
    record_schema = active_schema["$defs"]["record"]
    _validate_value(record, record_schema, "record")

    total_cells = record["rows"] * record["cols"]
    for idx in record["cells"]:
        if idx >= total_cells:
            raise ValidationError(
                f"record.cells: index {idx} out of range for "
                f"{record['rows']}x{record['cols']} grid"
            )
    return record


def validate_score(
    score: dict[str, Any],
    schema: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Validate one score entry against schema.json."""
    active_schema = schema if schema is not None else load_schema()
    score_schema = active_schema["$defs"]["score"]
    _validate_value(score, score_schema, "score")
    return score


def resolve_image_path(record: dict[str, Any], dataset_dir: str | Path) -> Path:
    """Resolve a record's image path relative to the dataset directory."""
    base_dir = Path(dataset_dir).resolve()
    explicit = record.get("image")
    if explicit is not None:
        rel_path = Path(explicit)
        if rel_path.is_absolute():
            raise ValidationError(
                f"record.image: path must be relative to dataset, got {explicit!r}"
            )
        resolved = (base_dir / rel_path).resolve()
        try:
            resolved.relative_to(base_dir)
        except ValueError as exc:
            raise ValidationError(
                f"record.image: path escapes dataset directory: {explicit!r}"
            ) from exc
        return resolved

    sha = record["image_sha256"]
    candidates = [
        base_dir / "images" / f"{sha}.png",
        base_dir / f"{sha}.png",
    ]
    for candidate in candidates:
        if candidate.is_file():
            return candidate.resolve()
    return candidates[0].resolve()


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(65536), b""):
            digest.update(chunk)
    return digest.hexdigest()


def load_jsonl(
    path: str | Path,
    *,
    require_images: bool = False,
    verify_sha256: bool = False,
) -> list[dict[str, Any]]:
    """Load and validate a GridBench JSONL file and attach resolved image paths."""
    dataset_path = Path(path).resolve()
    dataset_dir = dataset_path.parent
    schema = load_schema()
    records: list[dict[str, Any]] = []

    with dataset_path.open("r", encoding="utf-8") as handle:
        for line_no, raw_line in enumerate(handle, start=1):
            stripped = raw_line.strip()
            if not stripped:
                continue
            try:
                parsed = json.loads(stripped)
            except json.JSONDecodeError as exc:
                raise ValidationError(
                    f"{dataset_path.name}:{line_no}: invalid JSON: {exc}"
                ) from exc

            try:
                validate_record(parsed, schema=schema)
                image_path = resolve_image_path(parsed, dataset_dir)
            except ValidationError as exc:
                raise ValidationError(
                    f"{dataset_path.name}:{line_no}: {exc}"
                ) from exc

            if (require_images or verify_sha256) and not image_path.is_file():
                raise FileNotFoundError(
                    f"{dataset_path.name}:{line_no}: image not found at {image_path}"
                )
            if verify_sha256:
                actual_sha = _sha256_file(image_path)
                if actual_sha != parsed["image_sha256"]:
                    raise ValidationError(
                        f"{dataset_path.name}:{line_no}: image_sha256 mismatch "
                        f"(expected {parsed['image_sha256']}, got {actual_sha})"
                    )

            entry = dict(parsed)
            entry["image_path"] = image_path
            records.append(entry)

    return records
