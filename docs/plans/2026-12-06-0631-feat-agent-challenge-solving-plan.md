---
title: Agent Challenge Solving (Aside Parity) - Plan
type: feat
date: 2026-12-06
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Agent Challenge Solving

## Goal Capsule

- Objective: an agent driving Ardia through the control socket can clear a bot challenge that a model can read, without a person and without the browser containing a solver. It looks at the challenge, clicks or drags inside it with trusted page input, re-checks the solved state, and carries on; when it cannot, the handoff card still takes over.
- Means: use the page surface Ardia already exposes (`tabs.screenshot`, `tabs.click`, `tabs.challenge`, `devtools.send`), drag through CDP mouse events for sliders, add page-space geometry for widgets inside frames, and ship a documented solve loop with a bounded budget (KTD1 to KTD4).
- Authority: this plan, `AGENTS.md`, `spec/control-socket.md`.
- Execution profile: one follow-up commit on the `challenge-detect` branch, stacked under PR #6990; the live proof is a comment on that PR.
- Stop conditions: a provider's widget cannot be reached with trusted input, or the solved state cannot be confirmed. Record that provider as not solved and keep the handoff fallback.
- Who finishes: the calling model does the looking; the implementer builds the geometry and the loop and runs the live matrix.

## Product Contract

### Summary

Detection and handoff already ship. What is missing is the Aside behavior: the agent acting on the widget itself. Most of the surface exists already: `tabs.click` by ref or point reaches cross-site frames, `tabs.input` sends trusted `down`, `move` and `up`, and `tabs.screenshot` returns the page. This plan closes the small real gaps and proves the loop on live challenges.

### Problem Frame

An agent can find a Turnstile checkbox and click it today. On an image grid it has to know where the tiles are, and the current `tabs.challenge` box is frame-local for widgets inside a child frame, so a click computed from it lands at the wrong place. There is also no documented loop, so each caller rediscovers the order of probe, screenshot, act and re-probe, and repeats the mistake of probing mid-solve, which can reset a widget.

### Requirements

- R1. `tabs.challenge` reports, for the widget that decides the challenge, a box in the same units `tabs.click` takes (CSS pixels from the viewport's top left at the tab's zoom) and the frame that box belongs to, in addition to the frame-local box it reports today.
- R2. An agent can click a point and drag from point to point inside a cross-site challenge widget with trusted input, and the widget receives it. Clicks go through `tabs.click`, which uses CDP input the browser routes across frames; a drag goes through CDP `Input.dispatchMouseEvent` press, moves and release on a `devtools.attach` session. `tabs.input` reaches only as far as the main frame's own hit test, so it is not the path for iframe widgets.
- R3. The solve loop is documented and bounded: screenshot or the box, act, re-probe; at most three rounds in one run, with the single recovery reload counted as one of them; then hand off to the person, who is the only one who acts after the handoff call.
- R4. Live proof on Turnstile, reCAPTCHA v2, hCaptcha and GeeTest; Arkose gets one attempt. The model chooses what to click from the page image; Ardia has no model and no OCR.
- R5. Nothing in Ardia answers the challenge by itself, forges a token, or hides automation. The existing detection selectors and trusted input do all the work.
- R6. If a solve fails, `tabs.handoff` still runs and the person is asked exactly as today.
- R7. New behavior is counted and documented in `spec/control-socket.md`.

### Success Criteria

- A live reCAPTCHA v2 grid is cleared by a model-chosen click sequence, confirmed by `tabs.challenge` answering `state: "solved"`.
- Turnstile, hCaptcha and GeeTest each reach `solved` once in the live run, or carry a recorded reason they did not.
- A page-space box for a widget inside a cross-site frame differs from its frame-local box in at least one test, proving the offset is real.
- The drag on the GeeTest slider moves the handle and the challenge reports solved.

### Scope Boundaries

- Out: a solver inside Ardia, a bundled model, OCR or template matching.
- Out: stealth, fingerprint or IP changes, and token forging.
- Out: Web Bot Auth and Private Access Tokens; they reduce challenges rather than solve them.
- Deferred follow-up: a one-call `tabs.solveChallenge` if real callers want it after the loop ships; Arkose beyond one attempt.

### Dependencies

- PR #6990's branch for detection and trusted input.
- Live network access to the provider demos.
- A model on the calling side able to read a screenshot.

### Key Decisions

- KD1. The calling model does the recognition; Ardia ships no model. Governs R4, R5.
- KD2. Extend the existing trusted input rather than add a solve method, so policy stays with the caller. Governs R2, R3.
- KD3. The handoff stays the fallback and is never removed. Governs R6.
- KD4. A solve is bounded at three rounds per run, including a recovery reload. Governs R3.

## Planning Contract

### Key Technical Decisions

- KTD1. Page-space geometry for a widget inside a frame: the probe keeps the frame-local `box`, and the Rust reader computes the page offset from the parent frame's iframe hit with `DOM.getFrameOwner` and `DOM.getBoxModel`, because a cross-origin child cannot read `frameElement` or its ancestor's rect. A widget whose hit is the top page's own iframe already has a viewport box and needs no shift.
- KTD2. A drag is CDP `Input.dispatchMouseEvent` press, interpolated moves and release over the existing `devtools.attach` and `devtools.send` methods, not `tabs.input`, whose down/move/up stop at the main frame's widget. No engine change is needed; a `tabs.drag` convenience is deferred until real callers ask. Rationale: only the CDP path is routed into child frames.
- KTD3. The loop is probe, screenshot the widget's page box, act, re-probe; a probe after an action is the only probe, because a probe during a solve can reset a widget. Rationale: seen on the first live run, where the widget went to `auto_timeout` after repeated probing.
- KTD4. A failed solve leaves the tab usable and calls `tabs.handoff`; the reply is the person's. Rationale: R6.
- KTD5. Telemetry: a count per solve round and per provider solved, no image or text. Rationale: R7.

### High-Level Technical Design

```mermaid
sequenceDiagram
  participant Model
  participant App as Ardia
  participant Widget
  Model->>App: tabs.challenge {tab}
  App-->>Model: provider, state, pageBox, frame
  Model->>App: tabs.screenshot {tab}
  App-->>Model: page image
  Model->>App: tabs.click, or Input.dispatchMouseEvent for a drag
  App->>Widget: trusted page input
  Model->>App: tabs.challenge {tab}
  App-->>Model: state solved
  Model->>App: tabs.handoff {tab, reason}
  App-->>Model: done, when a person finishes instead
```

### Assumptions

- The snapshot accessibility tree still reaches the challenge anchor checkbox, as it did on Turnstile.
- Provider demos keep their current widgets for the run.
- A model can read a 400 px wide grid image well enough to choose tiles.

### Sequencing

U1 first, where the nested-frame case needs it. U2 next. U3 adds the drag. U4 covers a probe reset. U5 is the live matrix. U6 finishes docs and counts.

## Implementation Units

### U1. Page-space challenge geometry

- Goal: a widget inside a cross-site frame reports where it is on the page, not only where it is in its frame.
- Requirements: R1.
- Files: `crates/ardia-app/src/control_ops/challenge.rs`, `crates/ardia-app/src/control_ops/devtools.rs`, `crates/ardia-app/tests/integration/challenge.rs`, `spec/control-socket.md`.
- Approach: the probe returns each hit with its frame-local box; when the hit is inside a child frame, the reader asks the session for the frame owner's box model and shifts the box by the owner's offset and scroll, reporting `box` (frame-local, unchanged), `pageBox` and the deciding frame's id. A hit that is the top page's own iframe keeps its viewport box. Inline and out-of-process frames take the same path.
- Patterns to follow: `Found::answer` in `challenge.rs`; `tabRow` and `snapshot` boxes in `control_tabs.rs` and `tab_engine.rs`.
- Test scenarios:
  - A replayed nested-frame hit whose owner box model is offset 100,200 reports `pageBox` shifted by exactly that offset and `box` unchanged.
  - A hit in the top page reports the same box and `pageBox`.
  - The integration test proves the merge arithmetic only; the real offset proof is the live reCAPTCHA case in U5.
- Verification: `tabs.challenge` on the live reCAPTCHA demo returns a `pageBox` that matches the checkbox in `tabs.screenshot`.

### U2. The solve loop

- Goal: one documented sequence any caller can follow.
- Requirements: R3, R5.
- Files: `spec/control-socket.md`, `scripts/proof/challenge-path/solve.py`.
- Approach: `solve.py` takes a tab, probes, screenshots the widget's page box, prints the crop, waits for a caller-supplied action list, applies it with `tabs.click` or a CDP drag, re-probes, and stops at `solved`, three rounds, or a failure. The spec gains a "Solving a challenge yourself" section with the same loop and the warning about probing mid-solve.
- Test scenarios:
  - A scripted run on Turnstile reaches `solved` in one round.
  - A run that never solves stops after three rounds and exits non-zero without touching the page again.
- Verification: the script's log shows each round's probe and action; the spec section matches the script.

### U3. Drag inside a widget

- Goal: sliders work, not just clicks.
- Requirements: R2.
- Files: `scripts/proof/challenge-path/solve.py`, `spec/control-socket.md`.
- Approach: drag with `devtools.attach` and three or more `devtools.send` calls of `Input.dispatchMouseEvent` (mousePressed, mouseMoved steps, mouseReleased), which route into child frames; no app or engine change. Keep `tabs.input`'s down/move/up as the main-frame path.
- Test scenarios (live):
  - The GeeTest slider moves under the CDP drag and the challenge reports solved.
  - A drag whose start misses the handle leaves the challenge open, and the loop reports one failed round.
  - The devtools session is detached at the end of the case.
- Verification: a live GeeTest run reaches solved, or a recorded reason the provider refused.

### U4. Escape a probe that reset the widget

- Goal: a model can recover when a probe disturbs a challenge.
- Requirements: R3, R4.
- Files: `scripts/proof/challenge-path/solve.py`, `spec/control-socket.md`.
- Approach: when a probe returns a frame URL containing `auto_timeout`, or the widget resets after a probe, reload the page once and skip the pre-probe (screenshot only); do not reload when the page has filled form fields, so a person's typing is not lost. The reload consumes one of the three rounds, never adds one. Rationale: the first live run saw `auto_timeout` after repeated probes.
- Test scenarios (live, best effort):
  - A run that meets `auto_timeout` reloads once, still reaches solved, and logs two of three rounds used.
  - A second reset in one run stops at the budget instead of reloading forever.
- Verification: the log shows reload, the new frame URL, and the outcome.

### U5. Live matrix

- Goal: evidence on real pages, with the model choosing what to click.
- Requirements: R4, R6.
- Files: `docs/proof/challenge-solve-2026-12-06/REPORT.md`, captures under `~/.ardia-proof/evidence/solve/`.
- Approach: run Turnstile, reCAPTCHA v2, hCaptcha, GeeTest and Arkose in that order in one sitting, recording the display, the probes and the actions. Each case stops at solved or at three rounds; an unsolved case then runs `tabs.handoff`, and only the person acts after that call, proving the fallback.
- Test scenarios:
  - reCAPTCHA v2 and Turnstile reach solved with a model-chosen action list.
  - hCaptcha and GeeTest reach solved, or carry a recorded reason.
  - Arkose gets one attempt; a widget that needs its own start action that never renders is recorded as not run.
  - A deliberately unsolved case falls back to the handoff; after `tabs.handoff`, only the person acts, and the reply is the person's outcome.
- Verification: `REPORT.md` has one row per provider with the probe, the actions and the outcome; captures exist for each.

### U6. Counts and docs

- Goal: the feature is observable and documented.
- Requirements: R7.
- Files: `crates/ardia-app/src/control_ops/challenge.rs`, `spec/control-socket.md`.
- Approach: Ardia counts only what it sees: a trusted `tabs.click` or CDP input on a tab with an open challenge, and a `challenge.cleared` that follows; `solve.py` logs the rounds themselves. Document `pageBox`, the loop, the drag and the fallback in the socket spec.
- Test scenarios:
  - A click on a tab with an open challenge counts one agent action, and the clear that follows counts one solve (asserted with `counts::take`, as the existing telemetry tests do).
  - A challenge that ends by handoff counts no solve, and `solve.py`'s log holds the rounds.
- Verification: the test reads the counts with `counts::take`; `solve.py`'s log holds the rounds.

## Verification Contract

| Check | Command | Applies to |
| --- | --- | --- |
| Format, lint, clippy and touched tests | `scripts/gpui-checks.sh --touched fmt lint clippy test` | all units |
| Page-space geometry | `cargo test -p ardia-app --test integration challenge` | U1 |
| Trusted input and hit test | `cargo test -p ardia-app --test integration socket_methods` | U2, U3 |
| Boundaries and conventions | `node --test apps/browser/src/boundaries.test.mjs` and `node apps/browser/src/conventions.test.mjs` | U1, U6 |
| Live matrix | `scripts/proof/challenge-path/solve.py` against the five demos, display captured | U3, U4, U5 |

A provider counts as solved only when a live `tabs.challenge` answers `state: "solved"` after the model's actions, with a capture and the action list.

## Definition of Done

- `tabs.challenge` reports `pageBox` and the deciding frame, and a test proves the offset for a nested frame.
- A live Turnstile run and a live reCAPTCHA v2 grid reach `solved` through model-chosen actions, with captures and the action list in the report.
- hCaptcha and GeeTest each have a live result, solved or a recorded reason; Arkose has one attempt or a not-run reason.
- A failed solve falls back to `tabs.handoff` and ends with the person's outcome.
- The spec documents the loop, the geometry, the drag decision and the fallback; counts exist; `gpui-checks`, boundaries and conventions pass.
