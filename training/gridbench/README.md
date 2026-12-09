# GridBench

GridBench is a small public benchmark for UI grid grounding. Each dataset record pairs a cropped web widget image showing a grid of tiles with a short instruction line and the expected set of 0-based tile indices.

## What it measures

- Cell selection accuracy: exact set match against expected 0-based cell indices, plus precision, recall, over-selection count, and a 95% Wilson confidence interval for cell accuracy.
- Text accuracy: case-insensitive match for text instructions or labels.
- Drag error: pixel distance error against an expected drag target within a configurable pixel tolerance.
- Operational metrics: model size in GB, mean latency in milliseconds, and declined count.

All records and score rows validate against [schema.json](schema.json). Every evaluation uses the fixed prompt template in [prompts.py](prompts.py):

```text
This is a web UI widget with R rows and C columns, numbered left to right, top to bottom from 0. Select the cells that show: TARGET. Answer with JSON only: {"cells": [...]}
```

## How to run

Run the test suite:

```bash
python3 -m pytest gridbench/tests -q
```

Generate the deterministic synthetic dataset (48 records across 3x3 and 4x4 grids with circle, triangle, star, and square tiles):

```bash
python3 -m gridbench.synth --out synth
```

Score a predictions JSONL file against a dataset:

```bash
python3 -m gridbench.scorer \
  --dataset synth/dataset.jsonl \
  --predictions predictions.jsonl \
  --model example-model \
  --size-gb 4.2 \
  --drag-tolerance 5.0
```

Each line in `predictions.jsonl` is a JSON object aligned with the dataset order, for example:

```json
{"cells": [1, 4], "latency_ms": 120.5, "declined": false}
```

Optional per-record fields `predicted_text`, `expected_text`, `predicted_drag`, and `expected_drag` are scored when present.

## How to add a model

1. Load a dataset with `gridbench.loader.load_jsonl("synth/dataset.jsonl", require_images=True)`.
2. For each record, open `record["image_path"]` and build the fixed prompt with `gridbench.prompts.build_prompt(record["rows"], record["cols"], record["instruction"])`.
3. Send the image and prompt to your model runner, record wall-clock latency in milliseconds, and parse the JSON response `{"cells": [...]}`. Mark unparseable or declined responses with `"declined": true`.
4. Write one prediction JSON object per record and run `gridbench.scorer.evaluate_predictions` (or `python3 -m gridbench.scorer`) to validate the score entry and print the leaderboard table with the 95% interval for cell accuracy.

## Answer classification (`answers.py`)

Use [answers.py](answers.py) to classify raw model answer strings before scoring:

- `"json"`: text parses to a JSON object with a `"cells"` list.
- `"prose"`: any other non-empty text (including plain text explanations or JSON without a `"cells"` list).
- `"empty"`: `None`, empty string, or whitespace-only text.

```python
from gridbench.answers import classify_answer, parse_cells, summarize_answers

classify_answer('{"cells": [0, 4]}')   # "json"
classify_answer("Tile 0 and tile 4")   # "prose"
classify_answer("   ")                 # "empty"
parse_cells('{"cells": [0, 4]}')       # [0, 4]
summarize_answers(['{"cells": [1]}', "cannot tell", ""])
```

## Prompt variants (`variants.py`)

Use [variants.py](variants.py) to compare model behavior across four phrasings of the same UI grid tile question (`visual_selection`, `grid_annotation`, `target_picking`, and `tile_counting`). Each template takes `{rows}`, `{cols}`, and `{target}` and asks for JSON `{"cells": [...]}` output.

```python
from gridbench.variants import VARIANT_NAMES, render_all_variants, render_variant

prompt = render_variant("grid_annotation", 3, 3, "Select all tiles showing a circle")
all_prompts = render_all_variants(3, 3, "Select all tiles showing a circle")
```

## Leaderboard runner (`leaderboard.py`)

Use [leaderboard.py](leaderboard.py) to run an external model command over a dataset JSONL, parse JSON cell lists from stdout, score outputs with `gridbench.scorer`, count declined answers (prose, empty, invalid cell lists, non-zero exit status, or timeout), and write `results.csv` with the schema score fields (`model`, `size_gb`, `cells_accuracy`, `text_accuracy`, `drag_error`, `latency_ms`, `declined`).

The command template supports `{image}`, `{instruction}`, `{rows}`, and `{cols}` placeholders:

```bash
python3 -m gridbench.leaderboard \
  --dataset synth/dataset.jsonl \
  --command 'python3 my_runner.py --image {image} --instruction {instruction} --rows {rows} --cols {cols}' \
  --model example-model \
  --size-gb 4.2 \
  --out results.csv
```

Pass `--append` to append additional model rows to an existing `results.csv`, or call `gridbench.leaderboard.run_leaderboard` directly from Python.
