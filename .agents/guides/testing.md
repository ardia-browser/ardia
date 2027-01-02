# Testing

`pnpm test` runs workspace package tests via Turbo, then `test:root` (`node --test` over `integrations/raycast/src/scripts.test.ts`, `scripts/**/*.test.mjs`, `engine/*.test.mjs`, `engine/tests/*.test.mjs`, `apps/site/src/**/*.test.ts`, `apps/docs/scripts/*.test.mjs`, `tools/checks/security/boundaries.test.mjs`).

| Area | Command | Covers |
| --- | --- | --- |
| `crates/` (GPUI) | `scripts/check/check.sh --touched fmt lint clippy test` | Format, lint, Clippy, Rust tests (`.agents/guides/desktop-checks.md`) |
| Conventions & invariants | `node tools/checks/conventions/conventions.test.mjs` & `node --test tools/checks/invariants.test.mjs` | Conventions, dead doc paths, expiring skips, static invariants (add in `tools/checks/invariants/`; helpers in `scripts/lib/gpui-source.mjs`) |
| Verus proofs | `pdd-kit tool verus trust --crate crates/sync-merge` | Verus contracts, SPOTs, trust account (`.agents/guides/formal-verification.md`) |
| Portable / sync / engine / raycast | `pnpm run test:portable:packages`, `cargo test -p sync-core -p sync-vectors`, `node --test "engine/tests/*.test.mjs"`, `node --test integrations/raycast/src/scripts.test.ts` | Shared data, sync fixtures, engine/uBO wiring, AppleScript |

Manual E2E checks (hidden instances via `scripts/lib/instance.mjs`):
- `scripts/release/macos-smoke.sh`: Apple Silicon identity & full-zip Sparkle update (not deltas, old-data migration, or Intel; [releasing-reference.md](releasing-reference.md)).
- `python3 engine/patches/series.py check`: patch series (`spec/engine/build.md`).
- `node scripts/perf/desktop/native-bench.mjs --app <Release app> --out <dir>`: native perf (`scripts/perf/README.md`; add `--control <base> --only launch --seed big --seed-plugin-journal` for 10k plugin restore, `--only launch,idle --idle-one-tab --idle 15` for 1-tab idle, or `--only launch --sample-startup --trace-startup startup,toplevel,loading,benchmark` — exclude instrumented runs from timings).

## CI

- **Merge clashes**: `node scripts/dev/agent/merge-check.mjs <head>` tests PR + `main` merge in a scratch checkout (no Rust build; not Land-gated).
- **`ci.yml` gate & queuing**: `gate` runs vouch on `ubuntu-24.04` + `scripts/ci/plan.mjs`. `checks` and `root-tests` always run. Drafts skip desktop/mobile lanes unless labelled `land` or `full-ci` (`land` on ready PRs triggers only `pr-gate.yml`). `main` pushes queue (running + newest waiting) and diff from last green push (`base_sha`).
- **`checks` & `root-tests`** (full git history): `.github/actions/checks` runs shared-file tests serially then parallel `launch` lanes (`CHECKS_LANE_TIMEOUT=600` s; list in `scripts/ci/checks-action.test.mjs`). `root-tests` (4 shards) sets `net.core.fb_tunnels_only_for_init_net=2` and `ARDIA_REQUIRE_CRASH_FIXTURES=1` ([ci-runners.md](ci-runners.md)); split slow files in `TEST_PARTS` (`scripts/ci/select-root-tests.mjs`), spread 4-scenario suites in `FILLS_A_RUNNER`, and update `HEAVY_SECONDS` in `scripts/ci/select-root-tests.mjs` from full-run medians.
- **Scoped root tests**: pass an empty JSON file in `GITHUB_EVENT_PATH` with `EVENT_NAME=pull_request GITHUB_EVENT_NAME=push BASE_SHA=$(git merge-base origin/main HEAD) node scripts/ci/select-root-tests.mjs --run`. `select-root-tests.test.mjs` enforces `SCANNED_PATHS`/`SCANNED_TEXT`/`FIXTURE_NAMES`; `scripts/ci/main-already-fails.json` tolerates pre-existing untouched failures on PRs only.
- **Root test rules & traps**:
  - Keep files <=30 s in CI (shrink budgets via env/options like `AC_LOCKED_SLICE`, `APPCAST_DELTA_FETCH_PAUSE_SECONDS`, `stageTimeoutMs`, keeping one test on defaults). Always give skips a reason; use `scripts/lib/test-chromium.mjs` and `scripts/lib/ublock-pinned.mjs`. `--run` aborts files after 6 m (`ROOT_TEST_FILE_TIMEOUT_MS`).
  - **Node 24 / Python**: never call `process.exit()` in waited scripts (V8 deadlock; set `process.exitCode`), and never `time.sleep` in signal-terminated Python loops (use `select` + `signal.set_wakeup_fd`).
  - **Coverage**: `scripts/ci/test-files-run.test.mjs` requires every Node/shell/Python (outside `packages/`)/C++ test under `engine/`, `scripts/`, `crates/` to execute in a PR workflow (register wrappers in `scripts/ci/test-files-run.mjs`, avoid `NOT_RUN`, never depend on git-ignored fixtures). `scripts/ci/apt-update.test.mjs` requires `--allow-releaseinfo-change` on `sudo apt-get update`; `maintenance.yml` `expiry` reports expired skips weekly.
- **Lanes** (runners in [ci-runners.md](ci-runners.md)):
  - **Rust / CLI (`ci.yml`)**: `rust-build` (all `cargo metadata` crates + doctests), 12 `rust-tests` shards, `rust-verify`, parallel `rust-lint` (when `rust=true`, drafts included). `.github/actions/cli` splits via `suite` (`unit`/`live`/`parity` macOS, `unit`/`live` Linux x64, `all` Linux arm64).
  - **Linux (`_os-linux.yml`)**: parallel `fixtures` (`engine/scripts/linux-fixtures.sh`, fails on missing `skipUnless` tools) + `build` -> `test` (releases run deb/RPM/Flatpak/AppImage in parallel, 30m cap). Running `scripts/platform/linux/test_*.py` on macOS needs Bash 5 + Python 3.12+.
  - **macOS (`_os-macos.yml`)**: parallel `build (arm64)` + `clippy` (`engine/tests/invisible-window-pin.test.mjs`, Clippy, `gpui_platform --no-run`) + `scripts` (`--plan-mac`/`--run-mac`, `MAC_PARTS`, `MAC_SECONDS`); `test` runs keyboard tests (`scripts/ci/desktop.sh keyboard-build`, `ARDIA_REQUIRE_KEYBOARD=1`) on `macos-26`. Releases run `ux` (`tools/checks/ux-invariants.mjs`) and `perf-round`/`perf-gate-stable` (`scripts/perf/desktop/quick-gate.sh`, `scripts/perf/desktop/stable-gate.sh`, [scripts/perf/README.md](../../scripts/perf/README.md#in-a-release)) beside `sign` on `unsigned-macos-arm64`.
  - **Windows / Mobile / Release**: `_os-windows.yml` runs parallel `build` + CI `clippy` + CI `check`, then `test` smoke (skips on fork PRs). `_mobile.yml` runs parallel `ios`, `ios-ui` (`apps/ios/scripts/*.test.mjs` + `ArdiaUI`), and `android`. `release.yml` `generalized-tests` verifies `main`'s commit passed `ci.yml` (+ `verify-formal.yml`/`engine.yml` if run); `perf-gate` checks macOS `perf_gate=pass`.

## iPhone password filling

Use a scratch sync chain, `apps/ios` simulator build (`apps/ios/AGENTS.md`), simulated Face ID on, Fill Passwords from Your Mac on, system AutoFill off. Verify full login submission (normal, Incognito, fresh launch, tab switch) and unchanged-field refusals (cancelled auth, nav/reload, tab switch, hidden/changed field/form, cross-origin, wrong host/port/HTTP, Stop Syncing/disable/Remove Passwords/Change Folder before dispatch; confirm fresh attempt works, unrelated Keychain items survive, DOM ack confirms fill). Run `sync-logins` with `LIBDISPATCH_COOPERATIVE_POOL_STRICT=1` (simulator does not prove hardware ACLs).

## Desktop GPUI tests, benchmarks, and models

View snapshots render headless (`ARDIA_SHOTS=<dir> cargo test -p ui --test shots`; on Linux add `--features gpui_platform/x11` and `FONTCONFIG_FILE=third_party/gpui/gpui_linux/src/linux/test-fonts.conf`). Measure history writes via `BrowserStore::dispatch_at` with live snapshots (interleave base/candidate one run at a time), and use native benchmark process-tree footprint for memory (legacy `perf_memory.total_mb` double-counts shared renderers).

```sh
ARDIA_RUNTIME_BENCH=1 cargo test --release -p state --test hot_path_scale bench_history_store_snapshots -- --nocapture
ARDIA_RUNTIME_BENCH=1 cargo test --release -p state --test tab_membership tab_membership_scale -- --nocapture
z3 crates/state/tests/previously_active.smt2   # 1x unsat
z3 crates/ui/tests/store_link.smt2             # 2x unsat
z3 crates/app/tests/renderer_sleep.smt2        # 2x unsat
z3 crates/theme/tests/control_corners.smt2     # 1x unsat
z3 crates/ui/tests/suggestion_layout.smt2      # 2x unsat
z3 crates/ui/tests/chrome_layout.smt2          # 5x unsat (keep dimensions synced with Rust)
```
- Compiling a test, a path filter or `cargo test --no-run` is not running it. A harness that relaunches itself must pass its name to the child.
- A dispatched WebKit call can't be recalled: check its document and field, and count success only after the DOM answers.

## Test instances

Launch hidden: `open -g -n --env ARDIA_BACKGROUND=1 --env ARDIA_DATA_DIR=<dir> <app>` or `scripts/lib/instance.mjs` (control socket: `spec/control-socket.md` with `ARDIA_TEST_INPUT=1`; env vars: `.agents/guides/conventions.md`; filming: `.agents/guides/verification.md`).

- **`ARDIA_BACKGROUND=1`**: never activates; windows stay behind; acted full screen (`crates/app/src/acted_full_screen.rs`); hidden click-through PiP; off-screen panels/menus; `--mute-audio`, `--use-fake-device-for-media-stream`, `--disable-modal-animations`; blocks re-auth and system-wide handlers.
- **Scratch `ARDIA_DATA_DIR`**: isolates profile, defaults, `--use-mock-keychain`, Sparkle; disables updates without `updateFeed`; tags Release telemetry `test`; suppresses release notes unless `releaseNotes`.
- **CDP & profile gate**: CDP/argv/`chromiumSwitches` require mock keychain; team-signed builds on real data dirs strip `kSwitchesThatOpenTheProfile` and `SSLKEYLOGFILE` (`--trace profileGate`, `--test applyProfileGate`).
- **Debugging port pins profiles**: `--remote-debugging-port`/`-pipe` holds browser + last profile alive (`kRemoteDebugging`). Test profile unload/extension teardown without debugging flags via control socket + `--enable-logging=stderr --vmodule=profile_manager=1` (require `Unloading profile`).
- **`ARDIA_TEST` hooks** (non-distribution + mock keychain + scratch dir): `reauth=granted`, `contextMenu` (`context-menu.json`/`.pick`), `applePasswordsPanel`/`systemPanelRace` (real macOS Passwords panel — locked screen or owner OK only; 1.5 s dismiss hold), `allowOcclusion`, CLI isolation (`cliHome`, `cliBinDir`, `cliUrl`, `cliInstallScript`, `bundledPlugins=<dir>` via `scripts/release/official-plugins.py bundle` or `plugins/cli/build.sh`).

## Hover, core suites, nextest, and promises

- **Hover stability**: sidebar/tab strip/toolbar hover controls must never shift siblings (`tools/checks/invariants.test.mjs` only checks width/clipping on `flex_none` rows in `crates/ui/src/sidebar` and `crates/ui/src/content`; verify with `crates/ui` view tests or captures).
- **Core suites**: `crates/state/tests/integration/{session_compat,react_native_rollback,state_invariants,sync_parity}.rs`, `crates/app/src/sync_engine/pinned_tests.rs`, `crates/sync-core` (`crates/sync/README.md`), `crates/telemetry`, `tools/checks/security/boundaries.test.mjs` (`tools/checks/security/boundaries.json`), `crates/omnibox/tests/safety_corpus.rs` (`tools/checks/security/security-testing.md`), `crates/omnibox` (`crates/omnibox/tests/old_app_cases.json`), `integrations/raycast`.
- **Nextest & promises**: workflow `cargo nextest run` must pass `--profile ci` (`.config/nextest.toml`, `global-timeout` >=15 m under job limit; `scripts/ci/nextest-timeouts.test.mjs`). `scripts/ci/promises.lock` hashes closed-bug regression tests + enclosing block headers (`scripts/ci/promises.test.mjs`; update via `node scripts/ci/promises.mjs --add/--update`); `spec/desktop-test-coverage.md` citations are checked the same way (`node scripts/ci/parity-tests.mjs --list`).

## GPUI CI

CI tests the whole workspace (`scripts/ci/plan.mjs` selects lanes; Clippy skips `gpui*`). Locally run `scripts/check/check.sh --touched fmt lint clippy test` (`--crates all` for full suite).

- **Jobs (`ci.yml`)**: `rust-build`, `rust-tests` (12 shards), `rust-verify`, `rust-lint`, `windows / check`, `windows / clippy`, `macos / build (arm64)`, `macos / clippy`.
- **Lane selection**: ready PRs touching shared `crates/` (except `mobile`, `mobile-ux`, `uniffi-bindgen`, `import-ffi`) trigger all three desktop lanes. Single-OS paths: `macos` (`packaging/macos/`, `engine/prebuilt/macos-*`, `_os-macos.yml`, `scripts/dev/`, `scripts/perf/`, `scripts/check/page-scripts/native-popover.test.mjs`, `tools/checks/invariants*`, `tools/checks/ux-invariants*`), `linux` (`packaging/linux/`, `packaging/nix/`, `engine/linux/`, `engine/prebuilt/linux-*`, `_os-linux.yml`), `windows` (`packaging/windows/`, `engine/windows/`, `engine/prebuilt/windows-*`, `_os-windows.yml`).
- **Cross-OS & known issues**: `#[cfg(any(windows, test))]` builds on macOS in test builds; name folders `windows`/`linux`/`macos` only when exclusive (`plan.test.py`). macOS runs filesystem tests in `MACOS_FILESYSTEM_CRATES` (`scripts/ci/plan.py`) matching `FILESYSTEM_CALL` (`scripts/ci/test-runner.py`); other portable tests (e.g. `state`) run on Linux only — verify on Windows/macOS before `land` (or note "Linux only"). `scripts/ci/known-issues.json` tags known failures with `KNOWN ISSUE #<n>` while still failing (remove when closed). macOS `--focused-only` runs select tests in macOS-gated modules, so a pixel test in a shared file never runs on a Mac there: put the macOS case in the adapter (`web_image/macos.rs`) and assert that it is selected in `scripts/ci/test-runner.test.py`.
- **`scripts/ci/test-runner.py` invariants**:
  - Use `WorkerPool`/futures, never `Thread.join` (Python <=3.12 Ctrl-C bug).
  - `GPUI_TESTS_DEADLINE` (from `GPUI_TESTS_JOB_STARTED`, >=5 m under job limit) dumps stacks at +10 s and forces exit 124 at +30 s; heartbeat `GPUI_TESTS_HEARTBEAT` (60 s); Windows uses a kill-on-close Job Object. Stop background children so Linux overlays unmount.
  - Batching: macOS <=24/process (`MACOS_ISOLATED_TESTS`, `race_lab::` isolated; `secret_service`/`bundle_script::` serial); Linux/Windows <=4 (`race_lab::` first, 2x on Windows). Keep doctest Cargo flags identical to lib tests (`test-features`/`UNIFY_CRATES`, filtered via `rustdoc.rs` + Windows `@file`).
  - Linux shards: `LIBTEST_WAITING_TESTS` use 2 timer lanes; shard 12 runs `attached_linux` after libtests (`host.pump_until`/`server_applies_gpuis_requests`, never `engine.sync()`, lint `x11-sync-on-another-connection`); tune weights from multi-run medians.
  - Windows (`windows / check`): `test-runner.py windows --in-place` (`plan.py --full`) streams harnesses & `GPUI_WINDOWS_CHECKS` serially while compiling, with desktop-free slow tests (`WINDOWS_BESIDE_HARNESSES_WEIGHTS`) alongside. `scripts/platform/windows/installer-check.ps1` shards `1`–`7` run in 4 jobs/CPU in releases.
  - macOS harnesses: `cargo test --locked -p app --test macos_harnesses -- <name> [--only=<substr>]` (or `attached_macos -- --only=<substr>`). `attached_macos` is the barrier; `webkit_native` (`ARDIA_WEBKIT_NATIVE_PART`), `webkit_tab_stores`, and `scale` (`ARDIA_SCALE_PART`) run in parallel lanes using numbered `own_folder` dirs (parallel harnesses must isolate dirs/ports and never take focus). `crates/engine/tests/kept_panels.mm` needs `ARDIA_TEST_DESKTOP=1` locally; mock `isOnActiveSpace` on CI's shared session; `webkit_exit_teardown` isolates full-screen teardown per child process.

CI helpers: `scripts/ci/ensure-timeout.sh` supplies `timeout` on runners without it, `scripts/ci/tsx-test-loader.mjs` runs TypeScript tests, and `scripts/platform/linux/rustc-threads.sh` runs the compiler frontend on 8 threads in unversioned arm64 builds.
