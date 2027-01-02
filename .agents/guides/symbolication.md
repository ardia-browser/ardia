# Naming crash and freeze frames

macOS crashes (`native_crash`/`helper_crash`) and `app_freeze` send `image + offset` + UUIDs (`crash_images`, `freeze_images`). Linux crashes use 40-digit GNU build IDs ([Linux](#linux)).

## Freeze stacks

Watchdog sampling (`freeze/watch.rs`, `freeze/macos.rs`, `freeze/walk.rs`, `freeze/mod.rs`, `freeze/cause.rs`, `freeze/load.rs`, `stuck_note.rs`):
- Wakes at 300 ms busy; suspends main thread ≤3× (100 ms apart) to walk ≤32 FP frames (no allocs/locks; skipped under debugger; `samples: 0` on failure).
- `app_active` is cached from main-thread `DidBecomeActive`/`DidResignActive` (state at freeze start, not live).
- `freeze_frames`: compact innermost-first (`s<hex>` shared cache, `C<hex>` Chromium Framework, `A<hex>` Ardia); readers also accept legacy outermost-first objects (≤0.2.53-nightly.3). `freeze_late_frames` holds newest sample if different.
- `wait`/`cause`: `dladdr` on macOS (`freeze/cause.rs`); Linux (`/proc/self/task/<tid>/syscall`) and Windows (syscall stub) set `wait` only. `main_cpu_pct`/`machine_cpu_pct`/`page_ins` (<50 ms omitted) split low-CPU leaves into `page_in` vs `starved`.
- Force-quit freezes send on next launch via `freeze-note` (`freeze_ongoing: true`, original build's frames/UUIDs/`$app_version`, `freeze_ms` ≈ 2,000 vs live 10,000). `signature` = `sig_<hash>` of thread + top 3 own-image frames (`none_main` if none).

## Crash window and intentional drops

`crates/telemetry/src/native_crash/` (`native_crash/window.rs`) counts a crash only if file mtime > monotonic `crashCursor` AND crash time > `crashesSince` (opt-in / ID reset). Four rare drops are intentional: mid-report crash after `crashCursor` saves; Windows first launch before start note hits disk; macOS helper spawned after dead run's last mark; Linux/Windows crash in the exact second opt-in or ID reset occurred.

## Pipeline

1. **Symbols:** Engine CI (`scripts/check/publish-engine.sh`) uploads `ArdiaCore-<key:12>-symbols.tar.xz` + `-uuids.txt` to `engine-<key:12>` (function names only, `symbol_level=0`). `scripts/release/release.sh` uploads `Ardia-<version>-symbols.tar.xz` + `-uuids.txt` to `v<version>` (`.agents/guides/releasing-reference.md` › Engines). For macOS file:line, run `scripts/dev/symbolicate-crash.sh` (`atos`) on macOS.
2. **Hourly job:** `.github/workflows/maintenance.yml` runs `scripts/dev/symbolicate-frames.mjs` on Linux (14 d ClickHouse `reader`, Mach-O/ELF parsing without `atos`, `swift-demangle`/`c++filt`, return addresses at `addr - 1`, writes `sandbox.ardia_frame_symbols`, caches `dist/frame-symbols/maps`, retries `none`/`outside`/`match` after 1 d).
3. **Dashboard:** `apps/dashboard/src/server/frame-symbols.ts` resolves frames (falls back to raw offsets if ClickHouse is down).

## Linux

- **Match only by 40-digit GNU build ID**, never by name (reports: `libardia app.so`/`ardia`; archives: `libardia_app_host.so`/`chrome`). Offset = from lowest `PT_LOAD`.
- **Archives** (`.build-id/<2>/<38>.debug`): `Ardia-<version>-linux-<cpu>-symbols.tar.xz` (≥0.2.53-nightly.3), `ArdiaCore-<key:12>-linux-<cpu>-symbols.tar.xz`. No `-uuids.txt`; scans newest release + last 2 engines in `linux-x64*.tsv` (≤24/run, cached in `maps/<tag>--<archive>.ids`), piped (≤512 MB/entry, never to disk, ELF build ID verified).
- Dashboard `IMAGE_ID` (`apps/dashboard/src/lib/native-frames.ts`) takes UUIDs + 40-digit build IDs. Manual: `scripts/platform/linux/symbolize.py`.

## Ranking, version attribution, and OOMs

- **Ranking:** `node scripts/dev/telemetry-causes.mjs [--build <v> --against <v> --names]` (per 1,000 users); SQL via `node scripts/dev/telemetry-sql.mjs` (`.agents/skills/stats/queries.md`).
- **Version attribution trap:** macOS crashes can name a *newer* version if an update overwrote the running app. Always resolve via `Ardia` build ID in `crash_images` (`scripts/dev/symbolicate-frames.mjs`, `scripts/dev/stats.mjs`, `apps/dashboard/src/server/build-versions.ts`, `apps/dashboard/src/lib/published-builds.ts`; enforced by `scripts/dev/symbols/build-versions.test.mjs`). **Never** trust event-reported versions/IDs (forgable) or `Chromium Framework` UUIDs (shared across versions).
- **OOMs:** stop at `partition_alloc::internal::OnNoMemoryInternal`; `apps/dashboard/src/lib/memory-stop.ts` walks past `PASSES_IT_ON` helpers.

## Builds without a dSYM

Generate a `match` map (`objc` → masked identical `code` → `(by position)`) and upload:
```sh
node scripts/dev/symbols/name-stripped-build.mjs --target <Ardia> --sibling <Ardia> --dsym <DWARF> --out Ardia-<version>-symbol-map.tsv.gz
gh release upload v<version> -R ardia-browser/ardia Ardia-<version>-symbol-map.tsv.gz
```
Hermes and pre-symbol engines stay raw (backfill: `.agents/guides/releasing-reference.md` › Engines).
- Match a binary to its symbols by build ID only, never by name. Never compare offsets between builds.

## Running, secrets, and tests

```sh
set -a; . ~/.config/ardia/telemetry.env; set +a
node scripts/dev/symbolicate-frames.mjs --dry-run
node scripts/dev/symbolicate-frames.mjs --maps <dir>   # needs TRIAGE_CLICKHOUSE_PASSWORD
```
Secrets: `TELEMETRY_CLICKHOUSE_URL`, `TELEMETRY_CLICKHOUSE_READER_PASSWORD`, `TELEMETRY_CLICKHOUSE_SANDBOX_PASSWORD` (missing skips naming without failing). **Never** reuse `TELEMETRY_CLICKHOUSE_ADMIN_PASSWORD` for sandbox (`infra/telemetry/hexclave.deploy.ts` and `infra/dashboard/hexclave.deploy.ts` alias sandbox/triage to admin via `infra/shared.ts` — split into a dedicated secret first). Tests: `node --test scripts/dev/symbols/symbols.test.mjs`.
