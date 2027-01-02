# Landing pull requests

The **Land gate** evaluates readiness on GitHub; the PR's agent merges by hand once green. Auto-merge stays off — never use `gh pr merge --auto`.

## How a PR lands

1. Open the PR (`Closes #N`). When ready (CI green, threads resolved, video/real-input proof attached, no owner decision pending), add `land`: `gh pr edit <pr> --add-label land`.
2. Watch with `scripts/dev/agent/land --watch <pr> --deadline 3600`, then merge by hand once green:
   `gh pr merge <pr> --squash --match-head-commit <head>`.
3. **Land gate** (`.github/workflows/pr-gate.yml`, `.github/land/gate.cjs`) turns green only when:
   - Latest run of every other check/status on HEAD passed or skipped and none is running (` (draft)` runs don't count once ready; `scripts/ci/workflow-paths.test.mjs`).
   - `Conventions` ran on HEAD (excluding fork-only vouch `gate`).
   - Closes an issue in this repo (stacked PRs: up to 100 `Closes`/`Fixes`/`Resolves` refs in body; Dependabot exempt).
   - UI file changes have before/after visual proof in the PR body ([Visual proof](#visual-proof)); never waivable.
   - New/moved desktop UI chrome or Settings controls in `crates/ui/src/` or `crates/theme/src/` (`.github/land/ui-surface.cjs`) have `ui-approved` or a `.github/UI_APPROVERS.td` approval on HEAD (bug fixes, color/layout tweaks, net-zero moves, removals pass without it, subject to Golden Rules 3–5).
   - Author is `vouch:trusted` (not unvouched/denounced).
   - Clean CodeRabbit review on HEAD (`SUCCESS`/`NEUTRAL`/`SKIPPED` with no files) and 0 unresolved CodeRabbit threads (clean Codex on HEAD or `ai-review-waived`/`codex-waived` also satisfies; Greptile advisory). Comment `@coderabbitai review` if paused/skipped.
   - Carries `land`, no `hold`, not draft. Shared HEADs get the strictest verdict.
4. **Rebasing & `merge-check`**: up-to-date `main` isn't required; whoever merges fixes semantic clashes forward. For suspected clashes, read the commit and run `scripts/dev/agent/start-workflow merge-check.yml -f sha=<full head SHA>`.
5. **Privileged-event safety**: Land, CLA, Vouch, and Stale run on `pull_request_target` using only default-branch code via API (`.github/land/gate.test.cjs` enforces safe checkouts, pinned actions, reviewed entry points). A cancelled `Land / evaluate` run just means a newer event replaced it — check `Land gate`.

## Opt-in, holds and waivers

- `land`: author opt-in (`gh pr edit <pr> --add-label land`); CI adds it to verified engine tables PRs ([Engine tables PRs](#engine-tables-prs)).
- `hold`: overrides `land` until removed.
- `ai-review-waived` (legacy `codex-waived`): only when CodeRabbit failed/skipped/is down or a maintainer chose another independent review. In both cases a reviewer who didn't write the change (another agent or a person, never the author) reads exact HEAD first; fix real findings, note reviewer + commit SHA + findings on the PR, then add the label last (for maintainer-chosen reviews, only when a maintainer instructs in chat). Whoever merges verifies the note names the exact HEAD: the label persists across pushes, and a new HEAD needs its own independent review and note. `greptile-waived` and `visual-proof-waived` are no-ops.
- `ui-approved`: human sign-off on new/moved desktop UI/Settings controls (or HEAD approval from `.github/UI_APPROVERS.td`: @mantrakp04, @shivamhwp, @araeyn). Check via `node .github/land/ui-surface.cjs --diff origin/main...HEAD`. Review proof first; agents never add `ui-approved` unprompted. **Exception:** changes under rule 3, 4 or 5 of [The Owner's Golden Rules](../../AGENTS.md#the-owners-golden-rules) need the owner's own approval even when the gate doesn't ask.
- **Visual proof**: never waivable; the gate is a floor — user-noticeable changes anywhere still need a before/after video ([PR media](git-and-prs.md#issues-vouching-pr-media-and-landing)).

## Engine tables PRs

`.github/workflows/pr-gate.yml` (`.github/land/engine-tables.cjs`) verifies `engine-tables/<run>` branches and adds `land` when:

- Diff touches only `engine/prebuilt/*.tsv` and `engine/windows/prebuilt.json`.
- Tables only append new keys; Windows pin moves forward to a newer commit and matching Chromium version.
- Every row points to a `main` Engine CI prerelease with expected archive name/URL and SHA-256 matching `<asset>.published.json` and GitHub's digest.

Single `github-actions[bot]` commit on `main` (passes CLA) — never rebase, re-author, or push to it. Rollbacks/carry-overs fail `Land tables / verify` and go on a normal branch. `land` waives nothing else; add `hold` to pause. Workflow name avoids `engine*` (`scripts/ci/engine-trust.test.mjs`).
- Don't rebase, re-author or push to a tables PR: it may be someone else's, and the branch cleanup only recognizes the bot's own commit.

## Visual proof

Scans changed files (up to 1,000; larger PRs require proof) and rendered `bodyHTML` (ignoring `<pre>`, `<code>`, HTML comments); editing the body re-checks.

- **UI paths**: `crates/ui/src/**`, `crates/theme/src/**`, `apps/ios`, `apps/android` (source, layouts, images, UI `res/`), `apps/site/src/**`, `apps/site/src/scripts/meadow`. Excludes tests, snapshots, JSON data, docs, manifests/config, release notes, `.txt`/`.xml` endpoints. Dependabot exempt.
- **Accepted media**: HTTPS on GitHub user-attachments (`github.com/user-attachments/assets/...`, `user-images.githubusercontent.com`, `private-user-images.githubusercontent.com`) or repo `/assets/...` / `media/` — a video (`<video>`/`<source>`, `.mp4`/`.mov`/`.webm`/`.m4v`/`.gif`, upload link), >=2 screenshots, or 1 screenshot with "before" and "after" in prose or `alt`. Empty `<video>`, external hosts, and badges fail.

## The PR shepherd

`.github/workflows/maintenance.yml` (5-min schedule + `.github/land/nudge.cjs` on `pull_request_target` if `board.json` >5 min old; Actions token, `.agents/guides/ci-api-budget.md`; supports `dry_run`):

- Retargets PRs whose base merged into `main`; re-runs known flakes once via `.github/land/flaky.json` (`expires` <=14d).
- Auto-merges JSON-only conflicts in `crates/ui/src/settings/whats_sent.json` and `tools/checks/security/boundaries.json` (`.github/land/json-merge.cjs`; `git pull --no-rebase` before pushing).
- Labels quiet team PRs `stalled` after 30 min; prunes caches >7.5 GB (`caches.yml`); refreshes `windows.yml` `x64-app` cache after 45 min (`.agents/guides/ci-runners.md`).
- Publishes `board.json` on `pr-board` (`git fetch`, zero API quota) and wakes `Land` `sweep` when verdicts drift.
