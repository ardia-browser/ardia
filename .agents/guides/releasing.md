# Releasing and Post-Release Checks

Never cut or publish a release unless explicitly requested; scheduled/background jobs open a PR and stop. Low-level machinery, feed recovery, deltas, and engine symbols: `.agents/guides/releasing-reference.md`.

## Channels

One GPUI app (`crates/app`) serves both macOS channels (Settings > General picks channel; nightly also gets stable).
- **Nightly (`<ver>-nightly.<n>`)**: prerelease; 7-row perf gate vs previous nightly (`scripts/release/nightly-gate.sh`, ~15 min alongside notarization; FAIL holds publish unless overridden).
- **Stable**: `scripts/release/macos-smoke.sh` vs newest published stable, then `scripts/perf/desktop/stable-gate.sh` vs previous stable (never vs nightly).
- **Rollback**: React Native rollback releases cut from `release/legacy-desktop`.

## Release Flow

Follow `.agents/skills/release/SKILL.md`:
1. Write `apps/site/src/content/release-notes/<version>.md` (`apps/site/src/content/release-notes/README.md`).
2. Bump `version.env`, update `spec/data/official-plugins-history.json`, commit, and push.
3. Dispatch `.github/workflows/release.yml` with `dry_run=true` (`scripts/release/release.sh`; optional `commit=<40-char SHA>` — [Releasing an older commit](#releasing-an-older-commit)).
4. Run `scripts/release/macos-smoke.sh` on `macos-arm64`. For stable:
   - Run `scripts/perf/desktop/stable-gate.sh` (no concurrent cargo/xcodebuild — `perflab` only blocks timings; log `sysctl -n vm.loadavg` every 30 s).
   - Run `node scripts/release/quick-profiles.mjs <candidate Ardia.app> <0.2.52 Ardia.app>` on Apple Silicon (~3 min; 0.2.52 control must hang; ship only on `PASSED`).
   - Run `node scripts/dev/agent/kill-while-deleting.mjs --app <copy>` on a scratch copy of the candidate signed ad hoc: a build signed for distribution refuses its test hook. Leave the candidate itself unchanged.
5. Publish from `main`: dispatch `release.yml` with `dry_run=false` and `from_run=<dry-run id>`.
6. Update site links (`scripts/release/site-version.mjs <version>`).

### Releasing an older commit

`scripts/release/release-source.sh` resolves `source_sha` for all downstream jobs:
- `commit` must be a full lowercase SHA on `main` with green CI; incompatible with `from_run` or `windows_signpath`. Dry runs save `release-source-<sha>` (`scripts/release/promote-source.sh`).
- **Skew trap:** `release.yml`/`_os-*.yml` load from dispatched `main`, while scripts and `.github/actions` come from `source_sha` (missing files fail; changed files only warn).
- **Engine pin:** a fresh build stops when `engine/windows/prebuilt.json` at `source_sha` pins another engine key than that commit's source needs. Merge the `engine-tables/*` PR and release a commit that has it. SignPath runs the same check (`signpath-source`). The macOS and Linux fetchers refuse an inexact engine themselves (`tools/checks/invariants/releases-ship-their-own-engine.mjs`).
- `publish` edits site data in a separate `main` worktree (hooks off); if `main` added `release.json` fields after `source_sha`, run `node scripts/release/site-version.mjs --published` on `main` and open a PR.
- New jobs need `ref: ${{ inputs.ref }}` in `_os-*.yml` and `source_sha` in `release.yml` (`tools/checks/invariants/release-builds-one-commit.mjs`).

## Deploys, Perf, and Symbols

- **Site deploys**: `.github/workflows/deploy.yml` auto-deploys `ardia.dev`, `/docs`, dashboard, and telemetry on `main` pushes (~3–4 min; verify via `gh run list --workflow Deploy -L 3` + `curl`; local `pnpm -C apps/site run deploy` only if CI is backed up).
- **Release lags when dev doesn't**: diff Cargo profile, LTO, opt level, debug assertions, signing, entitlements, and bundled assets first; re-profile at ~400 tabs/profile interleaved under `perflab`.
- **Symbols & switches**: Engine CI publishes symbols (`scripts/check/publish-engine.sh`, `.github/workflows/maintenance.yml`, `.agents/guides/symbolication.md`). App symbols: macOS `Ardia-<v>-symbols.tar.xz`, Linux `Ardia-<v>-linux-<cpu>-symbols.tar.xz`, Windows `Ardia-<v>-windows-<cpu>-symbols.zip` (`scripts/platform/windows/app-symbols.mjs`; extract + `.sympath+` in WinDbg/cdb). Switches: `ARDIA_SWITCHES` (`.agents/guides/kill-switches.md`).
