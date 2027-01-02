# CI runners

Short jobs, vouch gates, and secret-bearing jobs run on GitHub; heavy builds, tests, and unsigned packaging run on Blacksmith. The org shares one GitHub concurrency cap — including only **5 Macs at once** — while Blacksmith is uncapped. Put compile/test/package jobs over ~1 minute on Blacksmith (compare queue + run time, never run time alone).

`ci.yml` plans lanes via `scripts/ci/plan.mjs` and delegates to `_os-macos.yml`, `_os-linux.yml`, `_os-windows.yml`, and `_mobile.yml`.

## GitHub's 5-Mac budget

Reserve GitHub Macs for secrets, unlocked-screen tests (Accessibility/keyboard focus; Blacksmith Macs have locked screens), or pinned macOS versions:
- `agent-check.yml` (`--runner macos-26` / `macos-15`), `release-plugins.yml`, `release-mobile.yml` (`release`/`upload`), `engine-pgo.yml` Mac `train`.
- `_os-macos.yml` `sign`, `ux`, `perf-round`/`perf-gate-stable` (`ux`/perf read `unsigned-macos-arm64` beside `sign` with no secrets), and `test (arm64)`.
- In CI, `_os-macos.yml` `test` runs only when `scripts/ci/mac-keyboard-needed.mjs` flags keyboard/activation files/lines or `full-ci` is set. `build` compiles `question_keeps_keyboard` and `appkit_main_thread` on Blacksmith (`appkit-tests` artifact) — keep Cargo and Metal off `macos-26`.

A nightly release uses all **5 Macs** (`2 sign + 1 ux + 2 perf-round`); a stable uses **4**.

## When a release needs the machines

GitHub queues FIFO with no priority. Start every manual run with `scripts/dev/agent/start-workflow <workflow>.yml --ref <branch>`: it waits while a release holds the machines (`scripts/dev/agent/ci-lane show`; `scripts/release/nightly.mjs` takes and frees the hold). Only a release's own workflows use `gh workflow run`.

## GitHub runners

| Label | Machine | Used for |
| --- | --- | --- |
| `ubuntu-24.04` | 4v, 16 GB | `ci.yml` (`gate`, `rust-verify`, `deny`), `pr-gate.yml`, `maintenance.yml` (`shepherd`, `prune`, `name-frames`, `advisories`, `merged`), short engine/`verify-formal.yml` jobs, `deploy.yml` (`changes`, `telemetry`, `deploy`), `_os-macos.yml` (`ubo-seed`, `perf-verdict`), `_os-linux.yml` & `_os-windows.yml` `sign`, `release.yml` (`signpath-source`, `generalized-tests`, `perf-gate`, `publish`), `release-plugins.yml` (`validate`, x64 `build`, `publish`), `release-mobile.yml` (except `release`/`upload`) |
| `ubuntu-24.04-arm` | arm64 | `release-plugins.yml` arm64 `build`, `engine-pgo.yml` Linux arm64 `train` |
| `xcode-27` | Apple silicon | `release-mobile.yml` `release` (same Xcode 27.1 `DEVELOPER_DIR` pin as `_mobile.yml`) |
| `macos-26` | M1, 3v, 7 GB | `_os-macos.yml` (`sign`, `ux`, `perf-round`, `perf-gate-stable`, `test (arm64)`), `release-plugins.yml` macOS, `release-mobile.yml` `upload`, `engine-pgo.yml` Mac `train`, `maintenance.yml` (`warm-appkit-cache`, `update-cua-driver`) |
| `macos-15` | M1, 3v, 7 GB | Manual compatibility runs (no Cargo cache) |
| `windows-latest` | 4v, 16 GB | `_os-windows.yml` `signpath` (x64), `engine.yml` `win-shell`, `engine-pgo.yml` Win x64 `train`, `maintenance.yml` `film` |
| `windows-2025` | 4v, 16 GB | `_os-windows.yml` release `test (x64)`, `release-plugins.yml` Win x64 `build` |
| `windows-11-arm` | 4v, 16 GB | `_os-windows.yml` `test (arm64)` & `signpath` (arm64), `release-plugins.yml` Win arm64 `build`, `engine-pgo.yml` Win arm64 `train` |

Pin Linux jobs to `ubuntu-24.04` (`ubuntu-latest` is 26.04 and breaks Linux packaging tests). `root-tests` on Blacksmith sets `net.core.fb_tunnels_only_for_init_net=2` and `ARDIA_REQUIRE_CRASH_FIXTURES=1`.

## Blacksmith allowlist (paid)

| Label | Jobs |
| --- | --- |
| `blacksmith-32vcpu-ubuntu-2404` | `engine-android.yml` `chromium` |
| `blacksmith-16vcpu-ubuntu-2404` | `ci.yml` (`rust-build`, `rust-lint`), `_os-linux.yml` `build (x64)`, `_mobile.yml` `android`, `engine.yml` (`pr-tree`, `main-tree`, `pack-linux`), `engine-seed.yml` (`tree-1`..`tree-3`), `engine-pgo.yml` Linux/Win x64 `build` |
| `blacksmith-16vcpu-ubuntu-2404-arm` | `_os-linux.yml` `build (arm64)`, release `package (arm64)` |
| `blacksmith-8vcpu-ubuntu-2404` | `ci.yml` (`checks`, 4 `root-tests` shards, Linux x64 `cli`), `_os-linux.yml` (`fixtures`, release `package (x64)`, `test (x64)`) |
| `blacksmith-8vcpu-ubuntu-2404-arm` | `_os-linux.yml` `test (arm64)`, `ci.yml` Linux arm64 `cli` |
| `blacksmith-4vcpu-ubuntu-2404` | `ci.yml` (12 `rust-tests` shards, `web`), `deploy.yml` (`docs`, `dashboard`, site/bot `build`), `verify-formal.yml` (`prove`, `trust-gate`), `engine.yml` `keepalive`, scheduled `maintenance.yml` (`compare`, `expiry`) |
| `blacksmith-8vcpu-windows-2025` | `_os-windows.yml` CI `test (x64)` |
| `blacksmith-16vcpu-windows-2025` | `_os-windows.yml` `build`, CI `clippy`, CI `check`, release `package` (`scripts/platform/windows/side-by-side.ps1`) |
| `blacksmith-12vcpu-macos-27` | `_os-macos.yml` `build` & CI `clippy`, `_mobile.yml` (`ios`, `ios-ui`), `engine.yml` (`pr-mac`, `main-mac`, `pack-mac`), `engine-seed.yml` (`mac-1`..`mac-4`), `engine-pgo.yml` macOS & Win arm64 `build` |
| `blacksmith-6vcpu-macos-26` | `ci.yml` macOS `cli` (`unit`, `live`, `parity`), `_os-macos.yml` CI `scripts` |
| `blacksmith-6vcpu-macos-27` | `_os-macos.yml` release `test (x64)` (Rosetta 2 hangs on free `macos-26`) |

## Enforcement and runtime invariants

- **Runner checks**: `scripts/ci/runners.test.mjs` validates all labels against `.github/actionlint.yaml` and pins `BLACKSMITH_ALLOWED` (update both and `.agents/guides/testing.md` on routing changes). Keep vouch gates and privileged workflows (`land.yml`, `land-tables.yml`, `vouch-*.yml`, `cla.yml`, `stale.yml`, `engine-command.yml`, `engine-store.yml`) on `ubuntu-24.04` (`.github/land/gate.test.cjs` `REVIEWED_RUNNERS`).
- **Releases & deploys**: keep arm64 deltas parallel with smoke/invariant checks. `_os-windows.yml` release `package` builds x64+arm64 side by side (30m cap), and 4 test jobs/CPU verify SHA-256 across shards `1,6,7`, `2`, `5`, `3,4` (`scripts/ci/workflow-paths.test.mjs`; x64/releases keep 30s installer wait, unversioned arm64 passes `/waitlimit=3000`). `deploy.yml` builds Alpine `app.tar` on the runner — no `RUN` in final Dockerfile stage, no deploy key in build (`scripts/ci/infra-deploy.test.mjs`).
- **Windows desktop & crashes**: Blacksmith Windows VMs have an active desktop (session 1, 1024x768) and no Defender. `test-runner.py` prints `CRASHED with` + thread stacks via `/DEBUG:NONE /DEBUG:SYMTAB`; **never upload crash dumps** (they expose the full process environment).

## Caches

Engine Android builds the Chromium preview separately from the WebView release. For a cold and a warm
measurement, run `scripts/dev/agent/start-workflow engine-android.yml --ref <branch> -f cpu=arm64` twice,
waiting for the first run to finish. Use `cpu=x64` for the emulator. A cache entry holds only the APK, AAR,
JAR and manifest from Ninja, scoped to the PR or dispatch ref, CPU and a digest of the engine inputs.
It can be saved once both app APKs pass validation, including when the later emulator test fails. Every
run syncs Chromium and V8, applies the patches, stages the embedder, runs GN checks and rebuilds both apps.
On a hit look for `Reusing Chromium` in place of Ninja's compile log. The x64 smoke test still has to pass.

- **Turborepo remote cache**: Blacksmith runners only.
- **Mobile**: Android/Rust jobs mount sticky disks (`mobile-core-lint-linux-v1`, `mobile-core-android-linux-v1`, committed only on `main`, `prune-sticky` >20 GiB; stop Gradle/Kotlin daemons before unmount). `_mobile.yml` `ios` caches simulator XCFramework + SwiftPM (`main`-only); Xcode `COMPILATION_CACHE_LIMIT_SIZE` requires a unit (`3G`). Prebuilt Android core (`.github/actions/android-core`) keys via `scripts/ci/mobile-lock-hash.py --android-sources` (iOS `--ios-sources`; `tools/checks/invariants/mobile-core-keys-skip-desktop-crates.mjs` bans `crates/**`), checks via `scripts/platform/mobile/build-android-core.sh --check`, sets `ARDIA_MOBILE_PROFILE=mobile-ci`, and builds all ABIs in one call.
- **Cargo (`.github/actions/rust-env` + `rust-cache-save`)**:
  - Key: `<prefix>-rust-<toolchain>-{main-<lock>-<window|tree> | pr-<N>-<lock>}`. PRs restore newest `main-<lock>-*` via unsaved `-latest` first; forks are read-only. Side-by-side jobs save own `main` keys and fall back to build/check (`rust-lint`, Win `check`/`clippy`, Mac `clippy`), capped once/UTC hour (except `rust-lint`).
  - Cargo 1.100 outputs live in `target/<profile>/build/<package>/<hash>/out` with extensionless fingerprints — trim caches only via `scripts/ci/test-runner.py`, never shell globs. Keep `CARGO_INCREMENTAL=1` on lint jobs and stage `target/windows-incremental` / `target/macos-incremental` (dropping `s-*-working`, restoring mtimes).
  - Paid Windows sets `cache_toolchain: "false"` to overlap background `rustup` with Cargo restore.
  - **Eviction fallback artifacts**: `main` uploads zstd tarballs (`windows-<cpu>-*cargo-*.tar.zst`, `gpui-windows-cargo-cache-x64-*.tar.zst`, `macos-<cpu>-release-cargo-*.tar.zst`) gated by 6h freshness (`windows-cache.sh copy-is-fresh`, `scripts/release/macos-cargo-copy.sh copy-is-fresh`); restore joins 16 parts to a file before untarring and reads `target/gpui-lock-hash` for `UNIFY_CRATES`. Windows saves log `windows-cache-stats.py`.
  - **Unification & Metal**: warm Mac/Windows tests select `test-features` (`harnesses`, `focused-windows`). macOS jobs use `metal: "if-needed"`. `scripts/ci/agent-check-node.sh` skips Node/ast-grep for plain `cargo`.
  - **Pruning**: Blacksmith has a 25 GB 7-day LRU cache (`blacksmith cache list`); `maintenance.yml` `prune` (`scripts/ci/prune-caches.mjs`) manages GitHub's 30 GB cache.

## Cost

GitHub runners are free (public repo). Blacksmith bills allowlisted jobs per minute at half GitHub's rate, scaling with vCPUs (6-vCPU macOS = 20x). Dashboard: `app.blacksmith.sh`.
