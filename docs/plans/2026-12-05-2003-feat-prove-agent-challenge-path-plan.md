---
title: Prove the Agent Challenge Path - Plan
type: feat
date: 2026-12-05
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Prove the Agent Challenge Path

## Goal Capsule

- Objective: a person at Ardia can watch a real bot challenge reach the handoff card, take the page over, solve the widget, press Done, and see the agent's waiting call return `done` with the page's URL and title. Every other claim in the challenge path (live detection per provider, the notification, the tab mark, the cursor, the WebKit fold) carries recorded evidence from that same kind of run.
- Means: run the built app in a visible window on a short scratch profile with control on, drive the agent's side from a socket client, capture the display with `screencapture -v -k -C` plus window stills, and file each request and reply with timestamps beside its capture (KTD1 to KTD5).
- Authority: this plan, `AGENTS.md`, and `.agents/guides/verification.md`. PR #6990's socket contract is unchanged.
- Execution profile: `scripts/proof/challenge-path/` and `docs/proof/challenge-path-2026-12-05/` are committed in their own commit, separate from any product fix; captures stay local under `~/.ardia-proof/evidence/` and go to the PR only with the person's approval, because the repository is public and a display recording shows the desktop.
- Stop conditions: a provider demo page changes or disappears, the person's step is done by a script, or capture permission is missing. Record that case as not run with the reason; never score it as a pass.
- Who finishes: a person performs the person's steps at the visible window; the agent runs every other step and files the report.

## Product Contract

### Summary

The challenge path currently rests on unit and integration tests, one hidden live detection smoke, and PR #6818's five hidden provider runs where the run played the person through `tabs.input`. Nobody has watched the card take over with a person in front of a visible window. This plan produces that missing evidence and closes the gaps around it: the notification, the tab mark, the cursor, and the WebKit fold on a real page.

### Problem Frame

"Does it work" was answered with test names and a hidden run. That is enough to believe the code paths exist, not enough to believe a person meets a useful handover. The parts a person touches are exactly the parts a hidden instance cannot show: whether the card is readable on a real challenge, whether Take over puts them in the page, whether the challenge widget accepts their own input, and whether the agent's held call comes back cleanly.

### Requirements

- R1. A live detection run names the provider, kind, state, frame and box on the real page, and records `tookMs` and the page address. Must-pass: Cloudflare Turnstile and Google reCAPTCHA v2. hCaptcha, GeeTest and Arkose each get one detection row and one handoff attempt.
- R2. The agent's side is a socket client on one connection that calls `tabs.challenge`, then blocks in `tabs.handoff` with a reason, and writes each request and reply with a wall-clock send and receive time to a log. The person never sees this client's terminal as part of the proof.
- R3. In a visible Ardia window, pressing Take over folds the card to the waiting pill, and the client's timestamped log shows no reply arrived before the person's Done.
- R4. The person solves the widget with their own mouse and keys, the page shows the widget's own success, a `tabs.challenge` after the solve reports `state: "solved"`, and pressing Done on the pill ends the held call as `done` with the tab's URL and title.
- R5. With no Take over, the person's first click in the page folds the card the same way, and Done still answers `done`.
- R6. With Ardia behind another app, one notification names the site; clicking it selects the tab first and then raises the window.
- R7. A held tab shows the accent mark on its row and page edge, and the agent's last click point shows as a cursor for about two seconds.
- R8. On a page routed to WebKit, a click and a key each fold the card. If no provider page is routed to WebKit, a local WebKit-routed page stands in and is labelled as a stand-in.
- R9. Every case files a display recording or stills plus the exact request and reply. A case with no capture or no reply is not a pass.
- R10. Ardia never answers the challenge: the capture shows the person's own input and the page's own success. The agent client sends no `tabs.input` or `tabs.click` between the handoff call and its reply, and its call log proves it. The instance launches with no `ARDIA_TEST` and no `ARDIA_TEST_INPUT`.

### Success Criteria

- Turnstile and reCAPTCHA pass R1 to R4 with a person at the window, and R5 is proven on one provider.
- hCaptcha, GeeTest and Arkose each have a detection row and one handoff attempt; a widget that never renders is not run, with the reason.
- R6, R7 and R8 each have one documented pass.
- The report has one row per case with pass, fail or not run, and a reason for every non-pass.
- The evidence survives a skeptic: a display capture where the cursor, the card, the widget's success and the Done press are all visible, with the menu-bar clock, plus the agent's raw reply and its timestamps.

### Scope Boundaries

- Out: Web Bot Auth, Private Access Tokens, new providers, engine changes, and any redesign of the card or pill.
- Out: hidden-instance evidence as proof of R3 to R8. Hidden runs may only support R1 detection. A background instance refuses `tabs.handoff` unless an `ARDIA_TEST` `controlHandoff` key lifts that refusal, and it fakes `isActive`, so it can neither host a real person nor post a real notice.
- Out: scripted input. The client sends no `tabs.input` or `tabs.click` while a handoff waits, and a case that did is not a pass.
- Out: publishing captures without the person's approval; the repository is public and a display capture shows the desktop.
- Deferred to follow-up work: a second person repeating the Turnstile case, and any provider whose demo page moves.

### Dependencies

- PR #6990's branch built into a bundle with `scripts/build-gpui-macos.sh`.
- Screen Recording permission for the capture tool on this Mac.
- Real network access to the provider demos.

### Key Decisions

- KD1. Visible window on a short scratch profile, not a hidden instance. Governs R2 to R6; a hidden instance cannot show the card in front of a person.
- KD2. The person's steps are unscripted. Governs R4, R5, R10; scripted input would repeat PR #6818's weakness.
- KD3. Evidence is a `screencapture -v -k -C` display recording plus stills, not the in-app frame tap. Governs R9; the frame tap misses page content.
- KD4. Turnstile and reCAPTCHA are the must-pass handoff providers; hCaptcha, GeeTest and Arkose each get one handoff attempt after their detection row. Governs R1.
- KD5. A real provider page is routed to WebKit first for the fold case; a labelled local stand-in is used only if that page will not load. Governs R8.
- KD6. A small fix is in scope when a case exposes one; a fix that changes the socket contract stops the run for a new plan. Governs R1 to R9.

## Planning Contract

### Key Technical Decisions

- KTD1. Seed `~/.ardia-proof/data/session.json` with `settings.cliControl: true` and `onboarding.json` before the first launch, following `scripts/release/token-smoke.sh`, then launch with `open -g -n --env ARDIA_DATA_DIR=... <bundle>` and no `ARDIA_BACKGROUND`. No `ARDIA_TEST` and no `ARDIA_TEST_INPUT`. Raise the window with cua-driver `bring_to_front` only when a person step begins, and confirm with `lsappinfo front`. Rationale: the control socket is off by default, a scratch instance admits a same-user client without the doorbell, onboarding can cover the first window, and no test-only window `input` method exists. The socket path limit is 100 bytes (`MAX_SOCKET_PATH`); a short `mktemp` dir under `/tmp` works and a long `$TMPDIR` path does not.
- KTD2. The agent client speaks newline-delimited JSON on one connection, matches replies by request id, timestamps every send and receive, and uses a 630 second timeout for `tabs.handoff`, so it outlives the app's own 610 second ceiling (the 600 requested plus a 10 second reserve) and the reply cannot turn into `closed`. It takes the tab id from `tabs.list`, verifies the challenge with `tabs.challenge`, then blocks in `tabs.handoff` and writes the reply to a file. Rationale: `ardia call` exits with the connection, and closing the connection ends the handoff as `closed`. Follows the pending-map shape in `scripts/benchmarks/desktop/gpui-driver.mjs`.
- KTD3. Capture with `screencapture -v -k -C <file.mov>`, which records the display with the cursor and marks each real click, then take `screencapture -l <windowID> -o` stills under `timeout 20`. Record the display, not only the window, so a notification banner and the frontmost app are in frame and the menu-bar clock dates the clip. `agent-capture` is an alternative recorder, not a dependency. The repo's SCK probe is not a recorder: it prints per-frame colour counts and writes no movie.
- KTD4. Run the visible cases under `scripts/agent/locked pointer`, gated with `&&`, and announce the lock before starting. No cua-driver click or keystroke during a person step; cua-driver may only raise the window before the step. Rationale: a stray pointer or focus change corrupts the person's step.
- KTD5. Route a real provider page to WebKit first for the fold case by seeding `settings.websiteEngines` with `"https://nopecha.com": "webkit"` (or the reCAPTCHA host), with the engine mode left Automatic; the rule does nothing in a single-engine mode. Hold the tab only after it has landed on the WebKit page, because a hold pins the current engine. Fall back to a labelled local page on `http://127.0.0.1:<port>` only if the provider page will not load. Rationale: `tabs.challenge` is Chromium-only, so a WebKit provider page proves the fold and not detection.
- KTD6. Detection is timed by the client and reported from the reply's `tookMs`, not by a stopwatch in the report. Rationale: the reply is the artifact.
- KTD7. If a case fails, the fix is the smallest change that makes the case pass, with a regression test at the same seam, then the failing case is rerun and both runs kept. A challenge probe can disturb a widget that reacts to an attached debugger, so a failed solve is first rerun on a fresh tab with no prior `tabs.challenge`, and that rerun decides whether the product or the probe caused it. Rationale: the proof is only believable if a fix is visible in the history rather than folded into the first capture.
- KTD8. A case passes only when the capture, the reply with timestamps, and the report row agree: no reply arrived before Done, and the client's request time falls inside the recorded span. Rationale: a display capture alone cannot show a pending socket call, and PR #6818's weakness was exactly an unattributed person's side.

### High-Level Technical Design

```mermaid
sequenceDiagram
  participant Script as Agent client
  participant App as Ardia (visible)
  participant Person
  participant Page as Challenge page
  Script->>App: tabs.challenge {tab}
  App-->>Script: present, provider, kind, frame, box, tookMs
  Script->>App: tabs.handoff {tab, reason, seconds}
  App-->>Person: card over the page
  Person->>App: Take over
  App-->>Person: waiting pill; reply still pending
  Person->>Page: solve the widget with mouse and keys
  Page-->>Person: widget shows success
  Person->>App: Done
  App-->>Script: {outcome: done, url, title}
  Script->>Script: write reply JSON beside the recording
```

### Assumptions

- The Mac can grant Screen Recording once to whichever process runs the recorder (a terminal or the T3 host), for the whole run.
- The provider demos keep their current challenge widgets for the duration of the run.
- A person is available at the window for the Turnstile and reCAPTCHA cases in one sitting; the other cases can reuse the same sitting.

### Sequencing

U1 prepares launch, seed and recorder. U2 establishes detection evidence. U3 to U5 are the person-in-the-loop core and must run in one sitting, Turnstile first. U6 to U8 reuse the same launched instance where possible. U9 writes the report. U10 runs only if a case fails.

## Implementation Units

| U-ID | Title | Files touched | Depends on |
| --- | --- | --- | --- |
| U1 | Launch, seed and record | `scripts/proof/challenge-path/{launch.sh, seed-control.py, record.sh}`, `docs/proof/challenge-path-2026-12-05/environment.md` | none |
| U2 | Live detection matrix | `scripts/proof/challenge-path/run-detection.sh`, `.../detection.md` | U1 |
| U3 | Turnstile person handoff | `.../agent-handoff.py`, evidence folder | U1, U2 |
| U4 | reCAPTCHA person handoff | evidence folder | U3 |
| U5 | Fold on the person's first page click | evidence folder | U3 |
| U6 | Notification behind another app | evidence folder | U1 |
| U7 | Tab mark and agent cursor | evidence folder | U1 |
| U8 | WebKit fold on a real page | evidence folder, scratch `session.json` | U1 |
| U9 | Evidence report | `.../REPORT.md` | U2 to U8 |
| U10 | Fix loop for a failed case | code and tests as needed | a failing case |

### U1. Launch and seed the proof instance

- Goal: one command starts a visible Ardia on a scratch profile with control on, and a recorder that produces a real movie.
- Requirements: R2, R10.
- Files: `scripts/proof/challenge-path/launch.sh`, `scripts/proof/challenge-path/seed-control.py`, `scripts/proof/challenge-path/record.sh`, `docs/proof/challenge-path-2026-12-05/environment.md`.
- Approach: build once with `scripts/build-gpui-macos.sh --out ~/.ardia-proof/app`. Before the first launch, write `~/.ardia-proof/data/session.json` with `settings.cliControl: true` and `onboarding.json` completed, then launch with `open -g -n --env ARDIA_DATA_DIR=...` and no `ARDIA_TEST` or `ARDIA_TEST_INPUT`. Wait for `tabs.list`. Record the bundle path, bundle id `dev.ardia.browser`, data dir, commit, app version and the recorder's start time.
- Patterns to follow: `.agents/guides/verification.md` launch contract; `scripts/release/token-smoke.sh` for the session and onboarding seed; `scripts/agent/config_matrix/live.py` for visible launch and `lsappinfo front`.
- Test scenarios:
  - A scratch dir under a long `$TMPDIR` path is shown to break the 100-byte socket path, and a short `mktemp` dir under `/tmp` is shown to work.
  - After the seed, `tabs.list` answers on the first launch and `settings` reports `cliControl` on.
  - `lsappinfo front` does not name the freshly launched app until it is deliberately raised.
  - `screencapture -v -k -C` writes a playable movie whose first frame shows the app's window.
- Verification: `tabs.list` answers; the movie decodes; `environment.md` records each fact.

### U2. Live detection matrix

- Goal: detection evidence for the five providers, with the challenge visible on screen.
- Requirements: R1, R9.
- Files: `scripts/proof/challenge-path/run-detection.sh`, `docs/proof/challenge-path-2026-12-05/detection.md`, local stills under `~/.ardia-proof/evidence/detection/`.
- Approach: for each page, navigate the tab, wait for load, take one still of the page, call `tabs.challenge`, save the reply JSON, and record provider, kind, frame, box, `tookMs`, and whether the page's widget is visibly on screen. Five addresses: Turnstile at `nopecha.com/demo/turnstile`, reCAPTCHA v2 at `google.com/recaptcha/api2/demo`, hCaptcha at `accounts.hcaptcha.com/demo`, GeeTest at `geetest.com/en/adaptive-captcha-demo`, Arkose at `arkoselabs.com/demo/`. A Cloudflare managed interstitial page is a sixth row when one is reachable. All detection runs on Chromium tabs; a WebKit tab answers `nopage` by design.
- Patterns to follow: `spec/control-socket.md` Seeing a bot challenge; the detection matrix in `docs/plans/2026-12-05-1420-feat-agent-challenge-handling-plan.md`.
- Test scenarios:
  - Turnstile and reCAPTCHA answer `present: true` with the matching provider and a frame, under 1500 ms.
  - A plain page answers `present: false` with `reason: null`, under 1500 ms.
  - Ten back to back probes on one challenge page answer without a session-cap refusal.
- Verification: `detection.md` has one row per provider with the reply and a still; every non-pass names the reason.

### U3. Person takes over and finishes a Turnstile challenge

- Goal: the core proof. A person takes over, solves, and Done releases the agent.
- Requirements: R2, R3, R4, R10.
- Files: `scripts/proof/challenge-path/agent-handoff.py`, local evidence under `~/.ardia-proof/evidence/handoff-turnstile/`.
- Approach: the client subscribes to `challenge.shown` and `challenge.cleared` first, confirms `state: "open"` with `tabs.challenge`, begins `tabs.handoff` with a human reason and 600 seconds, and waits on the same connection. Between the handoff and the reply the client sends no `tabs.input` or `tabs.click`. The person presses Take over, solves Turnstile, presses Done on the pill. The run records the display with `screencapture -v -k -C` and saves stills at card, pill, success and Done, the reply JSON, the event log and a timeline with the client's send times and the recorder's start time. After Done, a `tabs.challenge` must answer `state: "solved"` and the event log must show one `challenge.cleared`. If the nopecha widget clears before any person input, the case is recorded as "no person step needed", not a pass, and a local page using Cloudflare's forced-interactive test sitekey `3x00000000000000000000FF` becomes the interactive Turnstile case. The case fails if the call did not return `done`, if a reply arrived before Done, or if any person step came from a script.
- Execution note: the person's actions are the point; do not pre-click the widget or pre-fill anything.
- Patterns to follow: `spec/control-socket.md` Handing a tab to the person; the socket client shape in `scripts/benchmarks/desktop/gpui-driver.mjs`.
- Test scenarios:
  - The client's log shows `tabs.handoff` sent before Take over and its reply received only after Done, with `waitedMs` consistent with the timestamps.
  - The capture shows the card before Take over and the pill after, with the menu-bar clock spanning the whole step.
  - The page shows Turnstile's own success, and `tabs.challenge` after Done answers `state: "solved"`.
  - The event log shows `challenge.shown` once after the first probe and `challenge.cleared` once after the solved probe.
  - A second run where the person presses Cancel answers `cancelled` and leaves the tab usable.
- Verification: the movie, four stills, the reply and event logs, and `timeline.md` are in the case folder.

### U4. Person finishes a reCAPTCHA challenge

- Goal: the second must-pass provider proves the same flow is not Turnstile-specific.
- Requirements: R3, R4, R10.
- Files: local evidence under `~/.ardia-proof/evidence/handoff-recaptcha/`.
- Approach: same client and capture as U3 against the reCAPTCHA v2 demo. The person ticks and completes the grid; before any form submit, `tabs.challenge` must answer `state: "solved"`; the person then presses the demo's Submit so Google's own "Verification Success" page appears, and finally presses Done. If the page refuses the robot check, the case is recorded as failed with the page's message, and the next case still runs.
- Test scenarios:
  - The reply is `done` with the demo page's URL.
  - `tabs.challenge` reports `state: "solved"` after the widget completes and before Submit.
  - The capture shows the person's grid selections, the green check, the server's "Verification Success" page and Done.
- Verification: same evidence set as U3.

### U5. Fold on the person's first page click

- Goal: prove the no-Take-over path on a real page.
- Requirements: R5.
- Files: local evidence under `~/.ardia-proof/evidence/fold-on-page-click/`.
- Approach: begin a second handoff on the same provider page; the person clicks once in a blank area of the main page, then once on the widget, and the run records which click folded the card; the person then presses Done on the pill. If the widget click does not fold, that is a finding for U10, not a failed case. The echo check runs on its own handoff on a Chromium page: the agent's `tabs.click` lands outside the widget box, the client log records the gap, and the person clicks more than one second later so `AGENT_ECHO` cannot swallow it.
- Test scenarios:
  - A click in a blank page area folds the card and the held call still returns `done`.
  - A click inside the provider's iframe is recorded as folds or does not fold, with the answer noted.
  - An agent click outside the widget does not fold the card, and the person's click more than a second later does.
- Verification: capture and reply for each of the three runs; the echo run's still shows the card still open before the person's click.

### U6. Notification behind another app

- Goal: a person learns of the handoff when Ardia is not in front.
- Requirements: R6.
- Files: local evidence under `~/.ardia-proof/evidence/notification/`.
- Approach: grant notification permission once for the bundle id `dev.ardia.browser` in System Settings, Notifications, since a handoff never asks and a NotDetermined status posts nothing; note that every dev build shares that grant. Put a neutral app in front and Ardia behind it, call `tabs.handoff` with `focus: false` so the notice decision is deterministic, and capture the display, not the window, because a covered window stops drawing. Click the banner, capture Ardia raised with the handoff's tab, and answer the handoff. For the replace check, start a second handoff on a second tab with `focus: false`, because the first tab is still held; the shared notice id replaces the text.
- Test scenarios:
  - Exactly one notification names the site; a second handoff on another tab replaces its text.
  - Clicking the notification leaves the handoff's tab selected and Ardia raised; the order is left to the existing unit test, and the capture proves the end state.
  - An active, focused Ardia posts nothing.
- Verification: a still of the banner and a display capture of the click; the reply ends as `done` or `cancelled` as the person chose.

### U7. Tab mark and agent cursor

- Goal: a person can see which tab an agent drives and where it last acted.
- Requirements: R7.
- Files: local evidence under `~/.ardia-proof/evidence/mark-and-cursor/`.
- Approach: hold the tab after it has landed on the provider page, with `tabs.hold {session, tabs, untilDisconnect: true}`; the mark and cursor only draw while the tab is held. Call `tabs.click` at a known point, and capture with the display recorder or stills the row mark, the page edge and the cursor at once, one second, three seconds, and after `tabs.release`.
- Test scenarios:
  - The mark shows on the row and page edge while held, and is gone after release.
  - The cursor shows at the clicked point and has faded by the three-second still.
  - `tabs.list` omits a private tab and `tabs.hold` on its id is refused, so a private tab never reaches the mark.
- Verification: the four stills or frame grabs, plus the `tabs.hold`, `tabs.click` and `tabs.release` replies.

### U8. WebKit fold on a real page

- Goal: the app-level WebKit input path is proven on a real WebKit view.
- Requirements: R8.
- Files: local evidence under `~/.ardia-proof/evidence/webkit-fold/`, plus the scratch `session.json` engine seed.
- Approach: route a real provider page to WebKit by seeding `settings.websiteEngines` with `"https://nopecha.com": "webkit"` and leaving the engine mode Automatic; open the page, confirm the tab is on WebKit, then call `tabs.handoff`. The person clicks the page once, and the run repeats with a keystroke in an input. No agent `tabs.click` echo runs here, because `tabs.click` needs a Chromium engine tab and would answer "no page open" on WebKit; the echo case lives in U5. If the provider page will not load on WebKit, fall back to a labelled local page on `http://127.0.0.1:<port>` and say so; `tabs.challenge` cannot see a WebKit tab, so detection is not expected there.
- Test scenarios:
  - A mouse press in the WebKit page folds the card.
  - A key press in the WebKit page folds the card.
- Verification: a capture of each fold and the reply; `environment.md` names the routed host and engine.

### U9. Evidence report

- Goal: one page a skeptic can read to decide pass or fail.
- Requirements: R9.
- Files: `docs/proof/challenge-path-2026-12-05/REPORT.md`.
- Approach: a table of cases with pass, fail or not run, the provider, the person's actions, the reply summary, and where the capture lives (`~/.ardia-proof/evidence/<case>/`, uploaded only with approval). Include the environment, the build commit, and a "what this does not prove" section that names at least: the person's real profile is not exercised (scratch profile, mock keychain, no test hooks enabled), the scratch instance admits a same-user client without the approval step, and a stand-in page when one was used. Reply JSON is small, so paste the key fields into the report and keep the raw file beside the captures.
- Test scenarios:
  - Every case row names a capture and a reply file that exist on disk.
  - No non-pass lacks a reason.
- Verification: the report reads standalone; the linked files exist.

### U10. Fix loop for a failed case

- Goal: a failure becomes a fix and a rerun, not a footnote.
- Requirements: R1 to R9.
- Files: the unit's own files plus `crates/ardia-app/` or `crates/ardia-ui/` as the fix requires.
- Approach: reproduce the failure, fix the smallest cause, add a regression test at the failing seam, rerun the case on a fresh launch, and keep both the failing and passing captures. A failed solve is first rerun on a fresh tab with no prior `tabs.challenge`, to separate a widget that reacts to an attached debugger from a product bug. A socket-contract change stops the run for a new plan.
- Execution note: test-first where a unit test can express the failure; otherwise a scripted reproduction before the fix.
- Test scenarios:
  - The new regression test fails without the fix and passes with it.
- Verification: `scripts/gpui-checks.sh --touched fmt lint clippy test` passes, and the rerun case passes with a capture.

## Verification Contract

| Check | Command | Applies to |
| --- | --- | --- |
| The app builds and answers control | `scripts/build-gpui-macos.sh --out ~/.ardia-proof/app` then `ardia call tabs.list --data-dir ~/.ardia-proof/data` | U1 |
| Detection and cache on the real engine | `ardia call tabs.challenge --data-dir ~/.ardia-proof/data --params '{"tab":"<id>"}'` | U2 |
| The socket contract still holds | `cargo test -p ardia-app --test integration challenge` and `cargo test -p ardia-app --test integration socket_methods` | U1 to U8 |
| Card, pill, mark and cursor in the UI | `cargo test -p ardia-ui handoff_card` | U3, U5, U7 |
| WebKit input seam | `cargo test -p ardia-app --test webkit_native` | U8 |
| Repo checks after any code fix | `scripts/gpui-checks.sh --touched fmt lint clippy test` | U10 |
| Evidence completeness | `docs/proof/challenge-path-2026-12-05/REPORT.md` names every case's capture and reply, and both exist | U9 |
| Capture plays and matches its case | `ffprobe` on the movie, plus the client log's request time inside the recorded span | U3 to U8 |

A case counts as proven only when its capture and reply both exist and the report row says pass. Tests alone never substitute for a visible window case.

## Definition of Done

- Turnstile and reCAPTCHA each have a display recording where a person pressed Take over, solved the page themselves, and pressed Done, the reply is `done` with the page's URL and title, and no reply arrived before Done.
- The page-click fold, the notification, the tab mark with cursor, and the WebKit fold each have one case with a capture and a reply.
- `REPORT.md` lists every case as pass, fail or not run, with a reason for each non-pass, and says what the run does not prove.
- Any fix made under U10 has a regression test, a failing run before the fix and a passing rerun after it, and the repo checks pass.
- The temporary proof profile and the WebKit engine seed added for the stand-in page are removed or documented, and no abandoned instrumentation is left in the diff.

## Appendix

### Evidence layout

Captures stay local, per `CONTRIBUTING.md` ("Upload them to the PR; don't commit them"); the text evidence is committed.

```
~/.ardia-proof/
  app/Ardia.app
  data/                      scratch profile, cliControl seeded
  evidence/
    detection/{turnstile.png, turnstile.json, recaptcha.png, recaptcha.json, ...}
    handoff-turnstile/{clip.mov from screencapture -v -k -C, card.png, pill.png, success.png, done.png, reply.json, events.json, timeline.md}
    handoff-recaptcha/...
    fold-on-page-click/...
    notification/...
    mark-and-cursor/...
    webkit-fold/...

docs/proof/challenge-path-2026-12-05/
  environment.md
  detection.md
  REPORT.md
```

### What the hidden smoke already showed

On 2026-12-05 a hidden instance built from `challenge-detect` answered `tabs.challenge` on live pages: Turnstile as `turnstile/checkbox` in 160 ms, reCAPTCHA as `recaptcha/checkbox` with a 304x78 box in 157 ms, a plain page as `present: false` in 156 ms, and ten repeated Turnstile probes in 152 to 157 ms with no session-cap refusal. That covers R1's happy path; it does not cover any person step.
