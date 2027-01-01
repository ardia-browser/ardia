---
title: Labs Local Challenge Model and Distillation - Plan
type: feat
date: 2026-12-06
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Labs Local Challenge Model and Distillation

## Goal Capsule

- Objective: a person turns on a Labs switch in Ardia, downloads one model of about 1 GB to 2 GB with its size shown, and their agents get on-device challenge reading; the switch and card are honest about what works.
- Means: a Labs settings page with a model card and a download manager in the app, a bundled helper binary that loads the model once, and a training pass that distils a larger abliterated teacher into the smallest student that reads grids, text and sliders (KTD1 to KTD5). Google GPU credits pay for the teacher labelling and the student fine-tune.
- Authority: this plan, `AGENTS.md`, and the working helper/read path in PR #7209.
- Execution profile: PR2 on top of #7209 for Labs and the model manager; a separate training branch and report for the model, because weights never enter the git repo.
- Stop conditions: no student at or under 2 GB clears 90% on the held-out corpus and three providers live. The Labs switch still ships, labelled "experimental", and `auto` stays off.
- Who finishes: the implementer builds the Labs page and manager; the model run happens on the Google GPU credits and its artifacts are uploaded to a release bucket, not git.

## Product Contract

### Summary

PR #7209 put the reader behind a setting but made it depend on `ARDIA_CHALLENGE_HELPER` and an outside model. This plan turns it into a Labs feature: an enable switch, a model card with size and license, a download with progress and Remove, and a helper that ships with the app and finds the downloaded model. In parallel, a teacher-student pass replaces the weak off-the-shelf student with one trained on real challenge crops.

### Problem Frame

The 0.8B reads a grid but misses exact tile sets; the 2B and 3B are no better, and the 3B is 7 GB. Off-the-shelf checkpoints were trained for captions, not for "return the indices of the crosswalk tiles". A larger abliterated teacher can label thousands of real crops, and a small student can be trained on that signal. Pruning what does not help is part of the win: a 256k-token vocabulary and a deep text stack are mostly dead weight for a 16-cell grid.

### Requirements

- R1. Settings gain a Labs page with a "Local challenge solving" row: Off or On, a model card, and a privacy line that says images go only to the local process.
- R2. The model card shows name, parameters, abliteration, size, license, source, status (not downloaded, downloading with percent, ready, failed) and Download or Remove.
- R3. Download goes to `<data>/models/<id>/` from a signed manifest, verifies each file's size and SHA-256, resumes a partial file, and never blocks the UI.
- R4. The app ships the helper at `Contents/Helpers/ard-challenge-helper`; the reader resolves it before `ARDIA_CHALLENGE_HELPER`, and passes the model directory.
- R5. On is `helper`; `auto` appears only when the shipped model is marked "passing" by the manifest.
- R6. A 2 GB model or larger asks for confirmation before download; the default is the smallest passing student.
- R7. Training: a teacher labels real crops, a student is distilled and pruned, and the report records teacher, student, size, latency, held-out accuracy and live provider results.
- R8. Teacher labelling and training run on Google GPUs through the existing credits; nothing about them ships in the app.
- R9. Telemetry counts downloads, download failures, reads and fallbacks; no image or page text.

### Success Criteria

- The Labs switch downloads the default model, the card reaches "ready", and `challenges.read` answers with no environment variable set.
- Removing the model returns the card to "not downloaded" and the reader refuses cleanly.
- A student at or under 2 GB clears the 90% held-out bar and three providers live, or the report names the smallest miss.
- The downloaded model is byte-identical to the manifest hash.

### Scope Boundaries

- Out: training inside the app, cloud inference, and Windows or Linux helpers.
- Out: solving the Cloudflare managed interstitial.
- Deferred: per-site solver policy, multiple model choices beyond small and large, and the Arkose puzzle fine-tune.

### Dependencies

- PR #7209's setting and `challenges.read`.
- A Hugging Face or release-bucket host for model files with SHA-256 manifests.
- Google GPU credits for the teacher and the student fine-tune; the teacher is a larger abliterated VLM (Qwen2.5-VL 32B class) served with vLLM.

### Key Decisions

- KD1. Labs, off by default. Governs R1, R5.
- KD2. One small model is the product; larger ones are experiments. Governs R6.
- KD3. Distil from a teacher instead of shopping for a better checkpoint. Governs R7.
- KD4. Prune before growing: vocabulary and depth that a grid task does not use are removed first. Governs R7.

## Planning Contract

### Key Technical Decisions

- KTD1. Model manifest: one JSON per model with files, sizes, SHA-256, license, source commit and a `passing` flag; signed by the release key. The app trusts only its own manifest.
- KTD2. Download in the app with reqwest into `<id>.part`, verify, then rename; status lives in a per-scope book and reaches the UI through the existing settings signal.
- KTD3. Helper resolution order: bundled helper, then `ARDIA_CHALLENGE_HELPER`; the helper gets `--model <data>/models/<id>` and `--socket`.
- KTD4. Teacher loop: serve the teacher with vLLM on a GCP L4 or A100, feed numbered crops with the provider instruction, keep only answers that match the provider's accepted set, and hand-check 10%.
- KTD5. Student: start from the 0.8B abliterated VLM, fine-tune LoRA on cells, text and drag, then prune the vocabulary to the tokens the prompt and answers use and drop the last text layers if accuracy holds; quantise to 4-bit and re-run the eval.
- KTD6. The manifest's `passing` flag is the only thing that enables `auto`; tests and the report set it.

### High-Level Technical Design

```mermaid
flowchart LR
  A[Labs switch] --> B[model manager]
  B --> C[download + verify]
  C --> D[<data>/models/id]
  D --> E[bundled helper]
  E --> F[challenges.read]
  G[teacher on GCP] --> H[labels]
  H --> I[student LoRA + prune + 4-bit]
  I --> J[eval and live matrix]
  J -->|passing| C
```

### Sequencing

U1 Labs row and model card. U2 model manager. U3 bundled helper resolution. U4 training pipeline and teacher labels. U5 student distill, prune, quantise. U6 eval and live matrix, then set `passing`.

## Implementation Units

### U1. Labs row and model card

- Goal: a person sees the feature, its size and its state, and turns it on.
- Requirements: R1, R2, R5, R6.
- Files: `crates/ardia-ui/src/settings/rows.rs`, `crates/ardia-ui/src/settings/engines.rs`, `crates/ardia-ui/src/settings/subpages.rs`.
- Approach: move the Challenges row into a Labs group, render the mode switch, and render a model card below it with name, params, size, license, status and one action button. A second line states that the image stays local.
- Test scenarios:
  - With no model, the card shows the size and Download.
  - While downloading, the card shows a percent and a disabled action.
  - Ready shows Remove; failure shows Retry and the reason.
- Verification: GPUI test reads the selectors and clicks Download, Remove and Retry with a mock manager.

### U2. Model manager

- Goal: download, verify, resume and remove a model without blocking.
- Requirements: R2, R3, R9.
- Files: `crates/ardia-app/src/challenge_model.rs`, `crates/ardia-app/tests/integration/challenge_model.rs`, `crates/ardia-app/src/settings_services.rs`.
- Approach: a per-scope status book, reqwest GET per manifest file to `<id>.part`, SHA-256 check, rename, Remove, and counts for start, success and failure. Expose status through the settings host so the UI redraws.
- Test scenarios:
  - A local HTTP fixture with two files downloads, verifies and reports ready.
  - A file with a wrong hash fails and leaves no model directory.
  - Remove deletes the directory and status returns to absent.
  - A 2.1 GB manifest asks for confirmation.
- Verification: integration tests against the fixture server.

### U3. Bundled helper resolution

- Goal: the reader works with no environment variable.
- Requirements: R4, R5.
- Files: `crates/ardia-app/src/challenge_helper.rs`, `scripts/build-challenge-helper.sh`.
- Approach: resolve `Contents/Helpers/ard-challenge-helper`, then the environment variable; pass `--model` and `--socket`; keep the version handshake.
- Test scenarios:
  - A bundled helper path is preferred over an environment helper.
  - A missing bundled helper falls through to the environment variable, then to refusal.
- Verification: helper lifecycle tests pass with both paths.

### U4. Teacher labels on GCP

- Goal: a labelled corpus big enough to train.
- Requirements: R7, R8.
- Files: `training/harvest.py`, `training/label.py`, `training/README.md`.
- Approach: harvest real crops across providers with their instruction text, serve the teacher with vLLM on a GCP GPU, label with strict JSON, keep provider-verified answers and hand-check 10%. Target at least 2,000 labelled crops.
- Test scenarios:
  - A replayed batch produces one JSONL row per crop with the provider, instruction, cells and a teacher confidence.
  - A teacher refusal is dropped, not labelled.
- Verification: the JSONL passes schema checks and the hand-check sheet has 10% sampled.

### U5. Student distill and prune

- Goal: the smallest student that passes.
- Requirements: R7.
- Files: `training/train_lora.py`, `training/prune.py`, `training/quantise.py`.
- Approach: LoRA on the 0.8B student, then prune the vocabulary to prompt and answer tokens and drop trailing text layers while held-out accuracy holds, then 4-bit quantise. Compare each step's size and accuracy.
- Test scenarios:
  - LoRA lifts held-out accuracy by at least 10 points over the base.
  - Vocabulary pruning removes at least half the embedding bytes without losing 2 points.
  - The quantised build stays within 5% of the fp16 accuracy.
- Verification: the report has a step-by-step table.

### U6. Eval, live matrix and passing flag

- Goal: an honest switch.
- Requirements: R5, R7.
- Files: `docs/proof/labs-challenge-*/REPORT.md`, `training/manifest.json`.
- Approach: held-out eval, five-run provider matrix with a null baseline, then set `passing` only if the bar is met. Otherwise ship `auto` off and label the mode experimental.
- Test scenarios:
  - A passing manifest enables auto in the UI; a failing one hides it.
- Verification: the report and manifest agree.

## Verification Contract

| Check | Command | Applies to |
| --- | --- | --- |
| Model manager | `cargo test -p ardia-app --test integration challenge_model` | U2 |
| Labs UI | `cargo test -p ardia-ui --lib settings` | U1 |
| Helper resolution | `cargo test -p ardia-app --test integration challenge_helper` | U3 |
| Repo checks | `scripts/gpui-checks.sh --touched fmt lint clippy test` | all |
| Training eval | `python3 training/eval.py --manifest training/manifest.json` | U4 to U6 |

## Definition of Done

- Labs is a real page with a switch, a model card and a privacy line.
- Download, resume, verify, Remove and Retry work and never block the UI.
- The reader works with the bundled helper and the downloaded model, no environment variable.
- A student at or under 2 GB is the default; its held-out and live numbers are in the report.
- `auto` is visible only when the manifest says passing.
- No weights in git; the manifest reproduces the build.
