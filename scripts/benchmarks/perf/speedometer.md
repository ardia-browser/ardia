# Speedometer 3.1: Ardia against Chrome and Helium

Harness: `scripts/benchmarks/desktop/speedometer.mjs` (`--help`). Issue: #8733.

## Method

- The suite is a checkout of `github.com/WebKit/Speedometer` at `release/3.1`, served from `127.0.0.1` by the
  harness, so no network time enters a run. Official settings: every default suite, 10 iterations, `raf` timing.
- Every run is a fresh hidden instance with its own HOME and profile, started with `open -g -n` (never activated),
  `--disable-backgrounding-occluded-windows --mute-audio` and a 1280x900 window. Ardia runs in its own background
  mode (`ARDIA_BACKGROUND=1`, `ARDIA_DATA_DIR`, `ARDIA_REMOTE_DEBUGGING_PORT`, `--no-onboarding`).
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

mini2: Mac mini (Mac18,5), Apple M6, 12 cores, 24 GB, macOS 27.0 (26A425), 1920x1080 at 60 Hz, on AC. Six rounds,
no failed runs, 1-minute load average 2.1 to 4.2 during the runs (the browser under test included).

| | Ardia 0.3.0 (`main` 633d22b627) | Google Chrome 159.0.8154.59 | Helium 0.23.1.1 |
|---|---|---|---|
| Chromium | 159.0.8154.58 | 159.0.8154.59 | 159.0.8154.58 |
| Score, median (n) | **81.48** (6) | 81.41 (6) | 81.36 (6) |
| Score, best | 81.75 | **81.83** | 81.60 |
| Score, mean ± sd | 81.45 ± 0.25 | 81.47 ± 0.21 | 81.32 ± 0.24 |
| Score, min–max | 80.99–81.75 | 81.24–81.83 | 80.92–81.60 |
| CPU s per run: renderer | 10.7 | 10.4 | 10.6 |
| CPU s per run: browser | 2.3 | 3.9 | 2.2 |
| CPU s per run: GPU | 1.0 | 1.1 | 1.3 |
| CPU s per run: extensions | 1.4 (uBO) | – | 0.6 (uBO) |

The three are tied: medians within 0.12 points with a run-to-run sd of about 0.24, and every range overlaps. No
suite stands apart either; the largest per-suite gaps (NewsSite-Next 24.8 / 26.2 / 25.3 ms, React-Stockcharts-SVG
28.8 / 27.9 / 29.1 ms, Ardia / Chrome / Helium) sit inside their own run-to-run spread.

The 64.16 for Ardia 0.2.50 in the issue is the React Native app on Chromium 158, measured on another Mac. The GPUI
app on Chromium 159 no longer pays that host cost.

## What was ruled out

- **Ardia's page script.** ArdiaCore runs the host's page script (`crates/ardia-engine/src/page_script.js`, 128 KB)
  in the main world of every frame, and every Speedometer suite runs in an iframe. Priced by running the same
  script in every frame of Helium (`--preload`, a no-op `post`), six rounds interleaved: 81.04 with it against
  81.01 without (sd 0.27 and 0.21), and the same renderer CPU. Its capture listeners return early for untrusted
  events, and its mutation observer starts only when the host turns on login or code scanning.
- **Host CPU.** The GPUI browser process uses 2.3 s per run against Helium's 2.2 s and Chrome's 3.9 s; the GPU
  process 1.0 s against 1.3 s and 1.1 s. Nothing in Ardia's host competes with the renderer for a core.
- **uBO.** Ardia's extension process uses 0.8 s more than Helium's over a run, all of it in uBlock Origin (the
  only extension), most likely its first compile of the filter lists in a fresh profile overlapping the run. It
  runs on another core and the scores don't move.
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
`pgo.helium.computer/profiles/macos-arm64/index.json`; the one for 159.0.8154.58 has 1,114,069 functions. Helium's
profile ties Chrome's stock profile here (81.36 against 81.41) and Ardia's (81.48), so swapping profiles alone is not
expected to win; a profile trained on Ardia's own binary with a heavier Speedometer share is the lever left. Every
profile change rebuilds every object file (about 5 hours on a Mac mini, beyond a pull request's 90-minute Engine CI
budget), and training needs a second, instrumented build. The steps:

1. Instrumented tree: `chrome_pgo_phase=1`, `symbol_level=0`, `enable_resource_allowlist_generation=false`, in its own
   out dir beside `out/Release_GN_arm64` (never in it), built through `scripts/agent/engine-build` under the chromium
   lock.
2. Training: the instrumented framework bundled into a scratch Ardia (`build-gpui-macos.sh --framework`), driven by
   this harness with `LLVM_PROFILE_FILE=<dir>/%2m.profraw` passed through `--env`, over Speedometer 3.1, JetStream 3
   and MotionMark, plus a page-load set.
3. `llvm-profdata merge` from the tree's own toolchain into `ardia.profdata`, then `pgo_data_path` in
   `gn_defines.sh` for a `chrome_pgo_phase=2` build.
4. Measure that engine against `main`'s with this harness, interleaved, and land it only if it beats `main` by more
   than the run-to-run spread with no suite slower.
