# Kill switches

**Remote back-out is not wired in GPUI.** The legacy React Native registry (`apps/site/public/switches.json` → `https://ardia.dev/switches.json`) was removed with that app (`release/legacy-desktop`). No GPUI crate reads `ArdiaShell.fetchKillSwitches` or `switches-cache.json`; engine `SwitchOn`/`SwitchOverride` (`engine/core/src/ardia/core/ac_launch_switches.h`, `ac_launch_switches.cc`, `engine/linux/src/ardia/core/ac_launch_switches_linux.cc`, `engine/windows/src/ardia/win/main.cc`) reads only launch-time `--ardia-switches` / `ARDIA_SWITCHES`. Setting `false` in `apps/site/public/switches.json` has **no effect** in GPUI until a consumer is wired.

## Rules

- **Bounded & expiring:** ≤9 live switches, each with `owner`, `about`, and `removeBy` date. Delete switch + fallback at `removeBy` (or extend with a reason in the commit).
- **Safe defaults:** on by default; off restores prior behavior; test both paths.
- **Reads:** synchronous, never trigger re-renders. `live` switches read on each use; others read once at launch.

## Launch overrides & experiments

- **Overrides:** `ARDIA_SWITCHES="name=off,other=on"` (forwarded by `scripts/lib/launchEnv.mjs` and `scripts/perf/desktop/launch-env.mjs`). Test instances never fetch remote switches.
- **Experiments:** off by default until enabled via `ARDIA_SWITCHES`; carry `owner` + `removeBy`; never listed in `switches.json`.

## Legacy remote surface (unwired in GPUI)

`apps/site/public/switches.json`, `engine/linux/src/ardia/linux/ac_linux_updates_policy.h`, and `crates/ui/src/settings/whats_sent.json` remain from the legacy design (`{ "version": 1, "switches": { "exampleSwitch": false } }`; unknown keys / non-booleans ignored; omitted = on). Future consumer contract: ≤1 fetch/launch while auto-update checks are on, plain GET (no cookies/headers/query/ID), 5 s timeout, 4 KB cap, cached in `switches-cache.json`. Editing `switches.json` requires an owner-approved deploy (`pnpm -C apps/site run deploy`).

## Staged rollout

Limit blast radius with staged rollouts: `scripts/release/release.sh <version> --phased <seconds>` and the `release` skill's rollout steps.
