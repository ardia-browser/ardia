# Git, Worktrees, PRs, and Review Loop

## Worktrees, Staging, and Pushing

- **Use a git worktree** (`git worktree add <dir> -b <branch> origin/main`). In the shared root checkout, never run `checkout`, `switch`, `restore`, `stash`, `reset --hard`, or `clean`.
- **Never shallow-fetch** (`--depth`, `--deepen`, `--shallow-*`) in any worktree — all worktrees share one history.
- **Branch & push**: `git checkout --no-track -B <branch> origin/main`; `git push -u origin HEAD:<branch>`. Never `git reset --hard` over uncommitted edits or pipe `git push` through `tail`/`head` (retry once on transient `remote rejected`). No attribution lines.
- **Node deps**: root Node checks load npm packages via `requirePackage` (`scripts/lib/packages.cjs`, `scripts/lib/entry-guards.test.mjs`). To change dependencies or patches: `scripts/dev/agent/worktree-setup --undo <dir>`, `scripts/dev/agent/locked pod -- pnpm install`, then `worktree-setup <dir> --replace`.
- **Stage only own hunks**: never `git apply --unidiff-zero` or `git commit -m ... -- <paths>` in a shared checkout; verify `git diff --cached --stat` and run bare `git commit -m ...` (for shared files: `git hash-object -w` + `git update-index --cacheinfo 100644,<blob>,<path>`).
- **Cargo & stacked PRs**: put `CARGO_TARGET_DIR` under `target/<name>`. Focused cargo tests add `-p test-features` (plus `--features test-features/harnesses` on Windows; `tools/checks/invariants/focused-builds-share-outside-crates.mjs`). For stacked PRs: `git config branch.<branch>.ardiaBase <base-branch>`; retarget (`gh pr edit <n> --base main`) *before* force-pushing after the base squash-merges (`gh pr close` + `reopen` if missed).

## Push-First Parallel Pipeline

1. Worktree (`git worktree add <dir> -b <branch> origin/main`).
2. Targeted checks (`scripts/check/check.sh --touched fmt lint clippy test`, `node tools/checks/conventions/conventions.test.mjs`), fail-on-revert check, and bug-class guard (ast-grep, invariant/contract test, Kani). Without the toolchain, or when the user skips local builds, open the PR and let CI check it.
3. Push and open the PR (`Closes #N`) so CI and CodeRabbit start now.
4. In parallel, build before/after (`scripts/platform/macos.sh --release`), record 60 fps (`scripts/dev/agent/film-flow`), and attach via `gh pr edit --attach`.
5. Resolve CI/review findings, then land. Never serialize filming before pushing.

## Locks and Background Jobs

- **Advisory locks**: `scripts/dev/agent/locked <name> [--wait SECS] -- <command>` (`chromium`, `perflab`, `pod`, `xcodebuild`, `pointer`). Benches take and renew `perflab` across calls through `scripts/dev/agent/locked`.
- **Cargo/rustup lookup**: scripts invoking `cargo`/`rustc`/`rustup` source `scripts/lib/cargo-path.sh` and call `ardia_cargo_on_path <tools>` (plus `ardia_use_rustup_toolchain "$root"` after `rustup target add`; checked by `scripts/lib/cargo-path.test.mjs` and `scripts/ci/workflow-paths.test.mjs`).
- **CI pace & hygiene**: keep combined Rust pushes under ~30/hr, <=2 open PRs per lead waiting on CI, 1 push per review round; macOS runners cap at 5 concurrent org-wide ([CI runners](ci-runners.md)). Use deadline loops, detach remote jobs (`nohup ... > log 2>&1 < /dev/null &`), stop stuck jobs by task ID before replacing, never edit the tree in a lock-queued job, and kill only own PIDs.

## Opt-In Local Guards

For a Mac that runs many agents; off unless a clone turns them on with `scripts/dev/agent/guard-launch --enable` (`--disable` turns them off). CI judges everything else.

- `guard-git` stops a push that updates `main` from anything but a local `main`, blocks `stash`, `checkout`, `switch`, `restore`, `reset --hard` and `clean` in the main checkout, and blocks shallow fetches. `guard-kill` blocks `pkill`, `killall` and kills by pattern.
- All but the push check need a `PreToolUse` `Bash` hook that runs `scripts/dev/agent/guard-launch guard-git` (and `guard-kill`) in your harness. They read the command as text, so they catch mistakes, not intent.
- The guard never overwrites your own `pre-push` hook or works around `core.hooksPath`: it prints the line to add.

## Agent Tools

Each one is in `scripts/dev/agent/` and explains itself with `--help`.

| Tool | Use it to |
| --- | --- |
| `run` | Run a build, test or check in a free cargo slot here, on another Mac or on CI (`--ci --runner ubuntu`); `--fail-on-revert` and `--mutants` prove a test. **A CI run is public**, see below |
| `remote-check` | See compiler errors for your changed crates from a build Mac before a push |
| `worktree-setup` | Link `node_modules` into a worktree, seed its `target/` and keep its pushes off `main`; never `cp -Rc node_modules` |
| `warm-main` | Keep warm `origin/main` targets and a built `main.app` for "before" videos |
| `locked`, `deadline` | Hold a shared lock across calls; stop a command and all its helpers at a time limit |
| `ci-status` | Read PR, run and job state from one shared cache, with `--wait` |
| `ci-lane`, `start-workflow` | Hold CI for a release; start a workflow by hand once no release holds it |
| `pick-host`, `fetch-ci` | Find the least loaded build Mac; put a CI app or engine on it |
| `land`, `gh-app-token` | Label a PR, watch the board without API calls (`--watch`, `--board`); use the agents' own GitHub App |
| `await`, `cpu-cap` | Wait for a process with a limit; cap what agents' work takes of a Mac |
| `build-folders`, `git-upkeep` | Free disk from old build folders; repack a shared clone once |
| `guard-launch --enable` | Turn on the local guards against pushes to `main`, wiped edits and kills by name |

**A CI run is public.** When `run` goes to CI, which it also does by itself when no slot is free, it pushes the whole worktree to `agent-check/<nonce>` on GitHub: uncommitted files, and local commits with their messages. Mark work that must stay here with an empty file named `PRIVATE` in its folder, or a commit message line starting with `Private:`; the run then stops with exit 65 before it pushes. To keep a run off CI, use `--local` or `--host <mac>`.

Checks to run by hand, when a change touches what they cover:

| Check | It shows |
| --- | --- |
| `node scripts/dev/agent/kill-while-deleting.mjs --app <app>` | A profile deletion cut short by a crash finishes cleanly. Also run it before every stable release |
| `node scripts/check/password-save-check.mjs <app>`, `node scripts/check/password-edit-check.mjs <app>` | Saving a login is offered, and an edited password is the one a form gets. Run the first when `chromium-password-bubble-hook.patch` or its Chromium base changes. On macOS the second runs only in a GitHub-hosted job, on an app signed ad hoc. `run --ci --runner macos-26 --download RUN_ID/NAME -- …` brings a CI-built app there (`target/` is not sent); unpack and sign it in the command |
| `node scripts/check/page-stretch-check.mjs <app>`, `node scripts/check/page-window-drag-check.mjs <app>` | A page springs back after a quick second touch; a press on a page header would start a window drag. It never drags: prove that with real mouse input in a visible, active copy |
| `scripts/dev/agent/config-matrix` | UI changes across layouts and modes |
| `scripts/dev/agent/trackpad`, `python3 scripts/dev/agent/real_input.py` | Scrolls, clicks and keys sent like a person's, without taking the pointer or on a CI runner |
| `scripts/platform/linux/a11y_tree.py` | What the running Linux app tells assistive technology |
| `scripts/platform/check-fast.sh`, `scripts/check/cross.sh linux` | Quick pattern and clippy checks; `cfg` code for another system |

## Issues, Vouching, PR Media, and Landing

- **Issues & outside PRs**: every PR closes an issue (`Closes #N`); claim first (`gh issue edit <n> --add-assignee @me`, `/take`, `/drop`). Unvouched authors get 3 open PRs; `.github/vouch/vouch.cjs` sets `vouch:*`/`ready|incomplete` (`/recheck`, 7+7d stale unless `keep-open`).
- **Visual proof & UI sign-off**: Land gate requires before/after media on UI paths with no waiver ([Landing](landing.md#visual-proof)). Any **user-noticeable behavior change** anywhere needs a real before/after video (hidden instances via `verify-ui`/`cua-driver`/control socket); static shots or `proof-card.py` stand alone only for internal changes. Check `node .github/land/ui-surface.cjs --diff origin/main...HEAD`; new/moved desktop UI/Settings controls need `ui-approved` or `.github/UI_APPROVERS.td` (@mantrakp04, @shivamhwp, @araeyn) approval (agents never add it unprompted; Golden Rules 3–5 require the owner's own approval: [The Owner's Golden Rules](../../AGENTS.md#the-owners-golden-rules)).
- **Uploading media (`gh` 2.106+)**: `gh pr create|edit --attach <path>` (up to 50 files). Images: `![label](./file.png)`. Videos play inline only when the uploaded URL sits alone on a line below a bold label (`gh` appends video URLs at the bottom — dump with `gh pr view <n> --json body -q .body > body.md`, move URLs, apply with `--body-file`). Put media in the PR body (not comments); never `media/*` branches or `raw.githubusercontent.com`.
- **API budget & landing**: shared 5,000 REST/hr token (`gh api rate_limit`; scripts use `gh auth token`). Wait via `scripts/dev/agent/land --watch <pr>`, `scripts/dev/agent/ci-status --run <id> --wait`, or `git fetch` `pr-board` (zero quota). Read job logs with `gh run view --job <id> --log` (raw `gh api` needs `--allow-escape-sequences`). Save GraphQL for `--attach` and threads; use REST fallback (`gh api -X POST/PATCH repos/{owner}/{repo}/pulls...`) when throttled. Add `land` only when ready and leave untouched afterward (remove `land` before editing). Merge by hand once green: `gh pr merge <pr> --squash --match-head-commit <head>` (never `--auto`).

## Blast Radius Check

Check before editing non-trivial changes and before merging; note under `## Blast radius` in the PR body (or `None` + reason):

1. **Callers & 5 platforms**: trace callers, shared state, and locks on macOS, Linux (X11/Wayland), Windows, iOS, Android.
2. **Open PRs**: check overlapping PRs (`gh pr list -R ardia-browser/ardia --search "<subsystem>"`).
3. **Runtime & resources**: startup, idle wakeups, 120 Hz pacing, RAM/VRAM, engine cache keys, user data.
4. **Canary & rollback**: isolate risky changes; confirm reverting breaks nothing, including written data.
5. **Real-hardware / live proof**: verify OS/GPU/compositor/network timing on real hardware (note in PR if unavailable).

## Bugs and Review Loop

- **Three bug questions** (in every bug-fix PR): (1) Why did it happen? (2) Why did tests/checks/review miss it? (3) Where are siblings? Reproduce each; fix same-path siblings here, file issues for others.
- **Reviews**: `<=300 LOC` PRs go straight to CodeRabbit (`@coderabbitai review` if skipped; clean Codex on HEAD also counts; Greptile advisory; no score-only `sol-loop`). Optional pre-PR one-shot prose review (concrete bugs: file, line, severity, input; same provider/model) only for `>300 LOC` or risky areas (`screen_share`, `plugins`, `window`, `engine`, races, crashes, security, migrations, sync). If CodeRabbit is down or a maintainer picks another review, hand HEAD to an independent reviewer who didn't write the change (another agent on the user's chosen provider, or a person; never self-review), then document reviewer/SHA/findings and add `ai-review-waived` last ([landing](landing.md#opt-in-holds-and-waivers)).
- **Scope & stop-loss**: in scope — hostile remote/pages/extensions, crashes, data loss, cross-platform breakage; out of scope (decline in 1 line) — same-user local TOCTOU, extension-ID collisions, dev-tool ms races, speculative locks/caches. Reproduce before fixing; cut before growing; keep new tests in the area's existing file. Simplify/split if round 2 still finds real bugs or `git diff --shortstat <base>` exceeds ~3× first reviewed size; hand to owner after round 5.
- Ask a reviewer for concrete bugs (file, line, severity, failing input), never a score. A finding never widens scope: accept it only when the intended case is wrong or your change broke a caller.
