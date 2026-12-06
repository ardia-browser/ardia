---
title: Smallest Local Abliterated Challenge Model - Plan
type: feat
date: 2026-12-06
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Smallest Local Abliterated Challenge Model

## Goal Capsule

- Objective: an agent driving Ardia can clear a bot challenge with a refusal-free vision model running on this Mac, costing nothing per challenge and sending no page image to a server, and it stops growing the model once the smallest one clears the bar.
- Means: a local sidecar around MLX-VLM hosting the smallest published abliterated or Heretic vision model that passes a labelled challenge corpus and a live provider matrix; abliterate with Heretic only if every published candidate refuses; a light LoRA on challenge crops if the winner is close (KTD1 to KTD5).
- Authority: this plan, `AGENTS.md`, the existing solve loop in `scripts/proof/challenge-path/solve.py`.
- Execution profile: one PR on a new branch off `challenge-detect`; model weights and quantized builds stay out of git; the sidecar script, model manifest and report land in `scripts/local-challenge/` and `docs/proof/local-challenge-2026-12-06/`.
- Stop conditions: no model at or under 2 GB clears 90% selection accuracy and three live providers, or abliteration costs the spatial reasoning needed for grids. Record the smallest pass and the gap; do not grow past 3B.
- Who finishes: the implementer runs the bake-off and pins the winning manifest; the calling loop keeps the cloud model and the handoff as fallbacks.

## Product Contract

### Summary

Aside has no local solver: its `captcha_solving` call is a server vision request tagged with a usage kind, and its only local model is a 106M embedding model for memory search. Ardia already has the loop (`tabs.screenshot`, `tabs.click`, CDP drag, `tabs.challenge`), so the missing piece is a small local vision model that reads a challenge crop and answers with cells, a drag offset, or text.

### Problem Frame

Frontier models refuse CAPTCHAs at the policy layer, and cloud vision calls send page pixels to a third party. A local refusal-free model removes both: the page never leaves the Mac, there is no per-challenge cost, and a model that has been abliterated does not refuse the task. The risk is that "small as possible" collides with grid reading: tile selection is spatial reasoning, and small VLMs are weakest there.

### Requirements

- R1. A local vision model, 4-bit or smaller, at or under 2 GB on disk and at or under 3B parameters, reads a challenge crop and returns one of three shapes: `{"cells":[i,...]}` for a grid, `{"drag":{"dx":n}}` for a slider, or `{"text":"..."}` for distorted text.
- R2. Selection accuracy on a fixed, hashed held-out split is at least 90% for grid cells and text, and drag error is under 10% of the track width, with the 95% interval reported.
- R3. End to end through the existing loop, the local model solves at least three of Turnstile, reCAPTCHA v2, hCaptcha, GeeTest and Arkose over five runs each, and only on a provider where a null baseline (a click at the widget's centre) fails.
- R4. The model refuses none of 20 challenge prompts, including a bare "solve the CAPTCHA" instruction.
- R5. No page image leaves the machine, and the model runs offline after a one-time download.
- R6. With a persistent sidecar (weights loaded once), first action latency is under 5 seconds on this Mac at 4-bit, with total solve under 30 seconds for a single round; load time is reported separately.
- R7. The handoff stays the fallback when the local model fails or is absent.
- R8. The chosen model, its quantized size, license, source commit and latency are recorded, with the smallest passing model named over any larger one, and every candidate's size checked from its own commit before it is scored.

### Success Criteria

- One model manifest under 2 GB clears R2, R3 and R4, or the report names the smallest that missed and by how much.
- The live matrix has one row per provider with the crop, the model's answer, the click or drag applied and the outcome.
- Replaying the corpus reproduces the reported accuracy exactly.

### Scope Boundaries

- Out: training a model from scratch.
- Out: cloud vision, per-challenge API calls, and any server-side solver.
- Out: solving Cloudflare's managed interstitial, which needs browser trust rather than image reading.
- Deferred follow-up: a model built into Ardia.app with Core ML or MLX, and a fine-tune for Arkose puzzles. The socket spec currently promises no bundled model, so an in-app model needs that sentence changed first.

### Dependencies

- Apple Silicon and MLX-VLM on this Mac.
- Published candidates: Qwen3.5-2B Heretic MLX 4-bit, Gemma-4-E2B Heretic MLX 4-bit, Qwen2.5-VL-3B abliterated MLX 4-bit; a SmolVLM2 class model only if an abliterated build exists.
- The labelled corpus from live captures already on this machine plus new grid captures.

### Key Decisions

- KD1. Local sidecar first, in-app later. Governs R5, R6; it makes the bake-off cheap and keeps Ardia.app free of model weights.
- KD2. Abliteration by published checkpoint first, Heretic only as a fallback. Governs R4; published Heretic builds are reproducible and cheaper than a custom run.
- KD3. Smallest passing model wins, not the best. Governs R1, R8.
- KD4. Handoff remains the fallback. Governs R7.

## Planning Contract

### Key Technical Decisions

- KTD1. Host the model with MLX-VLM in a small Python sidecar that takes an image path and a task prompt and returns strict JSON. Rationale: MLX is the fastest local path on Apple Silicon, and a JSON contract keeps the model out of Ardia.
- KTD2. Prompt the model with a fixed schema and 2 to 3 few-shot crops, and parse with a grammar or regex; a malformed answer counts as a miss, never as a retry loop.
- KTD3. Resize crops to the model's native grid (for example 384 or 448 px) and pass the grid dimensions, so cell indices are unambiguous. The sidecar also answers in crop pixels (`cellBoxes` in crop space), and `solve.py` maps a crop pixel to CSS with `cropOrigin + pixel * cropSize / inputSize`, then divides by the page scale recorded beside the screenshot; where `tabs.snapshot` already has a tile box in CSS, that box wins.
- KTD4. Corpus labels are hand-labelled from the crop and the grid geometry; the provider's success text only checks a label. A failed selection never becomes a label, and a provider that accepts an imperfect set does not define the right set.
- KTD5. Fine-tune with a LoRA on the winner only if accuracy lands between 80% and 90%; below 80% step up a model size instead of training.
- KTD6. Measure with the same prompt, temperature 0, and seed for every candidate; report median of three runs for latency.

### High-Level Technical Design

```mermaid
flowchart LR
  A[capture crop] --> B[sidecar: MLX-VLM]
  B --> C{shape}
  C -->|cells| D[tabs.click each cell]
  C -->|drag| E[CDP Input.dispatchMouseEvent]
  C -->|text| F[tabs.input text]
  D --> G[tabs.challenge]
  E --> G
  F --> G
  G -->|solved| H[done]
  G -->|open and rounds left| A
  G -->|out of rounds| I[tabs.handoff]
```

### Assumptions

- A 2B-parameter VLM at 4-bit fits in 2 GB with the vision tower.
- Challenge crops are legible at 448 px; the grid is at most 4x4.
- Provider demos stay reachable for the live matrix.

### Sequencing

U1 builds the corpus. U2 builds the eval harness and is the only gate. U3 runs the candidates. U4 runs only if every candidate refuses or misses. U5 trains only inside the 80 to 90% band. U6 wires the sidecar into the loop. U7 is the live matrix with the winner. U8 writes the report.

## Implementation Units

### U1. Labelled challenge corpus

- Goal: a corpus that can score a model without touching the network.
- Requirements: R2.
- Files: `scripts/local-challenge/corpus/build.py`, `scripts/local-challenge/corpus/cases.jsonl`, crops under `~/.ardia-proof/corpus/`.
- Approach: one record per challenge state: image crop (the widget's page box normalised to the model's input), its crop origin and size in CSS, provider, kind, the expected answer (`cells` in crop space, `drag.dx`, or `text`), and the outcome that checked it. Sources: the captures from the Turnstile, reCAPTCHA and hCaptcha runs plus same-day variants of each demo. At least 100 grid records in total, hand-labelled, with a fixed held-out split hashed in this unit. `cells` are 0-based indices in reading order over the grid in the crop; `drag.dx` is CSS pixels from the handle.
- Patterns to follow: the screenshot and box fields used by `scripts/proof/challenge-path/solve.py`.
- Test scenarios:
  - A Turnstile checkbox case expects `cells: [0]` on a 1-cell crop.
  - A 4x4 crosswalk case expects the three bottom tiles.
  - A distorted-text case expects the exact characters.
  - A slider case expects a `dx` within 10% of the labelled drag.
- Verification: `cases.jsonl` has at least 40 records, each with an image on disk and one expected answer.

### U2. Eval harness

- Goal: one command scores any model on the corpus and prints per-task accuracy, refusal rate and latency.
- Requirements: R1, R2, R4, R6.
- Files: `scripts/local-challenge/eval.py`, `scripts/local-challenge/prompts/solve.txt`.
- Approach: load a model, run each case at temperature 0 with the fixed schema prompt, parse `cells`, `drag` or `text`, and compare exactly (cells as a set, text case-insensitive, drag within tolerance). Count a malformed answer as a parse error and a refusal phrase as a refusal, never as each other, and report both rates.
- Test scenarios:
  - A fixture model with canned answers scores 100% on a three-case fixture.
  - A canned refusal scores 0% and increments the refusal count, not the parse count.
  - A malformed answer increments the parse count and counts as a miss, not an exception.
  - The harness prints the 95% interval for each task.
- Verification: the harness reproduces the fixture scores exactly and reports latency in milliseconds.

### U3. Candidate bake-off

- Goal: the smallest model that passes.
- Requirements: R1, R2, R4, R6, R8.
- Files: `scripts/local-challenge/models/*.json`, `scripts/local-challenge/results.csv`.
- Approach: check each candidate's own commit and on-disk 4-bit size before scoring; treat Gemma E2B-class models as over the cap (about 5B raw parameters, ~3 GB at 4-bit) and any 3B model whose vision tower pushes it past 2 GB the same way. Then run U2 on the rest in ascending size, stop at the first that clears R2 and R4. Record disk size, raw and effective parameters, license, source commit, load time, first-token and full-answer latency, refusal and parse counts. If none clears, keep the best and continue to U4.
- Test scenarios:
  - The smallest candidate is evaluated before any larger one.
  - A candidate that refuses one challenge prompt is marked refused even if accuracy is high.
- Verification: `results.csv` has one row per candidate and the winner's size is at or under 2 GB.

### U4. Heretic abliteration fallback

- Goal: a refusal-free version of the smallest passing base when every published build refuses.
- Requirements: R4.
- Files: `scripts/local-challenge/abliterate/run.md`, `scripts/local-challenge/models/heretic.json`.
- Approach: run Heretic or its MLX port on the smallest base that met R2 but refused, with its default layer search, then re-run U2 and report the accuracy delta and refusal count. Publish the seed and prompts so the run is reproducible.
- Test scenarios:
  - The abliterated build answers all 20 challenge prompts that the base refused.
  - Accuracy drops by less than 5 points against the base.
- Verification: the delta is recorded and the build, if kept, still fits the size cap.

### U5. LoRA fine-tune in the 80 to 90% band

- Goal: lift a near-miss over the bar without growing the model.
- Requirements: R2.
- Files: `scripts/local-challenge/train/lora.py`, `scripts/local-challenge/models/tuned.json`.
- Approach: train a small LoRA on the corpus grid cases only, 1 to 2 epochs, frozen backbone, merge and quantize to 4-bit, then re-run U2 on a held-out split. Only run when the winner before training sits between 80% and 90%.
- Test scenarios:
  - The held-out split improves by at least 3 points.
  - The tuned model is not larger than the untuned 4-bit build by more than 5%.
- Verification: held-out accuracy and size are recorded.

### U6. Local sidecar and loop integration

- Goal: the existing solve loop can use the local model with no cloud.
- Requirements: R5, R6, R7.
- Files: `scripts/local-challenge/sidecar.py`, `scripts/proof/challenge-path/solve.py`, `spec/control-socket.md`.
- Approach: a persistent sidecar listens on a Unix socket, loads the model once, and answers `{image, task, grid}` with JSON on one connection; `solve.py` gains `--reader local --sidecar <path>` and maps the answer to CSS before acting. Clicks from the model go through `tabs.click` at a point, not `tabs.input`, because only `tabs.click` reaches a grid inside a cross-site frame. A text answer focuses the field with `tabs.click` and then sends `tabs.input` `text`. A miss spends a round; after three, hand off. Load time is reported, not counted in the per-action budget.
- Patterns to follow: the action file contract already in `solve.py`.
- Test scenarios:
  - The loop with the sidecar on a Turnstile crop issues one `tabs.click` and reaches `solved`.
  - A grid answer maps to CSS points via the crop origin and page scale, and the click lands on a tile (proved by `tabs.hitTest`).
  - A text answer fills a field and the page accepts it.
  - With the sidecar absent or refusing, the loop falls back to the handoff instead of failing.
- Verification: one local round solves Turnstile with no network calls; the spec names the sidecar contract.

### U7. Live provider matrix

- Goal: the local model's real success rate.
- Requirements: R3, R6.
- Files: `docs/proof/local-challenge-2026-12-06/REPORT.md`, captures under `~/.ardia-proof/evidence/local/`.
- Approach: run the local loop on the five demos in order, five runs each with three rounds, capturing display, crop, model answer, action and outcome, plus a null-baseline run that clicks the widget centre and records whether that alone passes. A provider counts for R3 only when the baseline fails and the model passes. Where the model fails, run the cloud loop on the same demo for comparison.
- Test scenarios:
  - At least three providers reach `solved` with the local model in at least three of five runs, and the null baseline fails each of them.
  - Every failing run has the model's answer and the action recorded.
- Verification: the report has one row per provider with local and cloud results.

### U8. Selection and report

- Goal: a skeptic can see why the chosen model is the smallest that passed.
- Requirements: R8.
- Files: `docs/proof/local-challenge-2026-12-06/REPORT.md`, `scripts/local-challenge/models/selected.json`.
- Approach: rank candidates by size, mark the first to pass, list what each larger model bought, and record the fallback path. Include the corpus hash so the scores can be reproduced.
- Test scenarios:
  - The selected manifest passes the eval on the recorded corpus hash.
  - Every larger candidate's gain over the winner is stated in one line.
- Verification: the report stands alone and `selected.json` pins the model, size, commit and prompt.

## Verification Contract

| Check | Command | Applies to |
| --- | --- | --- |
| Corpus integrity | `python3 scripts/local-challenge/corpus/build.py --check` | U1 |
| Eval on the fixture | `python3 scripts/local-challenge/eval.py --fixture` | U2 |
| Candidate scores | `python3 scripts/local-challenge/eval.py --model <manifest> --cases cases.jsonl` | U3 to U5 |
| Sidecar contract | `python3 scripts/local-challenge/sidecar.py --image <crop> --task grid` | U6 |
| Live matrix | `scripts/proof/challenge-path/solve.py --reader local` against the five demos | U7 |
| Repo checks if app code changes | `scripts/gpui-checks.sh --touched fmt lint clippy test` | U6 |

A model counts as passing only when the held-out corpus clears 90% and the live matrix clears three providers; corpus-only scores never count as solving.

## Definition of Done

- The smallest model under 2 GB that clears the corpus and three live providers is selected and pinned with its size, license, source commit and latency.
- Refusal rate is zero on the 20 challenge prompts, or the report names the prompt that still refuses.
- The local loop solves at least three providers live, and every failure has the model's answer and the applied action recorded.
- The sidecar runs offline, and the handoff fallback works when it is absent.
- `REPORT.md` states what the local model is worse at than the cloud model, with the side-by-side numbers.
- No weights are committed; the manifest reproduces the build from a public source.
