---
title: Agent Challenge Handling (Aside Parity) - Plan
type: feat
date: 2026-12-05
artifact_contract: ce-unified-plan/v1
product_contract_source: ce-plan-bootstrap
execution: code
---

# Agent Challenge Handling (Aside Parity) - Plan

## Goal Capsule

- Objective: An agent driving an Ardia tab into a bot challenge no longer stalls or guesses. Ardia recognizes the challenge at once, the agent is told what it is, and the person is asked only when a person is genuinely needed. On sites that accept signed agent traffic, the challenge can be avoided.
- Means: detect challenges in the engine, try the sanctioned reduction paths (Web Bot Auth on document navigations, Private Access Tokens where the platform attests) as gated spikes, and give the person a handoff equal to Aside's (KTD1-KTD7).
- Authority: this plan and the repo's `AGENTS.md`. The base browser ships no AI, engine changes join the engine build key, and the repo's checks gate every unit.
- Execution profile: two pull requests. PR1 (U1-U4) is app-only and stacks on handoff PR #6818. PR2 (U5-U8) carries the navigation signer and operator directory as gated spikes, the attestation spike, and the evidence cleanup.
- Stop conditions: a provider's widgets cannot be detected reliably, Cloudflare rejects the signer's directory, or the engine build cannot take the header hook. Stop that unit, record the evidence, and keep the rest.
- Who finishes: `ce-work` builds and verifies both PRs; the person solves any challenge the run still meets.

## Product Contract

### Summary

The browser gains three things. It can see a bot challenge in an agent's tab and tell the agent which provider and kind it is, so the agent hands over immediately instead of clicking into a wall. It can try to earn fewer challenges by signing agent-driven document navigations with Web Bot Auth, behind a switch that stays off until an operator directory is accepted. It can ask the person through a handoff that matches Aside's: a Take over card, a tab that shows an agent owns it, a notification when Ardia is not in front, and a Done that resumes the agent. It does not solve a CAPTCHA for the agent.

### Problem Frame

Models such as Neon and Claude refuse CAPTCHAs at the policy layer. Handoff PR #6818 lets an agent survive one, but every challenge still becomes a human click, even on sites that would admit a signed agent. Aside gets further because its agent clicks, drags and reads the challenge itself, and because the person is pulled in only after that fails. Ardia can reach the same practical result without a solver: reduce the challenges it earns, detect the ones that remain at once, and make the human step one obvious click.

### Key Decisions

- KD1. No automated CAPTCHA solver. The person's input is the answer. (session-settled: user-approved — chosen over Aside's `captcha.click`, `captcha.drag` and `captcha.readText`: a solver is bot-detection evasion and the base browser ships no AI. Governs R1-R14.)
- KD2. Challenge reduction is pursued through the sanctioned identity and attestation paths, but only as a gated spike; detection and handoff are the guaranteed path. Governs R8-R11.
- KD3. Handoff keeps the existing `tabs.handoff` contract; parity work changes what the person sees, never what the agent receives. Governs R5-R7.
- KD4. Signing is off by default and opted in per site, never on for every site an agent visits. Governs R9.

### Requirements

Detecting a challenge

- R1. `tabs.challenge {tab}` answers whether a known bot challenge is present on a tab, with the provider, the kind, the frame, the widget box, and whether it is solved. It answers within 1.5 s and never changes the page: the probe runs in an isolated world.
- R2. Detection covers reCAPTCHA, hCaptcha, Cloudflare Turnstile, Cloudflare's managed interstitial, GeeTest, and Arkose, in the main frame and inside cross-site iframes. An unknown challenge answers `present: false` rather than guessing.
- R3. A tab read the agent already makes names the last challenge seen on that tab, and `subscribe` gets `challenge.shown` and `challenge.cleared` once per transition, so an agent learns of a challenge without polling.
- R4. Detection follows the same eligibility rules as the rest of the socket: private windows, Peek tabs and Ardia's own pages are never probed, and a tab the engine cannot inspect answers `present: false` with a reason.

Handoff parity

- R5. The card offers Take over beside Cancel and Done. Take over moves the person into the page and collapses the card to a small waiting pill that still carries Done and Cancel.
- R6. The first trusted click or keystroke the person makes in the page collapses the card the same way. The handoff call keeps waiting; only Done, Cancel, timeout or closure ends it.
- R7. When a handoff starts while Ardia is not the active app or its window is not the focused one, Ardia posts one notification naming the site. Clicking it selects the tab and then activates the window. An active app with the handoff's window focused posts nothing.

Signed agent traffic

- R8. When an agent holds a tab (a live `tabs.hold` or an open `devtools.attach` session on it) and the site is opted in, Ardia can sign that tab's document navigation with Web Bot Auth: `Signature`, `Signature-Input` and a quoted `Signature-Agent` directory URL, over `@authority` and `signature-agent`, tagged `web-bot-auth`. Redirects are re-signed for the new authority.
- R9. Signing is off by default and opt-in per site, off for private windows and human-only tabs, and fail-open: an unsigned or failed request still loads, and the page never waits on the signer.
- R10. The public key is published at the `Signature-Agent` URL before the first signed request. It is one of a few Ardia operator keys, never a per-install identity: no header may carry a stable per-install identifier. The private key stays in the browser process, is rotatable, and never reaches the network service.

Attestation and attention

- R11. If the engine and macOS can request a Private Access Token, an agent-held tab uses it on a challenge; if either cannot, the tab falls back to detection and handoff with no user-visible change. The result is a recorded go or no-go, not a promised feature.
- R12. A tab an agent holds shows a quiet agent-owned mark, and the agent's last `tabs.input` or `tabs.click` point draws a short-lived cursor, so a person can tell which tab an agent is driving.
- R13. The PR body for #6818 stops implying that an agent solved CAPTCHAs. Its real-challenge evidence says the person solved or interacted, and the five page montage stays only if captioned that way.
- R14. Every new behaviour is counted, documented in the socket and settings specs, and covered by a test at its seam.

### Scope Boundaries

- Automated CAPTCHA solving of any kind, including Aside's click/drag/read helpers, OCR, vision grids, and third-party solver services.
- Stealth, fingerprint spoofing, IP rotation, token farms, and any change to the agent's model or prompt policy.
- Private Access Control Tokens (PACT) until the browser vendors publish a client contract.
- Phone, Linux engine signer, and Windows detection in this plan. Detection reports `unknown` where the engine cannot inspect, and the signer is macOS-first.
- Subresource and fetch signing in this plan; only document navigations are signed.
- Per-install signing keys, a directory that identifies the person, and signing that runs on by default.

### Success Criteria

- On a provider page with a live challenge, `tabs.challenge` names the provider and kind in under 1.5 s in at least 19 of 20 tries, and never blocks the agent's next call.
- An agent that subscribes sees `challenge.shown` before its next `tabs.snapshot` in a scripted run, and one `challenge.cleared` after the person or the widget resolves it.
- Signing and the directory answer a go or no-go: a signed navigation verifies against `sig.ardia.dev`, and Cloudflare either admits it or the plan records the rejection and leaves the switch off.
- No signed header carries a stable per-install identifier; two installs are indistinguishable in `Signature-Input` and `Signature-Agent`.
- A person at the keyboard reaches Done in two actions or fewer: Take over (or a page click) then Done.
- No challenge is solved by Ardia itself in any test.

### Dependencies

- PR #6818 (handoff) lands first; PR1 here stacks on its branch.
- Web Bot Auth needs an engine build with a request-header hook and the engine key.
- Cloudflare's signed-agents program needs an operator identity, a manually submitted directory, and a directory response signed by the operator; a consumer app cannot mint a per-install identity.
- Private Access Tokens need an Apple attester the engine can call. The engine overlay has no trust-token or PAT support today, so U7 is a spike with an expected no-go, not a promised feature.

### Open Questions

- Key custody: a shared operator key compiled into every install is extractable, and a server-side signer sees every signed URL. Which risk does the product accept if Cloudflare accepts the directory at all?
- Does Cloudflare accept an Ardia operator directory for a browser used by many people, or does it require per-operator registration that a consumer browser cannot do?

## Planning Contract

### Key Technical Decisions

- KTD1. Detection runs in the app over a full engine CLI DevTools session, the same `ac_cli_devtools_open {scope: "full"}` session `devtools.attach` uses; the `inspect` scope rejects `Runtime.evaluate` and child sessions. It opens one per probe under a per-call owner, auto-attaches to child frames with `Target.setAutoAttach`, reads `Target.attachedToTarget`, runs the probe in an isolated world per frame with `Runtime.evaluate`, and closes the session. A full session holds the tab visible and counts against the 8-per-owner cap; when an administrator turns DevTools off, `tabs.challenge` answers `present: false` with reason `policy`. This ships on macOS and Linux now, and leaves an engine `ac_cli_challenge` observer as follow-up for Windows. (session-settled: user-approved — chosen over an engine-side detector first: the app path ships without an engine build. Governs R1-R4.)
- KTD2. The probe is data, not a script per provider: a selector table for the six providers plus token/state selectors. A provider change is one table row, and the same table feeds the solved check.
- KTD3. `tabs.challenge` is a read (`mutates: false`) in the tabs family, and the cached result rides on `tabs.get`; events are computed from the cache. No protocol bump: an older command never calls it.
- KTD4. The handoff card's Take over is UI state only. It does not send a socket message, because the agent is already blocked; it changes the card to a pill on Take over or the first trusted input. This keeps the handoff contract untouched.
- KTD5. Web Bot Auth signs document navigations in a `NavigationThrottle` (`WillStartRequest` and `WillRedirectRequest`), not in the network service. The engine's held-tab state comes from `ardiacore::SetCliHeldTabs` through `hold_tabs_for_cli`; a `signed` bit joins `CliHold`, and only held tabs whose site is opted in are signed. The key stays in the browser process, so no key crosses to the network service. Subresources and fetches stay unsigned in this plan.
- KTD6. The signature covers `@authority` and `signature-agent` with a one-hour expiry and an operator key id. Only https navigations are signed, and a redirect re-signs for the new `@authority`. A signing error drops the headers and lets the request continue.
- KTD7. The public key directory is one Ardia operator directory at `https://sig.ardia.dev/.well-known/http-message-signatures-directory`, serving a JWKS with a few Ardia-controlled keys and a `http-message-signatures-directory` signature over it. It is submitted to Cloudflare once, by hand. No per-install key and no per-key host.

### Risks & Dependencies

| Risk | Effect | Mitigation or decision |
| --- | --- | --- |
| Provider DOM or frame URLs change | Detection misses a live challenge | Selector table in one place, with the five live-page matrix as the regression check |
| Cloudflare will not accept an operator directory from a consumer browser | Signing reduces nothing | U6 is a go/no-go spike; the switch stays off and detection and handoff remain the product |
| A shared operator key is extractable, a server signer sees every URL | Key custody has no free option | Open question; the plan ships signing off by default and per site, so a wrong choice costs an opt-in, not the default |
| Only document navigations are signed | Some subresource challenges remain | Accepted; navigation is where the managed interstitial and Turnstile appear. Subresource signing is deferred |
| An administrator turns DevTools off | Detection cannot open a session | Answer `present: false` with reason `policy`; handoff still works |
| The engine has no PAT client and the Apple attester may be closed | PAT never ships | U7 is a spike with an explicit no-go outcome; detection and handoff still work |
| Signing discloses an Ardia identity | Privacy concern | One operator identity, no per-install id, off by default and per site, a `spec/privacy.md` row before code lands |
| An agent's input is mistaken for the person's | The card collapses too early | Only trusted page input from the person collapses it; socket `tabs.input` does not |

### High-Level Technical Design

```mermaid
flowchart TB
  A[Agent holds tab] --> B[Engine marks tab CLI-held]
  B --> C{Request from held tab}
  C -->|https| D[WBA signer adds 3 headers]
  D --> E[Origin or Cloudflare verifies]
  E -->|accepted| F[No challenge]
  E -->|challenged| G[Challenge renders]
  C -->|unsigned| G
  G --> H[tabs.challenge probe]
  H --> I[Agent sees provider and kind]
  I --> J[tabs.handoff]
  J --> K[Take over card]
  K --> L[Person solves and presses Done]
  L --> M[Agent resumes with url and title]
```

The two paths meet at a challenge. Signing tries to prevent it; detection names it; handoff resolves it with a person.

### Assumptions

- `NavigationThrottle::SetRequestHeader` works for main-frame and subframe document navigations in this Chromium overlay, including redirects.
- Cloudflare accepts a single Ardia operator directory for a browser used by many people; the spike exists to disprove this cheaply.
- A probe evaluated in each frame can see provider iframes, including cross-site ones, under the same policy as `tabs.snapshot`.
- The existing notification responder can select a tab and activate the window when the notification is clicked.

### Sequencing

U1 and U2 build detection and the agent-visible contract. U3 and U4 build the person's side on top of #6818. U5 builds the navigation signer behind an off switch, U6 stands up the operator directory, then U7 tests attestation, and U8 cleans the evidence. PR1 is shippable without any engine build; PR2 waits for one.

## Implementation Units

### PR1: Detection and handoff parity

Waits on: merge of #6818.

### U1. Challenge detection and the `tabs.challenge` method

- Goal: A read method that names a live bot challenge on a tab, across frames, within 1.5 s.
- Requirements: R1, R2, R4, R14.
- Dependencies: none.
- Files: `crates/ardia-app/src/control_ops/challenge.rs`, `crates/ardia-app/src/control_ops.rs`, `crates/ardia-app/src/control_ops/table.rs`, `crates/ardia-app/src/control_ops/parity.rs`, `crates/ardia-app/tests/integration/challenge.rs`, `spec/control-socket.md`.
- Approach: add a `tabs.challenge` method in the table; open a full engine session on the tab (`ac_cli_devtools_open` with scope `full`, the one `devtools.attach` uses) under a per-call owner, auto-attach to child frames, and for each `Target.attachedToTarget` create an isolated world and evaluate the selector-table probe there, merge hits into one row, and close the session. Private and WebUI frames are skipped, a frame the policy keeps out is named in `skipped`, an administrator-disabled DevTools answers `present: false` with reason `policy`, and a navigation mid-probe answers `stale: true` rather than a wrong provider.
- Patterns to follow: `crates/ardia-app/src/control_ops/devtools.rs` for the full session and attached-target sink, `crates/ardia-app/src/control_ops/devtools_inspect.rs` for the isolated-world command flow, `crates/ardia-app/src/control_ops/handoff.rs` for a tabs-family read.
- Test scenarios:
  - A reCAPTCHA v2 page with the anchor iframe answers `provider: "recaptcha"`, `kind: "checkbox"`, `present: true`, and a frame URL.
  - Filling `g-recaptcha-response` answers `state: "solved"` while the widget still renders.
  - hCaptcha, Turnstile, Cloudflare interstitial, GeeTest and Arkose pages each answer their provider and kind.
  - A page with no challenge answers `present: false` in under 1.5 s without a session left open.
  - A reCAPTCHA inside a cross-site iframe is found through its child session.
  - A private tab answers `no_window`; a `chrome://` tab answers `present: false` with `skipped: ["webui"]`.
  - A navigation during the probe answers `stale: true`, never a provider from the old document.
  - Two probes on one tab do not leak sessions or busy flags; the full session closes after each probe.
  - With DevTools policy off, the answer is `present: false` and reason `policy`.
  - A page script cannot see the probe world or fake a provider; a spoofed `g-recaptcha-response` on the page is still read as solved, the widget selectors decide `present`.
- Verification: the method answers the matrix above through the real control socket; no engine process is left attached after the call.

### U2. Challenge state on tab reads and events

- Goal: The agent sees a challenge in the reads it already makes, and one subscription reports appearance and clearance.
- Requirements: R3, R14.
- Dependencies: U1.
- Files: `crates/ardia-app/src/control_ops/challenge.rs`, `crates/ardia-app/src/control_tabs.rs`, `crates/ardia-app/src/control_events.rs`, `crates/ardia-app/tests/integration/challenge.rs`, `spec/control-socket.md`.
- Approach: cache the last probe per tab in the bridge; include it as `challenge` on `tabs.get` and tab rows; emit `challenge.shown` when a tab with no challenge gets one and `challenge.cleared` when a solved token or missing widget is seen, at most once per transition. A connection that subscribes to these events starts a 2 s watcher over the tabs it holds or has an inspection session on, stopped on unsubscribe or disconnect; a tab with no held or inspected session emits no events. Navigation clears the cache.
- Patterns to follow: `crates/ardia-app/src/control_events.rs` for event delivery, `crates/ardia-app/src/control_ops/handoff.rs` for the tabs-family cache.
- Test scenarios:
  - `tabs.get` after a probe includes provider and state; before a probe `challenge` is null.
  - `challenge.shown` and `challenge.cleared` are accepted by `subscribe`; an unlisted name is still rejected.
  - A subscription gets `challenge.shown` once when the widget appears and not on every read.
  - Solving the widget produces one `challenge.cleared`.
  - A navigation resets the cached challenge and does not emit a second `shown` for the old one.
  - Event URLs follow the same redaction as other tab events.
- Verification: a scripted agent can read the challenge from `tabs.get` and from the event, with no duplicate transitions.

### U3. Take over, auto-collapse and notification

- Goal: The person reaches Done in two actions or fewer, and sees the card even when Ardia is behind another app.
- Requirements: R5, R6, R7, R14.
- Dependencies: none beyond #6818.
- Files: `crates/ardia-ui/src/window/page_overlays.rs`, `crates/ardia-ui/src/host.rs`, `crates/ardia-ui/src/mock.rs`, `crates/ardia-app/src/coordinator.rs`, `crates/ardia-app/src/notifications.rs`, `crates/ardia-app/src/webkit/notifications.rs`, `crates/ardia-ui/src/tests/handoff_card.rs`, `crates/ardia-app/tests/integration/socket_methods.rs`.
- Approach: add Take over to the card; on Take over or the first trusted page input, collapse to a pill with Done and Cancel while the socket call stays blocked. The page-input signal is the engine's `tab.pagePress` event, or a mouse press or key the WebKit page hands on as `WebKitEvent::PersonInput`, ignoring a press the app itself just sent through `tabs.input`. Ask the host whether the app is active (`Notifier::app_active`) and whether the handoff's window is focused; when either is false, post one notification per handoff with the site, and route its click through the existing notification responder so it dispatches `Action::ActivateTab` before `ShellEffect::ActivateNotification`. Respect the existing notification permission and switch; a handoff never raises a permission prompt.
- Patterns to follow: `crates/ardia-ui/src/window/page_overlays.rs` handoff card, `crates/ardia-app/src/events_pump.rs` `tab.pagePress`, `crates/ardia-app/src/notifications.rs` `Notifier`, `crates/ardia-app/src/shell.rs` `ActivateNotification`.
- Test scenarios:
  - Take over collapses the card and keeps Done and Cancel reachable.
  - A trusted click in the page collapses the card the same way.
  - Done after collapse still answers `done`; Cancel answers `cancelled`.
  - A focused window posts no notification; a background window posts exactly one.
  - With notifications off or permission denied, the handoff still works and posts nothing.
  - A second handoff replaces the notification text rather than stacking.
  - The card never collapses on the agent's `tabs.input` while the person has not acted.
- Verification: a GPUI test drives Take over, page click and Done; a socket test with a real coordinator proves the notification count.

### U4. Agent-owned tab mark and input cursor

- Goal: A person can see which tab an agent is driving, and where it just acted.
- Requirements: R12, R14.
- Dependencies: none beyond #6818.
- Files: `crates/ardia-ui/src/sidebar/tab_row.rs`, `crates/ardia-ui/src/window/page_overlays.rs`, `crates/ardia-ui/src/host.rs`, `crates/ardia-ui/src/mock.rs`, `crates/ardia-app/src/control_tabs.rs`, `crates/ardia-app/src/coordinator.rs`, `crates/ardia-ui/src/tests/handoff_card.rs`.
- Approach: expose the set of CLI-held tabs to the UI as host data; draw a quiet accent ring on the tab row and pane edge; on `tabs.input` or `tabs.click`, draw a small cursor at the agent's point for two seconds and clear it on disconnect.
- Patterns to follow: `crates/ardia-ui/src/window/page_overlays.rs` control pill, `crates/ardia-ui/src/sidebar/tab_row.rs` tab states, `crates/ardia-app/src/control_tabs.rs` `HeldTab`/`held_by_cli`.
- Test scenarios:
  - A held tab draws the mark; `tabs.release` removes it.
  - A private tab never draws it.
  - Two held tabs draw two marks; one release leaves the other.
  - An input point draws the cursor, and it disappears after two seconds.
  - A disconnect clears both the mark and the cursor.
- Verification: GPUI bounds show the mark and cursor, and the socket fixture holds and releases a tab.

### PR2: Signed agent traffic and attestation

Waits on: PR1 (merge order only). U5 needs the engine build with the request-header hook before it can start.

### U5. Web Bot Auth signer for agent-held tabs

- Goal: An agent-held tab on an opted-in site can sign its document navigations with an Ardia operator key, behind a switch that stays off until the operator directory is accepted.
- Requirements: R8, R9, R10, R14.
- Dependencies: the engine build with the navigation throttle; the held-tab state already exists in `crates/ardia-app/src/control_tabs.rs` and `hold_tabs_for_cli`.
- Files: `engine/chromium/src/chrome/browser/ardia/ac_web_bot_auth.cc`, `engine/chromium/src/chrome/browser/ardia/ac_web_bot_auth.h`, `engine/chromium/src/chrome/browser/ardia/BUILD.gn`, `crates/ardia-engine/src/lib.rs`, `crates/ardia-engine/src/macos/bridge.mm`, `crates/ardia-app/src/web_bot_auth.rs`, `crates/ardia-app/src/control_holds.rs`, `crates/ardia-app/src/control_ops/setting_schemas.json`, `crates/ardia-app/src/control_ops/settings.rs`, `crates/ardia-app/tests/integration/web_bot_auth.rs`, `spec/config.md`, `spec/privacy.md`, `spec/control-socket.md`.
- Approach: add a `signed` bit to `CliHold`, carried into `ardiacore::SetCliHeldTabs`; add a navigation throttle in `chrome/browser/ardia` that, for a held tab on a site opted in, sets the three headers from an operator Ed25519 key in the browser process. Sign `@authority` and `signature-agent`; one-hour expiry; re-sign on redirect; fail open; never sign private, human-only or unheld tabs. Add the per-site opt-in to settings; default off. The switch stays off until U6's directory is accepted.
- Patterns to follow: `crates/ardia-app/src/control_tabs.rs` for held tabs, `crates/ardia-engine/src/lib.rs` for `hold_tabs_for_cli`, `engine/chromium/src/chrome/browser/ardia/ac_scripts_policy.cc` for a `NavigationThrottle`; there is no request-header hook in the overlay yet, so U5 adds the first one.
- Test scenarios:
  - A held tab's opted-in navigation carries all three headers, and the signature verifies against the operator JWK.
  - An unheld tab carries none; a held tab on a site not opted in carries none.
  - A private tab carries none.
  - A signing failure loads the page with no headers.
  - A request over http carries none.
  - A cross-origin redirect carries a signature for the new authority.
  - Two installs produce the same `keyid` and `Signature-Agent`; no header names the install.
  - The expiry is no more than one hour.
- Verification: a local verifier accepts the headers; a Cloudflare signed-agent check shows the signed request admitted where the unsigned one is challenged.

### U6. Public key directory

- Goal: One Ardia operator directory answers Cloudflare with the public keys and a signed directory document.
- Requirements: R10, R14.
- Dependencies: U5 (for the key and the switch).
- Files: `infra/site/signature-agent.ts`, `infra/site/hexclave.deploy.ts`, `infra/site/nginx.conf`, `crates/ardia-app/src/web_bot_auth.rs`, `crates/ardia-app/tests/integration/web_bot_auth.rs`, `spec/control-socket.md`.
- Approach: serve one JWKS with a few Ardia-controlled keys at `https://sig.ardia.dev/.well-known/http-message-signatures-directory`, plus the `http-message-signatures-directory` signature over it; submit the URL to Cloudflare by hand; rotate by adding a key before removing the old one. After Cloudflare accepts it, allow the per-site switch to turn on.
- Patterns to follow: `infra/site` deployment and `apps/site` static well-known files.
- Test scenarios:
  - The directory serves a JWKS and a directory signature that verifies with the operator key.
  - A rotated key serves both keys during overlap and only the new one after.
  - A revoked key stops resolving.
  - The directory holds no install id and no per-user key.
  - Cloudflare's submission is refused or accepted, and the result is recorded.
- Verification: `curl` against the deployed well-known path returns the JWK; Cloudflare's fetcher can read it.

### U7. Private Access Tokens feasibility spike

- Goal: A go/no-go answer on whether this engine and macOS can request a Private Access Token, with a small working path if they can.
- Requirements: R11, R14.
- Dependencies: U5.
- Files: `crates/ardia-app/src/private_access_tokens.rs`, `crates/ardia-app/tests/integration/private_access_tokens.rs`, `spec/control-socket.md`.
- Approach: attempt a token request through the engine on a Cloudflare challenge in a hidden instance; if the engine cannot call the Apple attester, record the no-go with the failing call; if it can, attach the token to the challenge request and measure the challenge outcome.
- Patterns to follow: engine secret/attestation calls such as `read_devtools_endpoint` for plumbing.
- Test scenarios:
  - With no attester, the challenge page still renders and handoff works.
  - With a stubbed attester, a token is attached once and not retried on failure.
  - A private tab never requests a token.
  - The token path is off when the spike is off.
- Verification: one recorded run against a Cloudflare challenge, with the observed outcome and the attester call that decided it.

### U8. Docs, telemetry and the handoff evidence

- Goal: The new behaviour is documented and counted, and #6818 no longer reads as an agent solving CAPTCHAs.
- Requirements: R13, R14.
- Dependencies: U1-U7.
- Files: `spec/control-socket.md`, `spec/automation.md`, `spec/cli.md`, `crates/ardia-ui/src/settings/whats_sent.json`, `crates/ardia-app/src/telemetry.rs`, `crates/ardia-app/src/engine_cli_counts.rs`.
- Approach: document `tabs.challenge`, its events and the signing setting; add counts for detection, take-over, notifications, signed and failed signatures, and PAT outcomes; rewrite the #6818 verification section so the five real pages are described as person-driven, and keep the montage only with that caption.
- Patterns to follow: `crates/ardia-app/src/handoff.rs` counts and `spec/control-socket.md` handoff section.
- Test scenarios:
  - The methods catalogue lists `tabs.challenge` with a closed schema and the correct family.
  - What's sent lists each new count.
  - The PR body says no model solved a challenge.
  - The detection events and the signing setting are in the socket and automation docs.
- Verification: `methods` shows the method; the docs match the schema; the PR body reads correctly.

## Verification Contract

| Check | Command | Applies to |
| --- | --- | --- |
| Format, lint, clippy and the touched GPUI tests | `scripts/gpui-checks.sh --touched fmt lint clippy test` | all units |
| Detection matrix over the real socket | `cargo test -p ardia-app --test integration challenge` | U1, U2 |
| Handoff card, Take over and collapse | `cargo test -p ardia-ui handoff_card` | U3, U4 |
| Socket handoff contract and notification count | `cargo test -p ardia-app --test integration socket_methods` | U3 |
| Web Bot Auth verifier | `cargo test -p ardia-app --test integration web_bot_auth` | U5, U6 |
| Privacy row | `spec/privacy.md` lists the signer headers and directory host | U5 |
| Operator directory shape | `curl -s https://sig.ardia.dev/.well-known/http-message-signatures-directory` | U6 |
| Real-provider smoke | hidden instance over the five live pages in `spec/control-socket.md` | U1-U3 |
| Cloudflare signed-agent check | a Cloudflare-protected page with signing off then on | U5, U6 |
| Attestation outcome | one hidden-instance run against a Cloudflare challenge | U7 |

The detection matrix must run on the same five live pages used for the handoff evidence: Google reCAPTCHA, hCaptcha, Cloudflare Turnstile, GeeTest, and a Cloudflare managed interstitial. A page behind Cloudflare counts as detected only when the interstitial itself is named.

## Definition of Done

- `tabs.challenge` answers the provider matrix, including cross-site frames, within 1.5 s, and leaves no session behind.
- The agent sees `challenge` on a tab read and one `challenge.shown` / `challenge.cleared` pair per transition.
- Take over, the first trusted page input, and Done work on a real card; a background window posts one notification and a focused one posts none.
- A held tab carries a visible agent mark and a short-lived input cursor; release and disconnect clear both.
- A held tab on an opted-in site signs its https document navigation and redirects; unheld, private, human-only and non-opted-in tabs carry none; a signing failure still loads the page.
- Two installs send the same operator key id and directory; no header carries a per-install id.
- The operator directory serves its keys and a verifiable directory signature, and Cloudflare's accept or reject is recorded.
- The WBA spike records a go or no-go against Cloudflare, and the PAT spike records a go or no-go with the attesting call that decided it.
- The docs and counts match the shipped methods; #6818's verification section no longer implies an agent solved a challenge.
- No solver, stealth or token-farm code exists in the diff; abandoned probe or signer experiments are removed before the PR is declared done.
