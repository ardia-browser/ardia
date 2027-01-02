# Architecture and Code Map

Built on Chromium (`Chromium Framework.framework`: Chromium + Helium + Ardia patches).

## Stack

- **Desktop (`crates/`)**: Rust + GPUI (`third_party/gpui`; Linux/Windows GPUI: #5416).
  - `app`: `ardia` binary, boot, windows, `control_protocol.rs`, plugins, sync/import, Sparkle, WebKit host (`src/webkit`).
  - `webkit`: WebKit views, page scripts, out-of-process content rules (`content_rules/mac/helper.rs`), site data, plugin bridge (`cargo test -p webkit --locked`).
  - `sync` / `fs`: sync engine/vault/Drive (`cargo test -p sync --locked`; integration in `app` `sync_engine::`) and file handles.
  - `ui` / `state` / `theme` / `telemetry` / `profile`: GPUI views/motion, store, tokens, consent-gated metrics, timing probes.
  - `shell`: standalone Plugins v3 runtime (QuickJS worker + 100 ms watchdog, `oxc` TS/TSX, style compiler, `Snapshot`, `ShellView`, `HostModule`, `NativeWidgetRegistry`, `shell.d.ts`).
  - `engine`: ArdiaCore bridge (`src/macos/bridge.mm` -> `engine/core/src/ardia/core/public/ArdiaCore.h`; `commands.rs`, `events.rs`, `src/page_script.js`; `--mock-engine` / `ARDIA_MOCK_ENGINE=1`).
  - `engine-ipc`: out-of-process framing, `SurfaceHandle`, `EngineEpoch`, `Supervisor`, non-blocking `EngineClient` (`engine-ipc-client-blocking`), `EnginePool` (`spec/engine/out-of-process-architecture.md`, `spec/engine/engine-pool.md`; `ARDIA_ENGINE_OUT_OF_PROCESS=1`).
- **ArdiaCore (`engine/`)**: Chromium owns the process (`BrowserCrApplication`); GPUI runs in its loop. Chrome services in `engine/chromium` (`ac_*`), window/tab layer in `engine/core`. Never script `chrome://`.
- **Shared, mobile, web & CLI**: `spec/data`, `crates/sync-core`, `crates/mobile` -> `apps/ios` (`apps/ios/AGENTS.md`), `apps/android` (`apps/android/README.md`, `mobile/shared`); `apps/site`, `apps/docs`, `apps/dashboard`, `apps/videos`, `infra/`, `extras/`, `plugins/cli` (`spec/data/official-plugins.json`).
- **Patched npm deps**: `patches/` (`pnpm-workspace.yaml`); `pnpm patch <pkg>@<ver> --edit-dir <scratch>` + `scripts/dev/agent/locked pod -- pnpm patch-commit <scratch>`.

## ArdiaCore Code Map

Engine files under `engine/core/src/ardia/core` unless noted:

| Concern | Engine | Desktop (`crates/app/src/`) |
| --- | --- | --- |
| Windows & tabs | `ac_browser.h`, `ac_window_host*.mm`, `ac_web_contents_delegate.mm`, `ac_tab_bridge*.mm`, `ac_browser_window*.mm` | `coordinator.rs`, `tab_lifecycle.rs` |
| Profile lifetime | `ac_window_host.mm` `HoldActiveProfile` (`ScopedProfileKeepAlive`; `engine/patches/build/tests/test_browser_lifetime.py`) | `idle_profiles.rs` |
| Activation & focus | `ardiacore_window.mm`, `ac_window_host_tabs.mm`, `ac_window_host.mm` | `coordinator.rs`, `cli/mod.rs`, `boot.rs` |
| Fullscreen | `ac_browser_window_exclusive_access.mm`, `ac_window_host_tabs.mm` | `acted_full_screen.rs`, `full_screen_menu_bar/mod.rs` |
| PiP | `ac_picture_in_picture.mm`, `ac_invisible_window.mm`, `engine/chromium/.../ardia/pip/`, `engine/core/apply.sh` | `media/pip.rs`, `pip_activation.rs`, `crates/engine/src/macos/pip/ArdiaPiPController.mm` |
| Autofill & perms | `ac_password_prompt.mm`, `ac_browser_window.h`, `ac_autofill_trigger.mm`, `ac_permissions.mm` | `prompts.rs`, `webkit/{autofill,permissions}.rs` |
| Screen/tab share | `ardiacore_tab_media.mm`, `ac_desktop_capture.mm` | `screen_share.rs`, `screen_share/{bar,popups}.rs` |
| Restore & discard | `engine/chromium/.../ac_tab_restore{,_history}.cc` | `tab_lifecycle.rs`, `window_frames.rs` |
| Page script | `ac_page_channel{,_held}.mm`, `renderer/ac_content_renderer_client.cc` | `page_script.rs`, `crates/engine/src/page_script.js` |

## Call Paths and Engine/WebKit Invariants

- **Calls & APIs**: macOS `commands.rs` -> `bridge.mm` -> `ArdiaCore.h` -> `ardiacore_*.mm`/`ac_*` (events: `events.rs`); Linux/Windows `crates/engine/src/desktop.rs` -> `ac_*` JSON. `ArdiaCore.h`: one class/category per file, `*_internal.h`, exported `ArdiaCore*` (`ardiacore.exports`), no `respondsToSelector:`. Add `ac_*` via `AC_PROFILE_CALL`/`AC_ARGS_CALL` in `engine/chromium/src/chrome/browser/ardia/ac_<domain>.cc` (`BUILD.gn`; private-window calls must pass `offTheRecord: true`, or they use the regular profile, and need `OffTheRecord::kAllow`), verify with `engine/scripts/series-zero-fuzz.py --platform all` (`.agents/guides/engine.md`), wire into `crates/engine`.
- **Page scripts**: macOS Chromium `crates/engine/src/page_script.js`, WebKit `crates/webkit/assets/webkit/*.js`, Linux `engine/ios/page_script.js` (`engine/linux/copies.tsv`). Defer secure-context globals (`MediaKeySystemAccess`, `Notification`, `ServiceWorkerRegistration`) past startup (`page_script.test.mjs`). To find the frame above, read the native `frameElement` getter, stop at a window already seen and limit the steps, because a page can replace `parent` and `frameElement` (#19684).
- **WebKit (macOS)**: `queried_kind` (`crates/webkit/src/permissions.rs`) answers camera/mic/location only, never notifications (top-site leak). Sign-in sharing keeps Google/YouTube cookies grouped with `SID` (preserve Chromium `LSID` on unchecked hosts), plans per-origin `localStorage` diffs atomically, and never deletes Chromium data on skipped WebKit restore. Close views/stores at `NSApplicationWillTerminateNotification` (too late at `PostMainMessageLoopRun`; keep timeout); remove stores via `page::remove_stores` (touches empty `WKWebViewConfiguration` first to avoid crash; ~0.4 s delay).
- **Notifications & hot files**: never escape `%` in `UNMutableNotificationContent`. Shortcuts: `crates/state/src/commands.rs`, `crates/ui/src/keybindings.rs`, `crates/app/src/app_commands.rs`. Re-read hot files before editing (`app_commands.rs`, `control_protocol.rs`, `settings.rs`, `tokens.rs`, `ArdiaCore.h`, `ardiacore_*.mm`, `ac_browser*.mm`).

## Adding a Feature Once

Keep rules, state, timing, and wording in shared code (`state`, `ui`, OS-free `app`). Put only OS syscalls/formats in thin per-OS adapters; query capabilities via `crates/platform`/`crates/state/src/platform.rs`, copy via `platform_copy.rs`, keys via `shortcuts.rs`.

- Wire adapters in `app` via `src/platform/{macos,linux,windows}.rs`, elsewhere via `#[cfg_attr(target_os = ..., path = ...)]`. No shared empty fallbacks or default trait methods.
- Unsupported OS: set `tracked:#N`/`not-applicable:<reason>` + `needs` in `spec/feature-matrix.json`, and also hide it or refuse visibly (`crates/state/src/commands/availability.rs`), so it never silently does nothing. Harmless stubs go in `spec/desktop-stubs/`. Checked by `os-split-outside-adapter`, `adapter-trait-default` (`tools/checks/lint-patterns.sh`; ratchets `tools/lint-rules/ratchet/os-split-outside-adapter`, `tools/lint-rules/adapter-traits.json`), and `tools/checks/parity-check.mjs`.

## Product Design Decisions

- **AI plugin**: zero AI code in base browser; opt-in Plugins v3 plugin on public extension points (`apps/ios/AGENTS.md` for phone exceptions). Chat UX uses T3 Code patterns with Liquid Glass only on user messages/composer (full-width AI answers; equal tab-chip inset; concentric send button).
- **Tabs & sidebar**: long-hover dragged tab opens split view (immediate timer, doesn't reset on stop; first menu item creates group, toggleable in Settings); split-view drag reorders/moves panes; double `Cmd+1..N` resets active tab; group-to-group drop nests; zero post-drop delay; horizontal `simple`/`genius` modes with Settings previews; search box animates only on open/close; onboarding swipe matches profile switcher; pinned tabs != bookmarks (Chrome model).
- **Motion, web & license**: frequent UI instant (no bounce/overshoot), soft springs/glass only for rare transitions. `apps/site`: WebGL Liquid Glass (never on cards, live refraction, no open flash, verify mobile+desktop). `apps/dashboard`: progressive disclosure. Source: Apache-2.0 (`LICENSE.Apache-2.0`); engine builds: GPL-3.0 (`LICENSE`, `NOTICE`).
- **Hangups on macOS** (#16164). `crates/app/src/hangup/macos.rs` turns every SIGHUP into an ordinary quit through a dispatch source, and its signal handler is empty on purpose. Don't call Chromium's handler from ours: it sets the signal back to `SIG_DFL` while it runs, so a second SIGHUP on another thread still ends the process, and it works only once per launch. SIGTERM still goes to Chromium, which has to hear it to end the session (#21100), and a second SIGINT (Ctrl+C) still ends Ardia at once.
