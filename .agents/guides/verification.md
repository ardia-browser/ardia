# Verification, Hidden Instances, and Visual Proof

Optional local verification reference (CI tests every PR). Start from a failing test/repro on the real code path, confirm fail-on-revert, and attach a before/after video for every user-visible change across affected layouts/modes ([Landing](landing.md#visual-proof), [PR media](git-and-prs.md#issues-vouching-pr-media-and-landing), [Push-First Parallel Pipeline](git-and-prs.md#push-first-parallel-pipeline)).

## Picking a Proof Method

| Change | Proof |
| --- | --- |
| Click, drag, focus, shortcut, menu, gesture | `cua-driver` under `scripts/dev/agent/locked pointer --wait 300 -- <script>`, or socket `input` (`ARDIA_TEST_INPUT=1`). |
| Static chrome (sidebar, toolbar, command bar, NTP, Settings) | `scripts/dev/ui-goldens.mjs check` ([Reference images](#reference-images)) + before/after video. |
| Layout, hover, popover, polish | Before/after video (`scripts/dev/agent/film-flow`) + zoomed stills. |
| Animation, flicker, swipe, transition | Max-FPS capture + `ffmpeg` spike crops ([Frame Analysis](#frame-analysis)). |
| Liquid Glass | WindowServer/SCK capture of key windows over an identical backdrop ([Filming](#filming-liquid-glass-and-locked-screen-captures)). |
| Soft glow, shadow, dark gradient | Float readback (`rgba16Float` / `cargo test -p app --lib power_up::platform::glow_pixels`), never 8-bit. |
| Locked screen | `ARDIA_SHOTS=<dir> cargo test -p ui --test shots` + socket state (video still owed before landing). |

Seed `session.json` before launch rather than toggling modes via shortcuts. Attach videos via `gh pr create/edit --attach` (never `media/*`). For Wayland background restore, check hidden page `devicePixelRatio` and viewport before selecting across scaled restarts.

## Never Steal Focus: Hidden Instances

```sh
open -g -n \
  --env ARDIA_BACKGROUND=1 \
  --env ARDIA_DATA_DIR=~/scratch/data \
  --env ARDIA_REMOTE_DEBUGGING_PORT=9222 \
  --env ARDIA_TEST_INPUT=1 \
  /path/to/Ardia.app --args --disable-features=MediaRouter
```

Direct binary: `<app>/Contents/MacOS/ardia --background --data-dir ~/scratch/data [--mock-engine]`.

- **`ARDIA_BACKGROUND=1` is mandatory** (`open -g` alone steals focus): runs `BackgroundOnly`, parks windows at layer `-1000000`; `lsappinfo front` must never show your PID.
- **Keep Cast off**: `--args --disable-features=MediaRouter` avoids macOS local-network prompts (auto-added by `scripts/lib/instance.mjs`, `scripts/dev/agent/film-flow`, test lab unless `cast: true` / `ARDIA_TEST=mediaRouteProvider`). Check TCC prompts: `log show --last 30m --style compact --predicate 'subsystem == "com.apple.TCC" AND eventMessage CONTAINS "AUTHREQ_PROMPTING"'` (ignore startup `"showing the prompt for com.ardia.browser"`).
- **Hidden-mode limits**: cannot activate, take key focus, show onboarding, or show native `NSMenu`/`NSAlert`/open-save panels (`InstallModals()` in `crates/engine/src/macos/bridge.mm`). Film those visibly under `scripts/dev/agent/locked pointer` on an unlocked test Mac (onboarding: persistent `cua-driver mcp` `start_recording`, allow 7–11 s launch, crop to window).
- **macOS 27 `BackgroundOnly` hide**: `bridge.mm` answers with `unhideWithoutActivation`; check `NSApp.isHidden` if a hidden window never appears onscreen.
- **Short private `ARDIA_DATA_DIR` under `~`**: `ArdiaControl.sock` fails silently past 100 B (`~82` B max); world-writable parents (`/tmp`) are refused.
- **Never touch user data**: never touch live profiles, keychain, sync folders, general pasteboard, `~/Downloads`, `~/Documents`, `~/Desktop`, permission dialogs, or global shortcuts. On copied profiles, delete `Chromium/Singleton*` and `Chromium/ardia-profile-owner` and disable sync first.
- **Old/WebUI Linux (`<= 0.2.50`, `lib/ardia/ui`)**: ignores `ARDIA_DATA_DIR`; run under `env -i` with scratch `HOME`/`XDG_*` + `--user-data-dir=<scratch>` (`scripts/platform/linux/smoke.mjs`, `scripts/platform/linux/drm-check.mjs`, `scripts/platform/linux/smoke-webui.mjs`).
- **LaunchServices cleanup**: call `ardia_ls_forget <path>` (`scripts/lib/launchservices.sh`) or `forgetApps` (`scripts/lib/launchservices.mjs`) right before deleting any scratch `.app` (and in `EXIT` traps); clean strays via `scripts/lib/launchservices.sh sweep [--dry-run]`. URL/Finder handler tests need unique bundle ID + `LSEnvironment` + `lsregister -f`.
- **Camera/mic**: ad-hoc sign without device entitlements; pass `--use-fake-device-for-media-stream` on visible copies (default in hidden copies).

## Driving a Hidden GPUI Build

- **Control socket & `input`**: `<data dir>/ArdiaControl.sock` takes NDJSON (`{"method":"methods"}`); background refuses `eval_command` (use dedicated methods or seed `session.json`). With `ARDIA_TEST_INPUT=1`, `input` takes window points from top-left (`move|leave|click|down|up|drag|scroll|key|text`); `"native":true` posts AppKit events on macOS (including right-button gestures; seed `cliControl: true` for `status`), refused on Linux/Windows. Wait for settled bounds (`steady` in `tools/checks/ux-invariants.mjs`) after row moves.
- **Clipboard**: macOS `ARDIA_BACKGROUND=1` reads external pasteboard as empty — seed via in-app Copy (⌘⇧C). Linux/Windows UI uses an isolated clipboard (`App::isolate_clipboard`; Linux pages too with `ArdiaShell.privateClipboard`, else isolate Xvfb/Wayland/VM).
- **Packaged feature smoke**: `node scripts/dev/verify-packaged-features.mjs --app <path> --out <dir>` checks Content Blocking, uBlock Origin, Updates, Sync copy, and `chrome://extensions` (refuses `/Applications/Ardia.app`). A Mac build signed for distribution refuses `node`, so attach to a running scratch instance instead of passing `--app`: `--attach-data <dir>` (or `--attach-socket <path>`), `--cdp-port <n>` and `--check-client` (`scripts/dev/verify-packaged-features-client.c` — never approve `node` or weaken `control_peer.rs`); Windows uses `New-GpuiTestCopy` (`scripts/platform/windows/layout.ps1`). `KNOWN_GAPS` XFAILs only matching symptoms; XPASS fails.
- **Context menus & CDP**: `ARDIA_TEST=contextMenu` + CDP `Input.dispatchMouseEvent` writes `<data>/context-menu.json` and consumes `.pick` (`<label>\t0\n`). `ARDIA_REMOTE_DEBUGGING_PORT` works on scratch dirs only.

## Real Input with `cua-driver` and Shared Locks

- Gate real input/recording on `scripts/dev/agent/locked pointer --wait 300 -- <script>` (cross-machine leases use host fs/PIDs). Verify unlocked screen and target window before every step; abort on first miss.
- **CI**: `macos-26` is unlocked (Blacksmith Macs are locked). Japanese IME on `macos-26` needs a self-activating helper (`TISEnableInputSource`/`TISSelectInputSource`) on first launch (#18443). Linux X11 needs a WM (`scripts/platform/linux/apt-install.sh xvfb openbox xdotool`).
- **`cua-driver` caveats**: layer `-1000000` rejects keyboard/`bring_to_front`; desktop `move_cursor` skips `mouseMoved`; pass `"max_image_dimension": 0` (or match `session` + `capture_id`) and verify via `move_cursor` + `get_cursor_position`; `type_text` needs `x,y`; video needs persistent `cua-driver mcp`.
- **System Accessibility Preferences**: toggle real macOS System Settings (`Accessibility-Settings.extension?Motion` / `?Display`, `activates = false`) via background `AXPress`, verify `NSWorkspace.accessibilityDisplayOptionsDidChangeNotification` from an independent observer, restore afterward, never publish full Settings captures.
- Running `--take` again as the same owner renews the lock. A script started under the lock must not take it again: that is refused. If Settings comes to the front by itself, stop and report it; never force focus back.

## Filming, Liquid Glass, and Locked-Screen Captures

- **Recorder & `ARDIA_FRAME_TAP`**: `scripts/dev/agent/film-flow --scenario <name> --before <app> --after <app> --out <mp4>` (`--list`) drives hidden macOS (`ARDIA_FRAME_TAP`) or Linux (Xvfb) into a 60 fps side-by-side MP4 (Linux captures at 30 fps, so it is no proof of 60 fps motion there) (build macOS via `scripts/platform/macos.sh --release [--runtime-shaders]`). Film in a light/colored theme (never pitch-black unless dark-only bug); Homebrew `ffmpeg` lacks `drawtext` (overlay PNG labels). `ARDIA_FRAME_TAP` captures GPUI layer only (pages/glass appear mid-grey) — verify encoder stderr, frame count, and decoded frames + PTS (trace rows aren't 1:1 with encoded frames).
- **Liquid Glass & locked screen**: capture **key** windows over an identical backdrop (`order(.below, relativeTo:)`, `max_image_dimension: 0`) via WindowServer/SCK, plus non-key surfaces like PiP (`_hasActiveAppearance`; find via `CGWindowListCopyWindowInfo`, layer > 0). SCK: `_ = NSApplication.shared` first, one recorder at a time under `caffeinate -d -u -t 900` + deadline, `desktopIndependentWindow:` only. On locked screens, wrap `screencapture` in `timeout 20` or use `ARDIA_SHOTS=<dir> cargo test -p ui --test shots` + socket state.
- **Platform filming & engine A/B**:
  - Linux: stage engine swaps via `python3 scripts/platform/linux/package.py --out <engine> --app-lib <lib> --stage-only <dir>` (`chrome` -> `ardia`); install runner deps with `scripts/platform/linux/apt-install.sh`.
  - Both sides built on CI: `scripts/dev/agent/film-linux-app` and `scripts/dev/agent/film-macos-app` (`before`, `after`; `--engine <run>` for an unpublished engine). Quitting with another app in front: `scripts/dev/agent/film-mac-quit`.
  - Android: `scripts/dev/agent/film-android`. Linux on GNOME (Wayland): `scripts/dev/agent/film-gnome`. Both film a real session in CI, which Xvfb does not replace.
  - Windows: `scripts/dev/agent/film-windows` runs `scripts/dev/film-windows.ps1 -App <app> -Plan <json> -Scenario <name> -Side before|after -Out <folder>` (it writes `before.mp4` or `after.mp4` there; `-Data <dir in RUNNER_TEMP>` and `-Live` are optional); run `scripts/ci/clear-windows-desktop.ps1` on `windows-11-arm` (use Win11 or `scripts/dev/test-lab/win11-vm.sh`, not Server, for Share/shell). Screen-sharing picker (`engine/desktop-unsupported-ops.json`) is macOS-only.
  - macOS engine A/B: lookup in `engine/prebuilt/macos-arm64.tsv`, verify SHA-256, replace `Chromium Framework.framework`, sign inside-out (framework `--deep`, app with `crates/app/resources/Ardia.entitlements`, strip `com.apple.security.device.*` for camera/mic), prepare both via `prepareApp(..., { adhoc: true, entitlements: INJECTION_ENTITLEMENTS })`, print both SHA-256s, prove old fails.

## Reference Images

`crates/ui/tests/shots/golden.rs` renders sidebar, toolbar, command bar, NTP, and Settings into `tests/shots/goldens/<os>` (macOS/Linux only; no Windows, OS glass/blur, pages, or motion). Run `scripts/dev/ui-goldens.mjs check`, `scripts/dev/ui-goldens.mjs update --only <name>`, or `scripts/dev/ui-goldens.mjs accept <ci-artifact-dir>`, inspect `target/ui-goldens/index.html` before updating, and never loosen the 8 px / 0.2% threshold. CI fails idle harnesses (`DID_NOTHING` in `scripts/ci/test-runner.py`; only `framework_load` is in `IDLE_HARNESSES`).

## Frame Analysis

Check size/FPS with `ffprobe`, extract spike frames (`ffmpeg -v error -i rec.mov -fps_mode passthrough -vf "select='between(n,START,END)',crop=iw*0.50:ih*0.35:iw*0.02:ih*0.05" h/%04d.png`), build a 6–9 frame `xstack` montage, and zoom 2–4× (`scale=iw*2:-1:flags=neighbor`) on before + after for 1 px / corner / glass-lag checks; delete frame dirs afterward.
- Never judge motion from a low-FPS or downscaled recording.

## Performance, Memory & Boundaries

- **Page scroll**: whatever a page script does on `scroll`, `wheel` or in a frame callback runs on every frame of every page. Keep it behind the setting that needs it, and never read layout or computed style per frame. Measure a live heavy page with `node scripts/perf/desktop/scroll-frames.mjs --out <dir> --arm base=<app> --arm fix=<app> --url <name>=<url> --cases <name> --rounds 2`; `--cpu-throttle 4` shows what a slower Mac sees.
- **Scan**: `scripts/dev/agent/scan-recording.sh <recording> <out dir>` writes the native size and frame rate to `probe.txt` and the per-frame brightness difference to `d.txt`; open zoomed crops at its spikes.
- **Renderer memory (`scripts/perf/desktop/xbench.mjs`)**: report renderer count + footprint across distinct sites with separate `--out`/browser names. Never ship renderer-sharing defaults (`--process-per-site`, `--renderer-process-limit`, `ProcessPerSiteUpToMainFrameThreshold` — `alert()`/`beforeunload` freezes sibling tabs; `crates/engine/src/launch/tests/renderer.rs`).
- **Scale & matrix**: check ~400 tabs/profile across multiple profiles on AC power (Battery Saver vs `--energy-saver-fps-limit=30`) and all layouts/modes (vertical/horizontal, docked/floating, minimalism, light/dark, nested groups).
- **Tripwire & hotspots**: [tools/checks/tripwire/README.md](../../tools/checks/tripwire/README.md); `node scripts/perf/telemetry-hotspots.mjs <log.jsonl>... --version <v> [--sample <file> --dsym <Ardia.app.dSYM>]` (matching UUID; 6/min cap ranks sites).
- **Boundaries & telemetry**: untrusted inputs in `tools/checks/security/boundaries.json`; telemetry (`crates/telemetry`) is consent-gated counts/timings/enums only. Update the "What's Sent" copy when adding events or fields, and note in the PR which metric to watch.

## Launch Variables Quick Reference

Defined in `crates/app/src/cli/mod.rs` and `scripts/lib/instance.mjs` (`ARDIA_TEST`/`ARDIA_TRACE`: non-distribution scratch builds with `--use-mock-keychain` only):

- **Core**: `ARDIA_DATA_DIR` (legacy/WebUI Linux `<= 0.2.50` ignore it — [Never Steal Focus](#never-steal-focus-hidden-instances)), `ARDIA_BACKGROUND=1`, `ARDIA_REMOTE_DEBUGGING_PORT`, `ARDIA_MOCK_ENGINE=1`, `ARDIA_TEST_INPUT=1`, `ARDIA_FRAME_TAP=<dir>`, `ARDIACORE_FRAMEWORK=<path>`, `ARDIA_ENGINE_OUT_OF_PROCESS=1`, `ARDIA_ENGINE_BIN=<path>`.
- **Debug-only**: `ARDIA_DEBUG_LOSE_EVENTS_WHILE_FILE=<path>` (`scripts/platform/linux/build.sh app-lib --profile dev`), `ARDIA_GPUI_DEBUG_STALL=after:<frames>[,sticky]` (macOS; `debug.windows`).
- **`ARDIA_INSTANCE=<k=v,...>`**: `chromiumSwitches`, `downloadsDir`, `updateFeed`, `allowAudio`, `allowOcclusion`, `syncFolder`, `sharedFolders`, `officialPluginsFrom`, etc. (`cli/mod.rs`).
- **`ARDIA_SWITCHES=<name=on|off,...>`** (all builds) | **`ARDIA_TRACE`**: `visibility`, `pip`, `pipZoom`, `trafficLights`, `profileGate`.
- **`ARDIA_TEST`**: `keychain=file`, `contextMenu`, `appMenu`, `appDialog`, `controlDoorbell`, `mediaRouteProvider`, `onboarding`, `lowPowerMode`, etc. (`crates/app/src/cli/mod.rs`).
