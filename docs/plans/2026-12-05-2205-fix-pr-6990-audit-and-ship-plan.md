---
title: PR 6990 Audit and Ship Plan (tabs.challenge and Aside-Parity Handoff)
type: fix
date: 2026-12-05
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# PR 6990 Audit and Ship Plan

## Goal Capsule

- Objective: get PR #6990 (and its base PR #6818) clean, conflict-free, verified end to end, and ready to review and land in ardia-browser/ardia without shipping scratch files, broken cursor feedback, or uncropped desktop video.
- Means: fix the real bugs uncovered in code audit, strip committed scratch proof scripts and reports from the PR branch, rebase cleanly onto upstream/main, record a clean window-cropped demo clip without private desktop windows, run the untested live proof items (R5-R8), and get CI and Greptile green.
- Authority: repo AGENTS.md, spec/control-socket.md, and Matt's review request on PR #6990.
- Scope boundary: keep the PR strictly on challenge detection and human handoff (no automated CAPTCHA solver or bot-evasion helpers). Web Bot Auth and Private Access Tokens remain deferred to a separate PR2.

## Audit Findings on PR 6990 (head e479e9eb6b)

### Blockers before merge

1. Merge conflicts block all CI build/test runs
   - `challenge-detect` is 91 commits behind `upstream/main` and conflicts in `crates/ardia-ui/src/tests/mod.rs` and `crates/ardia-ui/tests/shots.rs`.
   - Because GitHub marks PR #6990 `CONFLICTING` / `needs-rebase`, zero GPUI build, lint, clippy, or test workflows ran on this head.

2. Stacked-PR tangle with draft PR #6818
   - PR #6990 targets `main` directly while carrying all 7 commits of draft PR #6818 (`handoff-person`, 51 files total).
   - Either close #6818 and make #6990 the single standalone PR (or rebase #6818 first, mark #6818 ready, and set #6990's base branch to `handoff-person` until #6818 lands).

3. Eight scratch proof files committed to the repo
   - `docs/proof/challenge-path-2026-12-05/{REPORT.md, detection.md, environment.md}` and `scripts/proof/challenge-path/{agent-handoff.py, launch.sh, record.sh, run-detection.sh, seed-control.py}` were committed on `challenge-detect`.
   - Neither `docs/proof/` nor `scripts/proof/` exists on `upstream/main`, and `REPORT.md` quotes private chat text and local `~/.ardia-proof/` paths. Remove these from the PR commits (keep locally or summarize in the PR description).

4. No video in PR #6990 (and local clips expose private desktop windows)
   - PR #6990 only embeds 4 static GPUI harness PNGs.
   - Local `~/.ardia-proof/evidence/handoff-turnstile/clip2.mov` (134s, 26 MB) and `clip.mov` (15m, 148 MB) are uncropped 3600x2338 full-desktop captures that expose private T3 Code threads, Slack, LL Mail, and desktop items behind the Ardia window. They must never be uploaded raw.

### Real code bugs and parity gaps found in audit (cross-model reviewed)

5. Ghost cursor on refused clicks and missing cursor for `tabs.click {ref}`
   - Files: `crates/ardia-app/src/control_ops/tab_engine.rs` (`click`, lines 207-240; `input`, line 828) and `spec/control-socket.md` (line 640).
   - `c.note_agent_input(connection, tab, agent_point(&params))` runs before `forward(...)`, so a refused click with x/y still draws a ghost cursor and starts the 1-second echo window.
   - `tabs.click {ref}` does not draw a cursor (`spec/control-socket.md:640` currently documents the cursor for `x`/`y` only), even though `tabs.click` returns `point` in its reply (`tab_engine.rs:1213`).
   - Safe fix: keep recording the echo before dispatch with `point: None` (so the trusted mouse event reaching `person_pressed_page` before the reply cannot fold the card), then set the cursor point from `reply["point"]` only when `clicked: true` (and clear the echo on refusal). Apply the same refused-input guard to `tabs.input` (`tab_engine.rs:828`), and update `spec/control-socket.md:640`. Note: `page_overlays.rs:183` already gates `overlay.cursor` behind `overlay.agent` (held tabs only).

6. `notice_handoff` async activation race
   - Files: `crates/ardia-app/src/control_ops/handoff.rs` (lines 86-93, 125) and `crates/ardia-app/src/handoff.rs` (lines 261-311).
   - `notice_handoff` checks `notifier.app_active()` once synchronously before `ShellEffect::FocusWindow` finishes activating the app, and `post_handoff_notice` never re-checks activation after the async `allows_posts` callback.
   - Fix: do NOT skip notices on `focus: true` (on macOS 14+, cooperative activation from the background often does not bring Ardia to the front, so the notification is needed). Instead, re-check `notifier.app_active() && self.focused_window().as_ref() == Some(window)` inside `post_handoff_notice`, and add a deferred-notifier regression test. Optionally check handoff id match in `open_handoff_notice` (`crates/ardia-app/src/webkit/notifications.rs:1500`) and note single-`NOTICE_ID` replacement behavior in `spec/control-socket.md`.

7. Challenge watcher telemetry, contention, and doc accuracy
   - File: `crates/ardia-app/src/control_ops/challenge.rs`.
   - The 2-second `watch()` loop runs only while a client subscribes to `challenge.shown` or `challenge.cleared` and only on held or `devtools.attach` tabs, but it calls `look()` directly, incrementing `cli_challenge_probes` on every background poll tick.
   - Explicit `tabs.challenge` calls do not check `book.probing`, so an explicit call and a watcher tick on the same tab can open two DevTools sessions concurrently.
   - `watch()` still probes a tab while it is handed off if the agent also holds it, even though the proof script (`agent-handoff.py:127`) had to add `--no-look` to avoid disturbing widgets. Pausing unconditionally during handoff would suppress `challenge.cleared`, so either skip probing while the handoff card is expanded or back off the poll interval during handoff (and document the behavior in `spec/control-socket.md`).
   - Add one RAII drop guard covering both `book.watching` and `book.probing` so task cancellation cannot wedge the watcher.
   - Document Chromium-only behavior (`nopage` on WebKit) and single-level OOPIF solved-token limits in `spec/control-socket.md`. Keep `r.bottom > 0` honeypot filtering (or switch to document coordinates `r.bottom + scrollY > 0` for in-page-only widgets like GeeTest if needed).

8. Unverified requirements from `REPORT.md`
   - Four parity behaviors have not been verified in a live visible app yet:
     - R5: plain click in page folds card without pressing Take over.
     - R6: OS notification when Ardia is behind another app, and clicking notification selects tab and raises window.
     - R7: held-tab accent ring and 2-second click cursor in live app.
     - R8: WebKit page press/key folding the card.

## Cross-Model Review Notes

Reviewed by Claude Opus 5.5 (`claudeAgent / claude-opus-5-5`, picked via `~/.claude/scripts/pick-plan-reviewer.py`). Folded in all valid corrections:
- Kept pre-dispatch echo recording with `point: None` so trusted page input cannot race and fold the card before the `tabs.click` reply arrives.
- Dropped the proposal to skip notices when `focus: true` (macOS 14+ cooperative activation still needs the fallback notice); kept only the async re-check inside `post_handoff_notice`.
- Added explicit `tabs.challenge` vs `book.probing` concurrency check, combined RAII guard for `book.watching` + `book.probing`, preserved `challenge.cleared` tradeoff during handoff, and kept `r.bottom > 0` honeypot safety.
- Adopted PR consolidation recommendation: close draft #6818 pointing to #6990, drop the 2 scratch proof commits, rebase once onto `upstream/main`.

## Ordered Execution Plan

### Unit 1: Consolidate PR topology and clean the branch
- Close draft PR #6818 with a note pointing to #6990 so review and CI happen once on #6990.
- Drop the two scratch proof commits (`884a888bd3`, `e479e9eb6b`) removing the 8 files under `docs/proof/challenge-path-2026-12-05/` and `scripts/proof/challenge-path/` from git history on `challenge-detect`.
- Rebase `challenge-detect` onto `upstream/main` and resolve conflicts in `crates/ardia-ui/src/tests/mod.rs` and `crates/ardia-ui/tests/shots.rs`.

### Unit 2: Fix code audit bugs with regression tests
- `crates/ardia-app/src/control_ops/tab_engine.rs` + `crates/ardia-app/tests/integration/socket_methods.rs` + `spec/control-socket.md`: record echo before dispatch with `point: None`, draw cursor from resolved `reply["point"]` only when `clicked: true` (for both `ref` and `x`/`y` clicks), clear echo on refusal, and apply the same refused-input guard to `tabs.input`.
- `crates/ardia-app/src/handoff.rs` + `crates/ardia-app/src/webkit/notifications.rs`: re-check `app_active() && focused_window() == Some(window)` inside `post_handoff_notice` with a deferred-notifier test, and document single-`NOTICE_ID` replacement in `spec/control-socket.md`.
- `crates/ardia-app/src/control_ops/challenge.rs` + `crates/ardia-app/tests/integration/challenge.rs` + `spec/control-socket.md`: separate explicit `cli_challenge_probes` from background watcher ticks, prevent concurrent `tabs.challenge` + watcher probes on the same tab, add an RAII guard for `book.watching` and `book.probing`, reduce or gate watcher probes while a handoff card is active, and document Chromium-only and OOPIF boundaries.

### Unit 3: Run full checks and verify missing live paths (R5-R8)
- Run `scripts/gpui-checks.sh --touched fmt lint clippy test`, `node --test apps/browser/src/boundaries.test.mjs`, `node apps/browser/src/conventions.test.mjs`, and `cargo test -p ardia-app --test integration challenge` + `socket_methods` + `pin_handoff`.
- In a visible build on a scratch profile:
  - Verify R5 (plain page click folds card on a local test page), R6 (notification when behind another app), R7 (held-tab ring + `tabs.click {ref}` cursor), and R8 (WebKit tab click/key fold on a local WebKit-routed page).
  - For any live CAPTCHA check, Matt completes the widget directly in the visible window (no agent clicking through CAPTCHAs).

### Unit 4: Record a clean, cropped demo video and pass land gates
- Crop and trim a short (~15s) window-only clip (zero desktop/Slack/T3 Code visible) showing `tabs.challenge` -> `tabs.handoff` card -> `Take over` pill -> human completes step -> `Done` -> reply.
- Attach the clean clip to PR #6990, update the PR description, push the rebased branch so GitHub CI runs, get Greptile review to 5/5 (fixing every finding), and add the `land` label when ready.
