# GPUI Fast Checks

Static checks, Clippy, scale gate, and native dialog harnesses for `crates/`.

```sh
scripts/check/check.sh --touched fmt lint clippy   # clippy on touched crates; fmt, ast-grep and render-reach on all
scripts/check/check.sh lint                        # pattern rules + render reach (~seconds; CI gate)
scripts/check/check.sh fmt                         # rustfmt crates/ and third_party/
tools/checks/lint-patterns.sh                    # ast-grep rules + snippet tests
ast-grep test -c .config/sgconfig.yml --skip-snapshot-tests
node tools/checks/lint-render-reach.mjs          # main-thread blocking reachability (~5 s)
```

Setup: `brew install ast-grep` (or `cargo install ast-grep --locked`), Node, and the pinned Rust toolchain.

## 1. Pattern Rules (`ast-grep`) & Baselines

`.config/sgconfig.yml` loads `tools/lint-rules/` (`rules/`, `utils/`, `tests/`) over `crates/`. Error-level findings fail CI; read the rule file in `tools/lint-rules/rules/` for exact patterns. Key families:
- **Rendering / design**: `squared-alpha`, `list-outside-virtual-list`, `flex-text-without-min-width`, `ambient-loop-frame-request`, `sidebar-place-shared-between-pages`, `square-fill-in-rounded-clip`, `no-raw-color-literal`/`const`, `no-raw-box-shadow`, `no-raw-rounded-literal`, `no-raw-text-size`, `no-local-control`, `no-restyle-primitive`, `no-raw-glass-outside-primitives`.
- **Main-thread blocking**: `blocking-in-render`, `sleep-on-main-thread`, `os-secret-on-main-thread`, `blocking-in-foreground-task`.
- **Input / a11y / perf**: `full-cover-listener`, `full-cover-any-drag-listener` (gate on `active_drag_value::<T>()`), `outside-drop-without-an-answer` (`on_dropped_{links,files,items}`), `selected-button` (use `.a11y_tab`), `amount-control-takes-a-value`, `owned-sections-copy` (`shared_sections_for`), `rescan-per-item`, `removal-dispatched-per-item`, `chromium-group-on-open-folder`.
- **Safety & GPUI lifecycle**: `byte-copy-from-field-reference` (copy from the whole struct plus `offset_of!`, never from a pointer to one field, #15943), `wide-pointer-to-data-bytes` (`NSData` promises no alignment: read numbers from a `&[u8]`, #15944), `no-comments`, `debug-print`, `http-client-without-redirect-rule`, `no-raw-libc-dup`, `readdir-without-errno-check`, `no-proc-read-to-string`, `no-pointer-address-map-key`, `unsafe-clamp-bound`, `lock-held-across-self-call`, `silent-platform-answer`, `nested-entity-update`, `dropped-task`, `dropped-subscription`, `weak-upgrade-unwrap`, `unwrap-entity-in-async`, `smol-timer`, `plain-test-with-gpui-context`, plus warnings (`missing-notify`, `consecutive-entity-updates`, `mutate-in-render`, `rc-refcell-view-state`, `string-churn-in-render`, `clone-in-render`, `collect-then-iterate`, `unwrap-on-io`).
- **`process-wide-view-state`**: bans mutable `static` in `ui` (shared across windows and parallel tests); keep state on the owning view/entity/task or `thread_local!`.

**Shrinking baselines** (stale entries fail CI — remove them when fixed):
- `tools/lint-rules/pending.txt` (`<rule> <path> <reason>`) and `tools/lint-rules/allow.txt` (`<rule> <path>::<NAME> <reason>`).
- `tools/lint-rules/ratchet/<rule>/<path>.txt` — update with `tools/checks/lint-patterns.sh --update-ratchet`.
- `tools/checks/invariants/structure-baselines.json` — caps `productionLines` (>600) and `structBools` (>3 `bool` fields); PRs fail only if increasing an over-limit file/struct or lowering a limit.

### Render Reach (`tools/checks/lint-render-reach.mjs`)

Traces calls from main-thread entries (`render*`, `open_*window*`, `&mut App/Window/Context`, `coordinator/ui_host.rs`, `AppCoordinator`) to `blocking-call`, `blocking-call-on-value`, or `sharedHelpers` (reported at caller).
- Background closures listed in `tools/lint-rules/utils/background-arguments.yml` are skipped; main-thread bounce-backs (`post`, `post_under`, `later_under`, `on_main`) are traced.
- Allowlist: `tools/lint-rules/reach-allow.txt` (`<file>::<fn> from <caller> <calls> <reason>`, exact match). Prefer moving work off-main.
- Debug/test: `node tools/checks/lint-render-reach.mjs --from <fn>`, `node --test tools/checks/lint-render-reach.test.mjs`.
- **Blind spots**: upstream callers, macros, fn pointers (`.map(load)`), `Drop`, `run_off_main` fallback, ambiguous/standard method names (watch skipped-count delta), ObjC delegates, worker locks, non-blocking CPU work.

## 2. Clippy & Strict Mode

- `Cargo.toml` `[workspace.lints]` denies Clippy `perf` + `redundant_clone`, `needless_collect`, `large_enum_variant`, `inefficient_to_string`, `unnecessary_to_owned`, `manual_memcpy`, `large_stack_arrays`, `let_underscore_future` (`[lints] workspace = true` in `crates/`; use `#[expect(lint, reason = "..")]`).
- `scripts/check/check.sh clippy` runs `-D warnings` (`ardia-update-verify` needs its own host); without Xcode's `metal`, `scripts/lib/runtime-shaders.sh` adds `--features <dep>/runtime_shaders` ([desktop.md](desktop.md)).
- **Strict mode (debug builds)**: see [Strict mode](../../scripts/perf/README.md#gpui-strict-mode-debug-builds).

## 3. Scale Gate

`crates/ui/tests/scale/cases.rs` runs a headless GPUI browser window at heavy-profile size (4 spaces, 50 tabs, 18 groups) and 4× at 8.3 ms steps. Fails on idle frames, exceeding frame budgets (tab switch 40, profile swipe 60, sidebar toggle 90), or >1.25× + 64 layout-node growth at 4×, printing the requesting call site.

```sh
cargo test -p ui --release --test scale
ARDIA_SCALE_SESSION_DIR=<copy of data dir> cargo test -p ui --release --test scale
```

## 4. Native Quit Dialogs (`scripts/check/check.sh dialogs`)

- **macOS**: runs `cargo test --locked -p app -p test-features --test macos_harnesses -- quit_question_attached` against real AppKit quit alerts (prohibits activation without background guard, 5 s watchdog). Run **without** `ARDIA_BACKGROUND`.
- **Linux / Windows**: runs the GPUI refusal-dialog harness (compiled out on macOS).
