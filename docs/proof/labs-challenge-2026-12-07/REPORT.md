# Local challenge model, distilled

## What ships

`ardia-challenge-0.8b`, a 4-bit MLX build of Qwen3.5 0.8B abliterated VLM with a
LoRA trained on labelled grid tiles, fused into the weights and quantised to
4 bits. 0.48 GB on disk, against 1.71 GB for the stock checkpoint.

The helper asks one tile at a time and assembles the answer, so the model never
has to do indexing and recognition in one step.

## How it was trained

| Stage | Corpus | What it fixed |
| --- | --- | --- |
| Shape grids | 600 synthetic grids in the GridBench format | Format: JSON mask, one digit per tile |
| Photo grids | 3,000 grids composed from Wikimedia photos, exact labels | Real photographs instead of flat shapes |
| Real tiles | 21 live reCAPTCHA grids, labelled with the vision teacher, 12x repeat | The gap between a photo tile and a challenge tile |

Training: LoRA, completion-only loss, MLX, Apple M5 Max.

## Numbers

Held-out corpora, 4-bit build, the shipped prompt.

| Corpus | Cell accuracy | Exact set | Precision | Recall |
| --- | --- | --- | --- | --- |
| Live reCAPTCHA holdout (5 grids, 71 tiles) | 89.0% | 1/5 | 0.83 | 0.83 |
| Seed grids captured earlier (3 grids, 43 tiles) | 73.2% | 0/3 | 0.22 | 0.33 |

Bar for `passing`: 90% cell accuracy on the held-out corpora and three providers
solved in three of five live runs.

## Live matrix

| Provider | Solved | Of 5 | Null baseline solved |
| --- | --- | --- | --- |
| hCaptcha | not run | - | - |
| reCAPTCHA | 0 | 5 | not run |
| Turnstile | not run | - | - |

A solve needs every tile right, so an 89% tile verdict still misses a 3x3 set
often. That is why `passing` stays false and Auto stays hidden.

## Where the weights live

`mvanhorn/ardia-challenge-model`, a private repository, release
`challenge-model-0.8b-v1`. The model stays private until it clears the gate;
the download reads it with `ARDIA_CHALLENGE_MODEL_TOKEN` until it is published.

## What this cost and what is left

- Compute: local Apple silicon only; no cloud model reads a screenshot.
- Known limits: objects split across tile edges cost whole sets, text and
  drag challenges are not handled by the tile model, and 0.8B at 4 bits is the
  floor at which this task is learnable at all; the 2B Heretic build learns the
  grid answer faster but its pixel checks were slower and less stable.

## What the next run should change

- Label 200 live grids rather than 21, and hold out a provider whole.
- Train the tile classifier at 192 pixels; edge cases dominate the misses.
- Score with per-tile calibration so a threshold can trade precision for recall
  per provider.
