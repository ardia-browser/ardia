---
title: Teacher Distillation on Colab GPU Credits - Plan
type: feat
date: 2026-12-06
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Teacher Distillation on Colab Credits

## Goal Capsule

- Objective: a distilled, pruned student at or under 2 GB that clears the GridBench gate and three live providers, produced from a larger abliterated teacher running on the Colab compute units this Mac already holds.
- Means: the osc-math GPU playbook (drain-one-first Colab routing, hard provisioning timeouts, streaming receipts, mandatory teardown audit) applied to a labelling job and a LoRA fine-tune (KTD1 to KTD6). Teacher: `huihui-ai/Qwen2.5-VL-32B-Instruct-abliterated` on an A100 40GB with llama.cpp and a Q4 GGUF. Student: the existing 0.8B abliterated VLM on an L4.
- Authority: this plan, `AGENTS.md`, the GridBench harness in `training/gridbench/`, and `~/.claude/skills/osc-math/references/gpu-playbook.md`.
- Execution profile: one app-independent branch `training-teacher`; weights and labels live in Colab and `~/.ardia-proof/training/`, never in git. The only repo output is scripts, manifests and a report.
- Stop conditions: a tier is unavailable after two cascade attempts, the teacher's JSON rate is below 80%, or the remaining budget falls under the 100 CU reserve. Record the outcome and fall back to the 7B abliterated teacher on L4, or stop without touching the reserve.
- Who finishes: the implementer runs the GPU jobs and the gate; a person spot-checks 10% of labels.

## Product Contract

### Summary

The pipeline is built and the student is at chance. The missing piece is labels from a model that can actually read a grid. This plan buys that with the Colab units already on the account, then trains and prunes the student on the same credits, and measures the result with GridBench and the live provider matrix.

### Problem Frame

The 0.8B reads a grid but misses cell sets; the 3B is worse and 7 GB. A 32B abliterated teacher can label real crops at scale, and a narrow LoRA can move a small student far because the task is one prompt and one answer shape. The work must fit a finite compute balance and leave zero GPUs running.

### Requirements

- R1. Preflight reads `osc_math_budget.py --json` and records balance, nightly budget, reserve, and the chosen tier before any session starts.
- R2. Teacher: `huihui-ai/Qwen2.5-VL-32B-Instruct-abliterated` Q4_K_M with its mmproj, served by llama.cpp on an A100 40GB, answering GridBench prompts with strict JSON.
- R3. Label at least 5,000 harvested crops, each with provider, instruction, rows, cols, cells, teacher confidence; stream receipts every 250 records.
- R4. Drop or queue any answer that is not JSON, has out-of-range cells, or contradicts the provider, and hand-check 10% of the kept set.
- R5. Student: LoRA on the 0.8B abliterated VLM on an L4, then vocabulary prune to the prompt and answer tokens, trailing text layers dropped while held-out accuracy holds, 4-bit quantised.
- R6. Gate: 90% cells on the held-out split and three providers in three of five live runs, measured with GridBench and the live matrix.
- R7. Every Colab session is stopped, `reap-untracked` runs, and `osc_math_audit.py --check-gpus` reports 0 active.
- R8. Spend stays within the nightly budget; the 100 CU reserve is never crossed.
- R9. The manifest flips `passing` only when R6 holds; otherwise the report says the smallest miss.

### Success Criteria

- The teacher answers at least 95% of a 40-crop smoke with valid JSON and the cells look right on 10 hand-checked crops.
- At least 5,000 labels land, 95% or more agreeing with the 10% hand check.
- The student reaches 90% held-out cells and three live providers, or the report names the gap.
- GPU sessions end at 0 active and the spend report matches the balance delta.

### Scope Boundaries

- Out: training a teacher, cloud inference, Windows or Linux students.
- Out: Cloudflare managed interstitial solving.
- Deferred: a second teacher pass on Arkose and a 2B student if 0.8B saturates.

### Dependencies

- Colab account `lauren`, 2,659.85 CU total, 182.85 CU nightly budget, 100 CU reserve (from `osc_math_budget.py` on 2026-12-06).
- `colab-auto`, `colab`, and the osc-math GPU playbook.
- GridBench harness and the 0.8B student already local.

## Planning Contract

### Key Technical Decisions

- KTD1. Follow the osc-math GPU playbook exactly: `colab-auto new` wrapped in 35 s (A100/H100) or 40 s (L4) timeouts, `reap-untracked` on timeout, never `exec` on a busy VM, `restart-kernel` before reuse, stop on the reserve.
- KTD2. Teacher tier A100 40GB (11 CU/hr) because a 20 GB Q4 teacher plus its vision projector fits; L4 (22.5 GB) is the fallback at 2.33 CU/hr with a smaller batch.
- KTD3. Serve the teacher with llama.cpp (`llama-server --hf-repo mradermacher/Qwen2.5-VL-32B-Instruct-abliterated-GGUF:Q4_K_M` plus the mmproj), not vLLM, because the GGUF runs in 20 GB and tolerates the L4.
- KTD4. Labels stream off the VM every 250 records to `~/.ardia-proof/training/labels-<batch>.jsonl` and are recorded in a receipt ledger; a reclaimed VM loses at most 250.
- KTD5. Student training is LoRA only, on the 0.8B, with the GridBench prompt variants; full fine-tuning risks the vision tower on a narrow set.
- KTD6. Pruning order: vocabulary, then trailing text layers, then 4-bit; stop when held-out drops more than two points.

### High-Level Technical Design

```mermaid
flowchart LR
  B[budget.json] --> P[provision A100/L4]
  P --> T[teacher labels 5k]
  T --> R[receipts every 250]
  T --> H[human 10%]
  R --> S[student LoRA on L4]
  H --> S
  S --> P2[prune + 4bit]
  P2 --> G[GridBench + live matrix]
  G --> M[manifest passing]
  M --> D[teardown audit]
```

### Sequencing

U1 preflight, U2 teacher smoke, U3 labels, U4 hand-check, U5 student, U6 gate, U7 manifest, U8 teardown. U5 may start once 1,000 labels exist; the gate waits for all.

## Implementation Units

### U1. Preflight and budget

- Goal: a recorded budget and a clean account before any GPU.
- Requirements: R1, R8.
- Files: `training/gpu/preflight.py`, `training/gpu/budget.json`.
- Approach: run `colab-auto reap-untracked`, `osc_math_budget.py --json`, list sessions, record balance, reserve, nightly budget, tier plan, and the CU cap for the run. Refuse to start if balance minus reserve is under the planned 50 CU.
- Test scenarios:
  - A budget with 2,659.85 CU and a 100 CU reserve passes with a 50 CU plan.
  - A budget at 120 CU refuses the planned 50 CU.
- Verification: `budget.json` exists with the fields and a pass/fail decision.

### U2. Teacher smoke

- Goal: a real teacher answer on five local crops.
- Requirements: R2.
- Files: `training/gpu/teacher_smoke.py`, `training/gpu/serve_teacher.sh`.
- Approach: provision A100 40GB with a 35 s timeout, upload five seed crops, start llama-server with the GGUF and mmproj, ask the GridBench prompt, check strict JSON and cells in range, stop the session.
- Test scenarios:
  - Five of five answers parse and have cells within rows×cols.
  - A refused or prose answer is recorded and the tier does not proceed if the JSON rate is under 80%.
- Verification: a smoke report with per-crop answers and CU spent.

### U3. Label 5,000 crops

- Goal: the training set.
- Requirements: R3, R4.
- Files: `training/gpu/label.py`, `training/gpu/batches/`.
- Approach: harvest crops into 20 batches of 250, label each with the teacher, keep strict JSON with confidence, stream each batch back and record a receipt; drop answers contradicting the provider or out of range.
- Test scenarios:
  - Each batch writes a JSONL of 250 or fewer kept rows and a receipt.
  - A teacher timeout retries once, then marks the batch partial.
- Verification: totals per provider and a JSON error rate under 5%.

### U4. Human spot check

- Goal: labels a person trusts.
- Requirements: R4.
- Files: `training/gpu/spotcheck.py`.
- Approach: sample 10% across providers, render a contact sheet with the model cells, record a yes/no per crop, and compute agreement.
- Test scenarios:
  - A 10% sample is selected deterministically by hash.
  - Agreement below 95% stops training and reviews the failing provider.
- Verification: the agreement number and the rejected set.

### U5. Student LoRA and prune

- Goal: under 2 GB, over the bar.
- Requirements: R5.
- Files: `training/gpu/train_lora.py`, `training/gpu/prune.py`, `training/gpu/quantise.py`.
- Approach: provision L4, LoRA the 0.8B on the labels with the four GridBench framings, evaluate after each epoch, download the adapter, merge, prune vocabulary and trailing layers, 4-bit quantise with mlx-vlm, and re-run GridBench after each step.
- Test scenarios:
  - Held-out accuracy rises at least 30 points over the 0% baseline.
  - Pruning loses at most two points and halves embedding bytes.
  - The 4-bit build stays within five points of the merge.
- Verification: a step table with size, accuracy and latency; CU spent per step.

### U6. Gate and live matrix

- Goal: the number the feature ships with.
- Requirements: R6.
- Files: `docs/proof/local-teacher-2026-12-06/REPORT.md`.
- Approach: GridBench held-out run plus five providers, five runs, null baseline, using the Labs auto path.
- Test scenarios:
  - Three providers solve in three of five runs and the null baseline fails there.
- Verification: the report matches the manifest.

### U7. Manifest and passing flag

- Goal: Labs turns auto on only when earned.
- Requirements: R6, R9.
- Files: `training/gpu/manifest.json`.
- Approach: write files, sizes, SHA-256, license, source commit, accuracy and `passing`.
- Verification: the app reads the manifest and shows Auto only when passing.

### U8. Teardown and spend report

- Goal: no GPU left running and an honest bill.
- Requirements: R7, R8.
- Files: `training/gpu/teardown.py`, `docs/proof/local-teacher-2026-12-06/SPEND.md`.
- Approach: stop every session, `reap-untracked`, run `osc_math_audit.py --check-gpus`, and diff the balance before and after.
- Test scenarios:
  - The audit prints 0 active.
  - The spend report reconciles with the balance delta.
- Verification: teardown log and spend table.

## Verification Contract

| Check | Command | Applies to |
| --- | --- | --- |
| Preflight | `python3 training/gpu/preflight.py` | U1 |
| Teacher smoke | `python3 training/gpu/teacher_smoke.py` | U2 |
| Label JSON rate | `python3 training/gpu/label.py --report` | U3 |
| Spot-check agreement | `python3 training/gpu/spotcheck.py --report` | U4 |
| Student steps | `python3 training/gpu/train_lora.py --report` | U5 |
| Gate | `PYTHONPATH=training python3 -m gridbench.leaderboard --dataset held-out.jsonl` | U6 |
| Teardown | `python3 ~/.claude/skills/osc-math/scripts/osc_math_audit.py --check-gpus` | U8 |

A student counts as passing only with the held-out score and the live matrix agreeing; corpus scores alone never flip `passing`.

## Definition of Done

- Budget and reserve are recorded before the first GPU and the spend stays inside both.
- At least 5,000 real crops are labelled by the abliterated teacher, with receipts and a 95% human agreement.
- The student is under 2 GB and clears 90% held-out and three live providers, or the report names the miss.
- The manifest flips `passing` only from those numbers, and Labs shows Auto only then.
- Teardown reports 0 active GPUs and the spend report matches the balance delta.
- No weights or crop images in git; scripts and manifests reproduce the run.
