# Kill switches

A speed or risky runtime change ships behind a switch when it needs a back-out path without another build. `apps/site/public/switches.json` (served at `https://ardia.dev/switches.json`) holds the remote switch overrides. The legacy React Native desktop switch registry was removed with that app (git history keeps it on `release/legacy-desktop`).

## Rules

- **Bounded count and expiry:** keep at most 9 live switches, each with an `owner`, an `about` line and a `removeBy` date. Delete a switch and its old path once its `removeBy` date arrives, or move the date and say why in the commit.
- Every switch is **on by default** and falls back to the behaviour from before the change when off, with tests covering both paths.
- A switch is **`live`** when it is read at each use rather than cached in state, so a fetched value applies immediately; otherwise it is read once at launch and applies on the next launch.
- Reads are synchronous and never trigger a re-render.

## The file

```json
{ "version": 1, "switches": { "exampleSwitch": false } }
```

Only names the app knows and booleans count; anything else is ignored. Leaving a switch out means on. Editing `apps/site/public/switches.json` is a site deploy (`pnpm -C apps/site run deploy`: an owner-approved public action like any other).

## The request

Remote switches are fetched at most once per launch and only while automatic update checks are on: a plain GET with no cookies, no custom headers, no query string, no ID, a 5 s timeout and a 4 KB cap, cached in `switches-cache.json` for offline use. The same static file goes to everyone and is disclosed in `crates/ardia-ui/src/settings/whats_sent.json`.

## For a bench or a test instance

`ARDIA_SWITCHES="name=off,other=on"` overrides switches for a launch. Engine launch code reads `--ardia-switches` / `ARDIA_SWITCHES` (`engine/ardiacore/src/ardia/core/ac_launch_switches.h`, `engine/ardiacore-linux/src/ardia/core/ac_launch_switches_linux.cc`, `scripts/windows/engine/src/ardia/win/main.cc`), and benchmark harnesses forward it via `scripts/lib/launchEnv.mjs` and `scripts/benchmarks/desktop/launch-env.mjs`. Test instances never fetch remote switches.

## Experiments

An experiment under evaluation stays off by default until `ARDIA_SWITCHES` turns it on for a launch. Like switches, experiments carry an owner and `removeBy` date, and `apps/site/public/switches.json` never names them.

## Staged rollout

A release can also reach people in steps: `scripts/release.sh <version> --phased <seconds>` and the `release` skill's staged rollout steps.
