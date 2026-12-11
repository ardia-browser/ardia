# Speedometer 3.1: Ardia against Chrome and Helium

Harness: `scripts/benchmarks/desktop/speedometer.mjs` (`--help`). Issue: #8733.

## Method

- The suite is a checkout of `github.com/WebKit/Speedometer` at `release/3.1`, served from `127.0.0.1` by the
  harness, so no network time enters a run. Official settings: every default suite, 10 iterations, `raf` timing.
- Every run is a fresh hidden instance with its own HOME and profile, started with `open -g -n` (never activated),
  `--disable-backgrounding-occluded-windows --mute-audio`. Chrome and Helium get a 1280x900 window (a 1280x813 and
  1272x830 viewport here). Ardia runs in its own background mode (`ARDIA_BACKGROUND=1`, `ARDIA_DATA_DIR`,
  `ARDIA_REMOTE_DEBUGGING_PORT`, `--no-onboarding`) in its default window (a 1161x801 viewport here); every
  viewport is above Speedometer's minimum, and its iframe is a fixed 800x600 in all three.
- The tab is opened blank over CDP, activated and navigated to the suite. The run waits 20 s after load and refuses
  to start unless the page is visible and at least 850x650 (Speedometer's 800x600 viewport + 50 px).
- Rounds are interleaved and rotated: each round runs every browser once, and the first browser moves each round.
- Per run it records Speedometer's own metrics (Score, per-suite means), the run's length from Speedometer's own
  completion callback (one awaited promise, so nothing polls the page while it runs), and the CPU time each process
  kind of the instance used during the run (`ps` cputime, before and after).
- Run it on a Mac mini, never the owner's working Mac:

```
node scripts/benchmarks/desktop/speedometer.mjs run --suite <Speedometer checkout> --out <dir> --rounds 6 \
  --app ardia=<Ardia.app> --app chrome="<Google Chrome.app>" --app helium=<Helium.app>
node scripts/benchmarks/desktop/speedometer.mjs report --out <dir> --md <file>
```

## Results (2026-12-12)

mini2: Mac mini (Mac18,5), Apple M6, 12 cores, 24 GB, macOS 27.0 (26A425), 1920x1080 at 60 Hz, on AC. Three sessions
of six rounds each, no failed runs, 1-minute load average 2.1 to 5.1 during the runs (the browser under test
included). The table is the last session, run with this harness as merged; the first two ran earlier versions of it
(the first polled the page every 2 s for the result, the first two served the suite with `cache-control: no-store`).

| | Ardia 0.3.0 (`main` 633d22b627) | Google Chrome 159.0.8154.59 | Helium 0.23.1.1 |
|---|---|---|---|
| Chromium | 159.0.8154.58 | 159.0.8154.59 | 159.0.8154.58 |
| Score, median (n) | 81.15 (6) | **81.48** (6) | 80.33 (6) |
| Score, best | 81.58 | **82.10** | 81.23 |
| Score, mean ± sd | 81.04 ± 0.54 | 81.32 ± 0.69 | 80.40 ± 0.66 |
| Score, min–max | 80.31–81.58 | 80.40–82.10 | 79.37–81.23 |
| Session 1, median (mean ± sd) | **81.48** (81.45 ± 0.25) | 81.41 (81.47 ± 0.21) | 81.36 (81.32 ± 0.24) |
| Session 2, median (mean ± sd) | **80.20** (80.21 ± 0.25) | 80.16 (80.13 ± 0.07) | 79.90 (79.95 ± 0.20) |
| Run length, s (median) | 15.0 | 14.3 | 14.6 |
| CPU s per run: renderer | 10.8 | 10.5 | 10.8 |
| CPU s per run: browser | 2.5 | 3.8 | 2.3 |
| CPU s per run: GPU | 1.0 | 1.1 | 1.3 |
| CPU s per run: extensions | 1.2 (uBO) | – | 0.6 (uBO) |

No difference was detected, and equivalence is not established. Pairing each round's runs (the browsers ran back to
back in that round) gives these differences in score, mean and 95 % interval (t, n = 6):

| Session | Ardia − Chrome | Ardia − Helium | Helium − Chrome |
|---|---|---|---|
| 1 | −0.01 [−0.28, +0.25] | +0.13 [−0.01, +0.27] | −0.14 [−0.46, +0.18] |
| 2 | +0.08 [−0.21, +0.37] | +0.26 [−0.07, +0.59] | −0.18 [−0.37, +0.00] |
| 3 | −0.28 [−0.66, +0.10] | +0.63 [−0.42, +1.69] | −0.92 [−2.11, +0.28] |

Every interval contains zero. Sessions 1 and 2 put any difference between Ardia and either browser within about
±0.7 % of the score; session 3, with a busier Mac, only within about −0.8 % to +2.1 %. Smaller differences than that
would need more rounds to see. No suite stands apart either; the largest per-suite gaps (NewsSite-Next
24.9 / 25.8 / 25.5 ms, React-Stockcharts-SVG 29.2 / 28.1 / 29.5 ms, Ardia / Chrome / Helium) sit inside their own
run-to-run spread. The whole Mac scores up to 1.3 points differently from session to session; pairing within rounds
keeps that out of the comparison.

The 64.16 for Ardia 0.2.50 in the issue is the React Native app on Chromium 158, measured on another Mac. The GPUI
app on Chromium 159 no longer pays that host cost.

One cost does show, outside the score: a run takes Ardia 15.0 s against 14.3 s for Chrome and 14.6 s for Helium here,
and 15.1 against 14.1 and 14.3 s in session 2. That time falls between Speedometer's timed steps (suite setup and the
roughly 200 iframe loads a run makes), which the score leaves out, and where exactly it goes is not measured yet.
Helium bundles uBO too, so the likely suspects are Ardia's own work in each new frame: installing the page script and
ArdiaCore's script readiness waits. It deserves its own page-load measurement.

## What was ruled out

- **Ardia's page script.** ArdiaCore runs the host's page script (`crates/ardia-engine/src/page_script.js`, 128 KB)
  in the main world of every frame, and every Speedometer suite runs in an iframe. Priced by running the same
  script in every frame of Helium (`--preload`, a no-op `post`), six rounds interleaved on session 1's harness: 81.04 with it against
  81.01 without (sd 0.27 and 0.21), and the same renderer CPU. Its capture listeners return early for untrusted
  events, and its mutation observer starts only when the host turns on login or code scanning.
- **Host CPU.** The GPUI browser process uses 2.5 s per run against Helium's 2.3 s and Chrome's 3.8 s; the GPU
  process 1.0 s against 1.3 s and 1.1 s. These are totals over the run from `ps` before and after, so they show that
  Ardia's host does about as much work as Helium's, not when it ran or on which core; contention with the renderer
  wasn't measured directly. The renderer's own CPU (10.8 s against 10.8 and 10.5) and the paired scores above are
  what point away from it.
- **uBO.** Ardia's extension process uses 0.6 s more than Helium's over a run, all of it in uBlock Origin (the
  only extension), most likely its first compile of the filter lists in a fresh profile overlapping the run. It is a
  separate process, but the same `ps` totals can't say whether it ran alongside the renderer on a busy core; the
  paired scores show no difference from it at the resolution above.
- **Frame timing.** In `raf` mode a step's async time runs from the end of its sync work to a timeout queued in the
  same frame's second rAF callback, so the display link's phase doesn't enter the score; only main-thread work in
  the renderer does.
- **GN flags.** Apart from PGO, `engine/patches/build/gn_defines.sh` matches Helium's `flags.gn` +
  `flags.macos.gn` on everything that reaches the renderer: official build, ThinLTO (the official default),
  `disable_fieldtrial_testing_config=true` in both, no field trial seed for any fresh profile.
  `enable_swiftshader=false` only drops the software GL fallback.

## Where a win has to come from: PGO

Ardia's engine is built with Google's stock profile (`checkout_pgo_profiles` in `01-sync.sh`,
`chrome_pgo_phase=2`). Helium trains its own (`imputnet/helium` `devutils/pgo/`: an instrumented
`chrome_pgo_phase=1` build, crossbench workloads weighted 45 % Speedometer 3, 20 % JetStream 3, 25 % browsing,
5 % MotionMark, 5 % UI, merged with `llvm-profdata`) and publishes it per Chromium version at
`pgo.helium.computer/profiles/macos-arm64/index.json`; the one for 159.0.8154.58 has 1,114,069 functions. Helium,
built with that profile, shows no detectable difference from Chrome or Ardia, both built with Google's (Helium − Chrome
above: every interval contains zero), though the builds differ in more than their profile. Swapping in Helium's
profile alone is therefore not expected to show a win at this harness's resolution; a profile trained on Ardia's own binary with a heavier Speedometer share is the lever left. Every
profile change rebuilds every object file (about 5 hours on a Mac mini, beyond a pull request's 90-minute Engine CI
budget), and training needs a second, instrumented build. The steps:

1. Instrumented tree: `chrome_pgo_phase=1`, `symbol_level=0`, `enable_resource_allowlist_generation=false`, in its own
   out dir beside `out/Release_GN_arm64` (never in it). `scripts/agent/engine-build` only builds the out dir that
   `scripts/lib/paths.sh` names, so it first needs a way to pick and generate a second one under the chromium lock;
   that change comes with the PGO work, not this harness.
2. Training: the instrumented framework bundled into a scratch Ardia (`build-gpui-macos.sh --framework`), with
   `LLVM_PROFILE_FILE=<dir>/%2m.profraw` passed through `--env` and `--no-sandbox` through `--args` (sandboxed
   renderers can't write their profiles). This harness drives the Speedometer 3.1 share; JetStream 3, MotionMark and
   a page-load set need drivers of their own (Helium runs all of them through crossbench).
3. `llvm-profdata merge` from the tree's own toolchain into `ardia.profdata`, then `pgo_data_path` in
   `gn_defines.sh` for a `chrome_pgo_phase=2` build.
4. Measure that engine against `main`'s with this harness, interleaved, and land it only if it beats `main` by more
   than the run-to-run spread with no suite slower.
