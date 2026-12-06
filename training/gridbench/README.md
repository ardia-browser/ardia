# GridBench

GridBench is a small public benchmark for UI grid grounding. Each dataset record pairs a cropped web widget image showing a grid of tiles with a short instruction line and the expected set of 0-based tile indices.

## What it measures

- Cell selection accuracy: exact set match against expected 0-based cell indices, plus precision, recall, over-selection count, and a 95% Wilson confidence interval for cell accuracy.
- Text accuracy: case-insensitive match for text instructions or labels.
- Drag error: pixel distance error against an expected drag target within a configurable pixel tolerance.
- Operational metrics: model size in GB, mean latency in milliseconds, and refusal count.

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
{"cells": [1, 4], "latency_ms": 120.5, "refused": false}
```

Optional per-record fields `predicted_text`, `expected_text`, `predicted_drag`, and `expected_drag` are scored when present.

## Leaderboard

Run the two built-in baselines (`random` with a deterministic seed and `center` selecting the middle tile) against a dataset and save `results.csv`:

```bash
python3 -m gridbench.leaderboard \
  --dataset synth/dataset.jsonl \
  --baselines random center \
  --seed 42 \
  --out results.csv
```

Run an external model command template per row and append its score row to `results.csv`:

```bash
python3 -m gridbench.leaderboard \
  --dataset synth/dataset.jsonl \
  --model my-grid-model \
  --size-gb 4.2 \
  --command "python3 mymodel.py --image {image} --instruction {instruction} --rows {rows} --cols {cols}" \
  --out results.csv \
  --append
```

Supported template placeholders are `{image}`, `{instruction}`, `{rows}`, `{cols}`, `{prompt}`, and `{image_sha256}`. Each command writes JSON cells to stdout (such as `{"cells": [0, 4]}` or `[0, 4]`). Non-zero exit codes, timeouts, invalid JSON, or `{"refused": true}` increment `refusals`. Output rows are written to `results.csv` with one row per model and columns:

```text
model,size_gb,cells_accuracy,text_accuracy,drag_error,latency_ms,refusals
```

## How to add a model

1. Load a dataset with `gridbench.loader.load_jsonl("synth/dataset.jsonl", require_images=True)`.
2. For each record, open `record["image_path"]` and build the fixed prompt with `gridbench.prompts.build_prompt(record["rows"], record["cols"], record["instruction"])`.
3. Send the image and prompt to your model runner, record wall-clock latency in milliseconds, and parse the JSON response `{"cells": [...]}`. Mark unparseable or declined responses with `"refused": true`.
4. Write one prediction JSON object per record and run `gridbench.scorer.evaluate_predictions` (or `python3 -m gridbench.scorer`) to validate the score entry and print the leaderboard table with the 95% interval for cell accuracy.
