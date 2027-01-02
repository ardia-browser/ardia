# Conventions

Enforced by `tools/checks/conventions/conventions.test.mjs` ([The check](#the-check)), `tools/checks/invariants.test.mjs` (new checks in `tools/checks/invariants/`), and `tools/checks/parity-check.mjs`.

## Backwards compatibility and layout

- **Migrations only**: app and engine ship together (`engine/engine-key.sh --platform macos|linux`). No `respondsToSelector` for ArdiaCore APIs (keep only for private AppKit/Chromium runtime classes), no `?.()` native calls, no `isAvailable` checks, no aliases/overloads. Keep versioned on-disk migrations (incl. Netnyahoo -> Ardia), versioned sync payloads, and `NATIVE_API_VERSION`.
- **Workspaces & folders**: desktop is Rust + GPUI (`crates/`; `.agents/guides/architecture.md`, `.agents/skills/design-system/SKILL.md`); mobile is SwiftUI (`apps/ios`) and Compose (`apps/android`) on `crates/mobile`. Root `pnpm-workspace.yaml` holds `spec/data`; TS packages share `@ardia/core` (one workspace per package; install under `scripts/dev/agent/locked pod`).
- **TS imports**: `components/<feature>` -> `components/*`, `state`, `lib`; `components/ui` -> `components/ui`, `lib` (may wrap native views); `state` -> `state`, `platform`, `lib`; `platform` -> `platform`, `lib` (sole importer of native modules/`expo-modules-core`); `lib` -> `lib`. Components call `state/`, never `platform/`.

## Platform parity

Enforced by `node tools/checks/parity-check.mjs`:

- Register every desktop setting (`crates/state/src/settings.rs`), command (`crates/state/src/commands.rs`), and feature in `spec/feature-matrix.json` (`shared`, `implemented`, `desktop-only:<reason>`, `tracked:#N`, `not-applicable:<reason>`) unless exposed on mobile.
- Separate `macos`, `windows`, `linux` columns: claim an OS only when it works there; declare required ops/adapters under `needs` (`op:tab.callPage`, `stub:<module>#<symbol>`).
- List every non-macOS silent no-op in `spec/desktop-stubs/` as `tracked:#N` (never umbrella issues in `scripts/check/umbrella-issues.json`) or `desktop-only:<reason>`. Baselines only shrink.
- Shared logic belongs in `crates/browsing`, `crates/omnibox`, `crates/mobile`; `target_os` splits outside adapters fail `os-split-outside-adapter`.

## UI, motion, and saved documents

- **Tokens & motion**: desktop tokens live in `crates/theme/src/tokens.rs` (no raw surface whites). Frequent UI stays instant (no bounce/overshoot); motion tests use an injected clock (`tools/checks/invariants.test.mjs`).
- **Persistence (`crates/state`)**: persisted JSON docs carry a schema version (`version`; `v` for `sync.json`; `schemaVersion` for `ardia-cli.json`; sealed `.nns` carry internal `version`). Bump and migrate rather than branching on shape.
- **Safety & rollback**: copy unreadable `session.json`/`downloads.json` aside (`<name>-unreadable-<ms>-<n>.json`) and fsync before overwriting. Do the same for a file that reads but loses rows while loading. `documents.rs` keeps current + 2 older copies; 64 MiB cap on downloads/bookmarks saves. Recovery uses immutable backups (`session-backup-<n>.json` 7 daily, `session-premigration-<n>.json` 3 kept; `crates/state/src/persistence/session.rs`) without pruning. Never overwrite a newer `session.json` (write `session-older-build-v<version>.json`). GPUI stamps `WRITTEN_SESSION_VERSION` (11) additively (`crates/state/tests/integration/react_native_rollback.rs`).

## Files, names, and runtime gotchas

- **Caps & naming**: TS `PascalCase.tsx` / `camelCase.ts` (platform suffixes `.macos`, `.ios`, `.windows`, `.linux`, `.desktop`, `.native`, `.web`). Max **400 lines** TS/TSX (`packages/*/src`), **600 lines** native (`crates/**/*.rs`, `mobile/shared` Kotlin/Java, `engine/core/src`, `engine/chromium/src`); tests, fixtures, generated files, and single-closure page scripts (`crates/engine/src/page_script.js`, `engine/ios/page_script.js`) exempt. One type per native file.
- **No comments**: banned across repo-owned files (incl. embedded JS/shader strings). Allowed: license headers, shebangs, tool directives (`@ts-expect-error`, `eslint-disable`, `#pragma`, `NOLINT`, `# shellcheck`, `# noqa`, `# type:`, `TRUSTED:`, `pdd_spot:`), and a script's printed `--help` header. Rust `///` and non-`__doc__` Python docstrings count.
- **Identifiers**: app ObjC `Ardia<Thing>`, engine ObjC `ArdiaCore*`, engine C/C++ `ac_*`. No `Cef*`/`CEF`, app-side `AC*`/`ArdiaCore*`, or `Netnyahoo`/`NN*` outside migrations.
- **Shell & Node**: macOS bash 3.2 `${text//a/b}` is quadratic on large strings — use `tr`/`awk`. Start `pwsh` via `scripts/lib/pwsh.mjs` (`tools/checks/invariants/tests-start-pwsh-through-the-helper.mjs`). Never call `process.exit(` outside tests — set `process.exitCode` or use `endSoon(code)` (`scripts/lib/end-soon.mjs`). Release tests use `testFolder` (`scripts/lib/test-folder.mjs`).

## Translation layer (GPUI ↔ ArdiaCore ↔ `ac_*`)

- Typed commands (`crates/engine/src/commands.rs`) dispatch via `crates/engine/src/macos/mod.rs`/`bridge.mm` (macOS) or `crates/engine/src/desktop.rs` (Linux/Windows); named `ac_*` services (`crates/engine/src/services.rs`) use `call_service*` (`crates/engine/src/abi.rs`/`desktop.rs`).
- Use `EngineError`/`EngineResult<T>` (`crates/engine/src/error.rs`); expected absences belong in `Option`/`bool`/`Vec`. `sync`/`Reply<T>` surface errors; desktop `fire` logs callback failures asynchronously.
- One `domain.event` channel per module (`crates/engine/src/events.rs`). Public IDs: `tabId`, `windowId`, `profileId`. Engine off-the-record flag is the sole private-profile authority.

## Environment variables

Read once in `crates/app/src/cli/mod.rs` (`LaunchConfig`); app forwards `--ardia-{test,trace,switches,<key>}=` to `ChromeMain`. Three engine files have line-exact exemptions (`ENGINE_ENV_READS`): `engine/core/src/ardia/core/ac_main_delegate.cc`, `engine/chromium/src/chrome/browser/ardia/ac_ipc_host.cc`, `engine/chromium/src/chrome/browser/ardia/ac_scripts_policy.cc`.

| Variable | Purpose |
| --- | --- |
| `ARDIA_DATA_DIR` / `ARDIA_BACKGROUND=1` | Data dir / hidden non-activating instance |
| `ARDIA_ENGINE_EPOCH` / `ARDIA_ENGINE_PIPE` | Out-of-process fencing & Windows pipes (`crates/engine-ipc/src/process.rs`) |
| `ARDIA_REMOTE_DEBUGGING_PORT` / `ARDIA_INSTANCE` | CDP port (mock keychain only) / `key=val,…` overrides |
| `ARDIA_TAB_FREEZING=off` / `ARDIA_CORE_DUMPS=full` | macOS disable `InfiniteTabsFreezing` (`crates/engine/src/launch.rs`) / Linux core dumps (`scripts/platform/linux/linux-port.md`) |
| `ARDIA_SWITCHES` / `ARDIA_FEEDBACK_URL` | Feature switches (`.agents/guides/kill-switches.md`) / feedback URL (`spec/feedback.md`) |
| `ARDIA_TRACE` / `ARDIA_TEST` | Trace / test fakes (test builds only; Windows: `engine/windows/src/ardia/win/test_gate.cc` + `Ardia.test-build`, `scripts/platform/windows/windows.md`) |

## The check

Run `node tools/checks/conventions/conventions.test.mjs` (CI: `.github/workflows/ci.yml`).

- **Rules**: `native-loops`, `size`, `env`, `naming`, `comments`, `file-names`, `bare-sleep` (bounded loops; `infra/` exempt), `bash-rc` (`--norc` with bare `env`), `exit-output` (wait for `close`, not `exit`), `process-exit`, `mkdir-lock` (`scripts/dev/agent/locked`, `lockf`, `flock`), `mktemp-cd`, `test-folder`, `expiring-skip`, `docker-digest`, `iphone-app-storage`. Also validates backticked repo paths in agent docs and unreferenced scripts (`tools/checks/conventions/unusedScripts.mjs`).
- **Baseline** (`tools/checks/conventions/conventions-baseline.json`): counts only shrink. Flags: `--report` (`--from-head`), `--show <path>…`, `--write-baseline` (stage only your hunks first; `--force` needs owner OK), `--expired` (`--summary <file>`, weekly in `.github/workflows/maintenance.yml`).
- **Expiring skips**: unconditional skips/`todo`s and `ACCEPTED_RISK_LISTS` (`tools/checks/conventions/houseRules.mjs`) require `@<login> until <YYYY-MM-DD>: <why, #issue>` (or `"owner"`/`"expires"`). Conditional skips exempt; `.only` and invalid dates fail; lapsed dates warn.
- Never add violations to the baseline by hand. A fix lowers its entry.
