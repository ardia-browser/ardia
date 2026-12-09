---
title: Local Challenge Solving as an Ardia Feature Mode - Plan
type: feat
date: 2026-12-06
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Local Challenge Solving Mode

## Goal Capsule

- Objective: a person can turn on an on-device challenge solver in Ardia, and an agent driving a tab gets CAPTCHAs cleared locally, without an image leaving the Mac; with the mode off, Ardia behaves exactly as it does today.
- Means: a three-state setting (`challengeSolver: off | helper | auto`), an app-managed local sidecar with an optional downloaded model, a `challenges.read` socket method for the helper mode, and an auto-solver state machine that runs the existing look/act/re-probe loop before the handoff (KTD1 to KTD6).
- Authority: this plan, `AGENTS.md`, `spec/control-socket.md`, the detection and handoff contract already in PR #6990.
- Execution profile: two PRs. PR1: settings, sidecar lifecycle, `challenges.read`, auto-solver with a mock reader, UI, telemetry, docs. PR2: model manager (download, verify, delete), packaging and notarization of the helper. PR2 waits on PR1 for merge order only.
- Stop conditions: the chosen model cannot clear three providers in five-run testing. Then `auto` ships disabled by default behind an experiment and only `helper` is offered. The mode must never block an agent: with no model, no helper, or a refusal, Ardia hands the tab to the person.
- Who finishes: the implementer builds both PRs; a person runs the live matrix because the person step of the fallback is still real.

## Product Contract

### Summary

Today Ardia detects a challenge and hands it to a person, and an agent with its own model can solve it through `tabs.click`, `tabs.drag` and screenshots. This mode puts the reader inside Ardia: a small abliterated vision model runs locally as a helper process, so a person can turn on solving for all agents, not just ones shipping a capable model.

### Problem Frame

Cloud vision costs money per challenge and sends page pixels to a provider, and frontier models refuse the task at the policy layer. A local mode removes both costs. The current evidence is thin: the 0.8B abliterated model at 1.6 GB reads a grid but misses exact cell sets, and the 2B and 3B are no better. The mode therefore has to be opt-in, measurable and safe to fail.

### Requirements

- R1. Settings gain `challengeSolver` with `off` (default), `helper` and `auto`, saved in `session.json`, listed in the settings spec and settable by the `settings.set` socket method. `off` leaves every existing behavior byte-identical.
- R2. `helper` mode starts the local sidecar on demand and exposes `challenges.read {tab, crop?, rows?, cols?, target?}` → `{provider, kind, answer: {cells | drag | text}, imageScale, crop, tookMs}` for the calling agent. The answer is advisory; the agent still acts with `tabs.click` or CDP.
- R3. `auto` mode, on a `challenge.shown` event for a tab a connection holds, runs the solve loop itself: at most three rounds, then `tabs.handoff` if unsolved. It never runs on a tab nobody holds.
- R4. The model is optional, downloaded by the user with its size, license and source shown before the download, verified by SHA-256, and deletable. A model at or under 2 GB is recommended; a larger one warns.
- R5. Page images are sent only to the local helper over a Unix socket, never off the machine. Telemetry counts modes, rounds, successes, fallbacks and latency buckets, never image content or page text.
- R6. Every failure path falls back to the existing handoff: helper missing, helper crash, model absent, unparsable answer, three rounds spent, or a provider the model cannot read.
- R7. The helper is supervised: started lazily, restarted once after a crash, idle-unloaded after ten minutes, and its version is checked against the app.
- R8. macOS arm64 first. Other platforms show the mode as unavailable, not broken.
- R9. Settings shows the mode, model status and size, a Download or Remove action, and a Try it button that opens a local challenge page and reports the answer.
- R10. The socket spec, settings spec and telemetry sheet document every new field, and the mode is covered by unit, integration, GPUI and live tests.

### Success Criteria

- With `off`, the existing `tabs.challenge` and `tabs.handoff` tests pass unchanged.
- With `helper` and the 0.8B model, `challenges.read` returns cells for a Turnstile and a grid crop in under 5 seconds on this Mac.
- With `auto` and a scripted reader, a held tab is solved and a held call proceeds; with the reader failing, the card appears and a person's Done is the reply.
- The live matrix with the real model clears three of five providers in three of five runs, or `auto` ships off by default with that number in the release note.
- Removing the model or killing the helper mid-round never leaves a stuck call; the handoff always answers.

### Scope Boundaries

- Out: solving Cloudflare's managed interstitial, which needs browser trust.
- Out: model training in this plan; the model comes from the local-challenge branch's selection.
- Out: Windows and Linux helpers.
- Deferred follow-up: bundling weights into the installer, a per-site solver policy, and provider-specific fine-tunes.

### Dependencies

- PR #6990's `tabs.challenge`, handoff and trusted input.
- The local-challenge branch's corpus, eval harness and sidecar, and its selected model.
- A signed helper binary and an ad-hoc signed app for tests; notarization is PR2.

### Key Decisions

- KD1. `off` is the default. Governs R1, R6.
- KD2. A helper mode for agents and an auto mode for everyone are separate states. Governs R2, R3.
- KD3. The model is a download, not a bundle. Governs R4, R9.
- KD4. The handoff is the failure path everywhere. Governs R6.
- KD5. The feature ships even if the model is weak, but `auto` may ship disabled. Governs the stop conditions.

## Planning Contract

### Key Technical Decisions

- KTD1. The sidecar is an app-managed child process speaking newline JSON on `<data>/challenge-helper.sock`, launched on first use, with a version handshake and a 10-minute idle unload. Rationale: no model in the app process, and the helper can crash without taking Ardia with it.
- KTD2. `challenges.read` takes an optional crop; when omitted it uses `tabs.challenge`'s page box at the recorded scale, so the helper sees the widget and not the page. Rationale: the comparison showed coordinate scale is the failure point.
- KTD3. Auto mode reuses the armed session: it captures screenshots through the tab's normal capture path, clicks with `tabs.click`, and probes `tabs.challenge` between rounds only. Rationale: the probe resets widgets, as seen live.
- KTD4. A mock reader behind the same trait as the sidecar drives all GPUI and socket tests, with canned cells, a refusal, a timeout and a crash. Rationale: the model is too slow to sit in CI.
- KTD5. Model downloads go to `<data>/models/<sha-prefix>/`, with a `manifest.json` naming size, license, source URL and hash; the helper reads only that folder. Rationale: deletion and re-download stay simple.
- KTD6. Telemetry is counts only: `challenge_solver_{helper,auto}_on`, `challenge_solve_rounds`, `challenge_solve_success`, `challenge_solve_fallback`, and a latency histogram bucket; no provider text, no URLs.

### High-Level Technical Design

```mermaid
flowchart TB
  A[tabs.challenge: open] --> B{mode}
  B -->|off| Z[tabs.handoff]
  B -->|helper| H[challenges.read]
  H --> A2[agent acts]
  B -->|auto| S[solver loop]
  S --> R1[reader round]
  R1 -->|solved| D[done]
  R1 -->|open, rounds left| S
  R1 -->|spent| Z
  H -->|no answer| Z
  D --> E[challenge.cleared]
```

### Assumptions

- The selected model stays at or under 2 GB.
- The helper can hold the model resident in about 2 GB of memory without hurting normal browsing.
- A user will accept a one-time download of about 1.6 GB.

### Sequencing

U1 settings and spec first. U2 sidecar lifecycle. U3 `challenges.read`. U4 auto-solver and mock reader. U5 UI. U6 telemetry and docs. PR2's U7 model manager, U8 packaging, U9 live matrix and release note.

## Implementation Units

### PR1: mode, helper and auto-solver

### U1. Settings and spec

- Goal: `challengeSolver` exists with three states and safe defaults.
- Requirements: R1, R10.
- Files: `crates/ardia-state/src/settings.rs`, `crates/ardia-app/src/control_ops/settings.rs`, `spec/settings.md`, `spec/control-socket.md`.
- Approach: add the enum to settings with `off` default and `config_file` allowed; add the settings schema entry; document the three states and that `off` is identical to today.
- Patterns to follow: existing enums in `settings.rs` and the settings schema table.
- Test scenarios:
  - A fresh profile reports `off`.
  - `settings.set {challengeSolver:"auto"}` persists and re-reads as `auto`.
  - An unknown value is refused without changing the stored value.
- Verification: `cargo test -p ardia-state settings` and the settings integration test pass.

### U2. Helper lifecycle

- Goal: a supervised sidecar with a version handshake and a mock for tests.
- Requirements: R2, R7, R8.
- Files: `crates/ardia-app/src/challenge_helper.rs`, `crates/ardia-app/src/challenge_helper/mock.rs`, `crates/ardia-app/tests/integration/challenge_helper.rs`.
- Approach: lazy spawn on first `challenges.read` or auto round, connect to `<data>/challenge-helper.sock`, send `{version}`, refuse a mismatched helper, restart once on crash, unload after ten minutes idle, and fall back to handoff when the helper cannot start. Non-macOS reports `unavailable`.
- Test scenarios:
  - A missing helper reports unavailable and the caller falls back.
  - A helper killed mid-request is restarted once and answers the retry.
  - A version mismatch is refused and counted.
- Verification: integration test with a fake helper binary that can crash on demand.

### U3. `challenges.read`

- Goal: a socket method an agent can call in helper mode.
- Requirements: R2, R10.
- Files: `crates/ardia-app/src/control_ops/challenge.rs`, `spec/control-socket.md`, `crates/ardia-app/tests/integration/challenge.rs`.
- Approach: resolve the tab, take the challenge box and the screenshot scale, crop, send to the helper with `rows`, `cols` and `target`, and answer `{provider, kind, answer, imageScale, crop, tookMs}`. A timeout at 10 seconds answers `failed` with `reason: "timeout"`.
- Test scenarios:
  - A canned helper answer returns cells and the crop rectangle in CSS.
  - A refusal returns `failed` with `reason: "refused"` and does not change the tab.
  - A tab with no challenge answers `nochallenge`.
- Verification: the socket test passes with the mock helper.

### U4. Auto-solver

- Goal: Ardia clears a held tab's challenge before handing it over.
- Requirements: R3, R6.
- Files: `crates/ardia-app/src/control_ops/challenge_auto.rs`, `crates/ardia-app/tests/integration/challenge_auto.rs`.
- Approach: on `challenge.shown` for a held tab in `auto`, run up to three reader rounds with `tabs.click` or CDP drag, probe only between rounds, stop at `solved`, then call the existing handoff with a reason that says the local solver tried. Never run for an unheld tab or a tab in a private window.
- Test scenarios:
  - A mock reader that solves on round one ends with `solved` and no card.
  - A reader that misses three times ends with a card and the held call still waits.
  - A crash on round two restarts once and then hands off.
  - A private tab never starts the solver.
- Verification: integration tests with the mock reader; one GPUI test asserts the card and pill after the fallback.

### U5. Settings UI

- Goal: a person can choose the mode, see the model, and try it.
- Requirements: R9.
- Files: `crates/ardia-ui/src/settings/rows.rs`, `crates/ardia-ui/src/settings/subpages.rs`, `crates/ardia-app/src/settings_services.rs`.
- Approach: a row with the three-state control, model status text, Download or Remove, and a Try it action that opens `ardia://challenge-test` with a local grid and runs one round, showing the cells and the outcome.
- Test scenarios:
  - The row shows `off` on a fresh profile and switching to `auto` persists.
  - With no model, the row shows the size and a Download button.
  - Try it reports cells and a solved or failed outcome.
- Verification: GPUI test reads the row and clicks through the modes.

### U6. Telemetry and docs

- Goal: observable and documented.
- Requirements: R5, R10.
- Files: `crates/ardia-app/src/control_ops/challenge.rs`, `crates/ardia-ui/src/settings/whats_sent.json`, `spec/control-socket.md`, `spec/settings.md`.
- Approach: add the counts from KTD6, update What's Sent, and add a short mode section to the socket spec.
- Test scenarios:
  - One auto success counts one success and the rounds taken.
  - A fallback counts one fallback and no success.
- Verification: a test reads the counts with `counts::take`.

### PR2: model manager, packaging and the live matrix

- Waits on: PR1, merge order only; its build uses PR1's `challenges.read`.
- Why separate: the model manager and notarized helper need the release packaging path, which PR1 does not touch, and a reviewer needs them apart from the mode logic.

### U7. Model manager

- Goal: a safe one-click model install.
- Requirements: R4, R9.
- Files: `crates/ardia-app/src/challenge_model.rs`, `crates/ardia-app/tests/integration/challenge_model.rs`, `spec/settings.md`.
- Approach: a manifest with size, license, source URL and SHA-256; download to a temp file, verify the hash, move into `<data>/models/<sha-prefix>/`, and allow Remove. Refuse a model over 2 GB without a confirm.
- Test scenarios:
  - A corrupt download is rejected and leaves no model.
  - Remove deletes the folder and the mode reports no model.
  - A model over 2 GB asks for confirmation.
- Verification: integration test against a local HTTP fixture.

### U8. Helper packaging

- Goal: the helper ships signed and starts from any install path.
- Requirements: R7, R8.
- Files: `scripts/build-challenge-helper.sh`, `crates/ardia-app/Info.plist` entries, release scripts.
- Approach: build the sidecar into `Contents/Helpers/ard-challenge-helper`, sign with the app, and have the app pass its data dir and model dir on spawn. Notarize in the release job.
- Test scenarios:
  - A packaged app starts the helper from a copied path.
  - A helper signed with a different identity is refused.
- Verification: the packaging test launches the built app and calls `challenges.read`.

### U9. Live matrix and release note

- Goal: the number the feature ships with.
- Requirements: success criteria.
- Files: `docs/proof/challenge-mode-2026-12-06/REPORT.md`.
- Approach: run `auto` with the real 0.8B model on five providers, five runs each, with the null baseline; record at least three of five providers in three of five runs, or ship `auto` disabled with the number in the release note.
- Test scenarios:
  - Every provider has a row with rounds, answer, action and outcome.
  - A failing provider has the model's answer and the fallback outcome.
- Verification: the report is reproducible from the corpus hash and model manifest.

## Verification Contract

| Check | Command | Applies to |
| --- | --- | --- |
| Settings and schema | `cargo test -p ardia-state settings` | U1 |
| Helper lifecycle | `cargo test -p ardia-app --test integration challenge_helper` | U2 |
| `challenges.read` contract | `cargo test -p ardia-app --test integration challenge` | U3 |
| Auto-solver and fallback | `cargo test -p ardia-app --test integration challenge_auto` | U4 |
| Settings UI | `cargo test -p ardia-ui settings` | U5 |
| Full checks | `scripts/gpui-checks.sh --touched fmt lint clippy test` | all units |
| Live matrix | `docs/proof/challenge-mode-2026-12-06/REPORT.md` | U9 |

`off` must pass the existing suite without a single changed test, and every failure path must end in a handoff answer.

## Definition of Done

- `challengeSolver` exists with three states, defaults to off, and off changes no behavior.
- In `helper`, an agent reads a real challenge through `challenges.read` with the 0.8B model in under 5 seconds.
- In `auto`, a held tab is solved by the local model or handed off after three rounds, and every failure path answers.
- The model downloads with a visible size and license, verifies by hash, and can be removed.
- The helper is supervised, versioned, signed, and unavailable on unsupported platforms without breaking the mode.
- Telemetry counts modes, rounds, successes, fallbacks and latency buckets; specs and What's Sent match.
- The live matrix states the real success rate; `auto` is enabled or disabled by that number, not by hope.
- No dead experiment code from a failed model stays in the diff; the mock reader is test-only.
