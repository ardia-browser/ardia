# AGENTS.md

Ardia is a browser for macOS, Windows, Linux, iOS and Android: GPUI/Rust desktop app (`crates/`), ArdiaCore Chromium framework (`engine/`), native phone apps (`apps/ios/`, `apps/android/`), and shared Rust cores (`crates/`).

Loaded every session; keep universal rules here and read the area guide or nearest nested `AGENTS.md` before working there. Explicit instructions from the person driving the session override workflow defaults.

## The Owner's Golden Rules

The owner's own words:

1. never trade reliability for memory
2. never lose a feature in a rewrite
3. never change what a key does without asking me
4. never hide a main button without asking me
5. never change how the sidebar looks without asking me

These rules are for changes after 0.2.53-nightly.5. What that nightly already does stays as it is.

- "me" is the owner of Ardia personally, not whoever is driving the session.
- Only the owner can change or remove a rule.
- Under rules 3, 4 and 5, an agent asks the owner in chat and waits for their answer.

**Open questions.** The owner hasn't answered these yet. An agent who meets one asks the owner:

- Rule 1: does it cover sleeping tabs, or only freezes and crashes?
- Rule 2: do motion and speed count as features? Can something be left out if the owner agrees first?
- Rule 3: does it cover a key whose result changes because something else did, such as the order of the command bar? Clicks and gestures too?
- Rule 4: which buttons are main buttons?
- Rule 5: does "looks" include motion?

## Hard Rules

- **No comments in code**, in any source, script or config file. Only tool-read directives stay: shebangs, license headers, compiler, linter and type directives, and a script's `--help` header (`.agents/guides/conventions.md`). Put the "why" in the commit message. A deliberate choice that looks like a bug also gets one line, with its PR number, in the nearest `README.md` or `AGENTS.md`.
- **Never steal focus or touch user data.** Launch test builds only as hidden instances (`open -g -n --env ARDIA_BACKGROUND=1 --env ARDIA_DATA_DIR=<short scratch dir under ~> ...`). What a hidden instance can't show (activation, key-window changes, native menus, alerts, open and save panels) is filmed from a visible scratch copy under `scripts/dev/agent/locked pointer`, on an unlocked test Mac nobody is using. Never touch live profiles, keychain, sync folders, the general pasteboard, `~/Downloads`, `~/Documents` or `~/Desktop`, and never click system permission dialogs. Before launching on a copied profile, delete `Chromium/Singleton*` and `Chromium/ardia-profile-owner` and disable sync (`.agents/guides/verification.md`).
- **Local builds are never required** before a push or a PR: CI runs the full suite. Never start a full local app build, or refuse to push, when the user wants to skip local builds or lacks the toolchain.
- **Engine builds run on Engine CI**, for all six desktop targets; no local Chromium checkout is needed. A fix that belongs in `engine/` is made there, not worked around in UI code. Check patches with `engine/scripts/series-zero-fuzz.py --platform all` (`.agents/guides/engine.md`).
- **AI only through the plugin.** The base browser contains and runs no AI code. AI ships as an opt-in first-party plugin on public extension points. Phone exceptions are in `apps/ios/AGENTS.md`.
- **Keep the CLI backwards compatible**: `ardia` commands and control-socket contracts keep working through aliases or fallbacks, and nightly CLI builds go out under `@nightly`. Errors tell apart Ardia not running, `cliControl` being off, and a protocol or version mismatch, and say how to fix each.
- **Stay on the user's chosen provider and harness.** Keep repo guidance provider-agnostic, and never start another provider's subagents unless the user names that provider or model.
- **No attribution lines** in commits or PR descriptions: no `Co-Authored-By: <agent>`, `Generated with ...` or session links.
- **No unrequested releases or public deploys.** Never publish a release, deploy outside CI or post publicly unless asked. Scheduled and background jobs stop at an open PR.

## Knowledge

- Put reusable rules/gotchas in `.agents/guides/` or the nearest `AGENTS.md`/`README.md`, and maintainer workflows in `.agents/skills/<name>/SKILL.md` (local memory holds only personal hostnames, credentials, preferences).
- Fix root causes in the same PR. Never skip or retry flaky tests; drive time via injected clock and prove under parallel load.
- Fix outdated scripts/docs you hit. Stop for the user only on product, safety, or anti-abuse decisions.

## Every Change

- **Platforms**: fix every affected OS (macOS, Linux, Windows, iOS, Android). Keep logic in shared cores and `#[cfg(target_os = ...)]` in thin adapters; register desktop settings/commands/features in `spec/feature-matrix.json` and silent no-ops in `spec/desktop-stubs/` ([Platform parity](.agents/guides/conventions.md#platform-parity)).
- **Blast radius**: check callers across all 5 platforms, overlapping open PRs, runtime/resource side effects, rollback, and real-hardware proof when OS/GPU/network timing matters ([Blast Radius Check](.agents/guides/git-and-prs.md#blast-radius-check)).
- **Bugs & bug classes**: state in the PR why it happened, why checks missed it, and siblings (fix same-path siblings here, file issues for others). Add/tighten a deterministic check (`tools/lint-rules/`, `tools/checks/invariants/`, conventions/boundaries/contract tests, `counted::guard`). Baselines only shrink.
- **Stateful logic**: verify concurrency, scheduling, pacing, input/gesture/overlay, storage, sync, security, and crypto invariants with Kani, Verus, or exhaustive state-space tests (`.agents/guides/formal-verification.md`).
- **Tests**: when you verify locally, confirm fail-on-revert (`scripts/dev/agent/run --fail-on-revert` also does it on CI); perf changes must beat run-to-run variance via interleaved controls.
- **UI & video**: frequent interactions stay instant (no bounce/overshoot); soft springs/glass only for rare transitions. User-noticeable changes require a real before/after video before review/landing (push first, film while CI runs; `.agents/guides/git-and-prs.md`).
- **UI sign-off**: new/moved visible desktop chrome or Settings controls need `ui-approved` or current-head approval from anyone in `.github/UI_APPROVERS.td` (@mantrakp04, @shivamhwp, @araeyn) (`node .github/land/ui-surface.cjs --diff origin/main...HEAD`). Review proof first; agents never add `ui-approved` unprompted. **Exception:** Golden Rules 3–5 require the owner's own approval ([The Owner's Golden Rules](#the-owners-golden-rules)).
- **Untrusted input & telemetry**: add a row in `tools/checks/security/boundaries.json` for untrusted input. `crates/telemetry` is consent-gated counts/timings/errors only (no URLs, titles, free text).

## Pull Requests

- Close an issue (`Closes #N`); cap at <=300 LOC (excluding tests, docs, generated) or explain why it can't split.
- Use a git worktree (`git worktree add <dir> -b <branch> origin/main`, then `scripts/dev/agent/worktree-setup <dir>`) with `CARGO_TARGET_DIR` under `target/<name>`. Stage only own hunks.
- Required AI review: CodeRabbit (clean Codex on HEAD also accepted) unless a maintainer picks another (`.agents/guides/landing.md#opt-in-holds-and-waivers`). Simplify/split if round 2 finds real bugs or diff >3× first reviewed size; hand to owner after round 5.
- Add `land` only when completely ready; merge by hand once green: `gh pr merge <pr> --squash --match-head-commit <head>`.

## Checks and Runtime

- Rust: `scripts/dev/agent/run -- scripts/check/check.sh --touched fmt lint clippy test`, plus `--ci --runner ubuntu` for `cfg(not(macos))` code. Other agent tools: `.agents/guides/git-and-prs.md#agent-tools`.
- Packages & phones: `node tools/checks/conventions/conventions.test.mjs`, package tests, `tsrs`; build full Swift/Kotlin targets and keep phone parity.
- Shared GitHub API budget: wait with `scripts/dev/agent/land --watch <pr>` or `scripts/dev/agent/ci-status --run <id> --wait`, which share one cache; never poll. Never pipe `git push` through `tail`/`head`, quote zsh globs (`--include='*.rs'`), never kill processes by name.

## Guides & Skills Map

| Area | Path |
| --- | --- |
| Subsystem entry files & invariants (read first) | `spec/code-map.json` |
| Architecture, stack, ArdiaCore map, UX | `.agents/guides/architecture.md` |
| GPUI checks, rendering, AX tree, lldb | `.agents/guides/desktop.md` |
| Formal verification (Kani, Verus, TLA+) | `.agents/guides/formal-verification.md` |
| Chromium Engine CI, patches, tables | `.agents/guides/engine.md` |
| Hidden instances, filming, `cua-driver` | `.agents/guides/verification.md` |
| Multi-OS test lab (macOS, Linux, Win11) | `.agents/guides/test-lab.md` |
| Worktrees, stacked PRs, media, reviews | `.agents/guides/git-and-prs.md` |
| Land gate, waivers, visual proof, shepherd | `.agents/guides/landing.md` |
| Releases, perf gate, deploys, symbols | `.agents/guides/releasing.md` |
| Specs (config, CLI, plugins, privacy) | `spec/` |
| iPhone / Android apps | `apps/ios/AGENTS.md`, `apps/android/README.md` |
| Maintainer skills | `.agents/skills/<name>/SKILL.md` |
| CLI & native GUI skills | `ardia skills install --auto` |
