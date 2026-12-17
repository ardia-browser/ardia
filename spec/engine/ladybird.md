# Experimental Ladybird (LibWeb) Engine

Ardia includes an experimental third rendering engine option (`PageEngine::Ladybird` / `EngineMode::Ladybird`) alongside Chromium (`ArdiaCore`) and WebKit (`WKWebView`) on macOS.

## Architecture

Ladybird does not currently ship a public `WebView` framework or stable C embedding API. Instead, Ladybird's macOS bundle (`Ladybird.app`, version `2026.51.1`) splits its browser shell (`ladybird`, Qt6) from its multi-process engine coordinator (`ladybird-hub`), which manages the sandboxed `ladybird-render` (`LibWeb`/`LibJS`), `ladybird-gpu` (Skia compositor), `ladybird-net` (RequestServer), `ladybird-image`, and media helper processes.

Ardia integrates directly with `ladybird-hub` on macOS without Qt or mocks:

1. **Runtime discovery (`crates/ardia-app/src/ladybird/runtime.rs`)**
   Locates `ladybird-hub` in order:
   - `ARDIA_LADYBIRD_HUB` (direct path to `ladybird-hub`)
   - `ARDIA_LADYBIRD_APP` (`<app>/Contents/MacOS/ladybird-hub`)
   - `/Applications/Ladybird.app/Contents/MacOS/ladybird-hub`
   - `~/Applications/Ladybird.app/Contents/MacOS/ladybird-hub`

2. **Mach IPC transport & LibIPC codec (`crates/ardia-app/src/ladybird/mach_ipc.rs`, `protocol.rs`, `hub.rs`)**
   - Registers a Mach bootstrap service (`org.ardia.LadybirdUI.<pid>.<serial>`) and spawns `ladybird-hub` with `--ui-mach-server`, `--ui-pid`, `--ui-info`, and `--profile-path=<ardia_data_dir>/ladybird/<profile>` (or `--temporary-profile` for private/incognito windows).
   - Completes Ladybird's `SELF_TASK_NAME_PORT_MESSAGE_ID` / `IPC_CHANNEL_PORTS_MESSAGE_ID` Mach port handshake and speaks `HubServer` (`0x2518ccc4`) / `HubClient` (`0x657821bc`) directly over Mach inline and out-of-line messages.
   - One `HubSession` runs per Ardia regular profile, plus a temporary-profile hub for incognito windows; all views and hubs shut down cleanly when Ardia exits.

3. **Native CoreAnimation embedding (`crates/ardia-app/src/ladybird/view.rs`, `page.rs`)**
   - `ArdiaLadybirdView` is an `NSView` subclass hosted directly in Ardia's GPUI `web_slot` via `NativeViewHandle`.
   - Hosts a `CALayerHost` sublayer whose `contextId` is bound to the remote CoreAnimation context published by `ladybird-gpu` via `HubClient::view_set_remote_layer`.
   - Forwards AppKit viewport size/scale changes, visibility, focus, mouse/wheel/trackpad gestures, pinch-to-zoom, and keyboard events to `ladybird-hub`.

4. **Engine switching & UI (`crates/ardia-state/src/engines.rs`, `crates/ardia-ui/src/settings/engines.rs`, `crates/ardia-ui/src/site/menus.rs`, `crates/ardia-app/src/ladybird/tabs.rs`)**
   - Selectable globally via Settings -> General -> Engine (`Automatic` / `Chromium` / `WebKit` / `Ladybird`), as the default engine in `Automatic` mode, via per-site rules (`websiteEngines`), via the Site Controls `Opens in` menu, or via the tab context menu (`Open in Ladybird (Experimental)`).
   - Chrome-internal pages (`chrome://`, `ardia://`, `devtools://`, Chrome Web Store) always remain on Chromium.
   - Switching a tab to or from Ladybird tears down the previous engine's view (Chromium `ArdiaCore` tab, `WKWebView`, or `ArdiaLadybirdView`) and materializes the target engine's view in the same tab.

## Supported Features in Ladybird Tabs

- Real `LibWeb` / `LibJS` HTML, CSS, and JavaScript rendering via `ladybird-render` + `ladybird-gpu`
- Remote GPU-composited presentation into Ardia's GPUI window via `CALayerHost`
- Address navigation (`http://`, `https://`, `file://`), reload / bypass-cache reload, stop loading
- Back / forward session history traversal (including cross-engine back navigation)
- Title, URL, loading state, back/forward state, and history visit updates in Ardia's sidebar and toolbar
- Mouse, scroll wheel / precision trackpad, pinch zoom, keyboard, and focus forwarding
- Zoom in / zoom out / reset zoom
- Find in page (`Cmd+F`, next/previous match, match count)
- Tab mute toggle
- Opening links in new tabs and `window.close()`
- Separate persistent profiles per Ardia profile and ephemeral profiles for incognito windows

## Known Limitations & Protocol Coupling

- **External runtime dependency**: Requires `Ladybird.app` (`2026.51.1` IPC layout) installed on macOS (or pointed to by `ARDIA_LADYBIRD_APP` / `ARDIA_LADYBIRD_HUB`). If absent, Ardia warns via a toast and preserves all Chromium and WebKit functionality.
- **IPC protocol version coupling**: `ladybird-hub` does not yet expose a versioned or ABI-stable embedding protocol. Message IDs and struct layouts in `protocol.rs` match Ladybird `2026.51.1`; upgrading `Ladybird.app` across incompatible `HubServer.ipc` / `HubClient.ipc` changes will require updating the message IDs/codecs.
- **macOS only**: Remote `CALayerHost` compositing and Mach port bootstrap are macOS-specific; non-macOS targets compile cleanly with explicit stubs.
- **No extensions, FairPlay/Widevine DRM, or passkeys**: Chrome extensions, uBlock content rules, FairPlay/Widevine protected media, and system passkeys are unavailable in Ladybird tabs.
- **No cross-engine cookie/storage sync or unsaved-work JS probe**: Ladybird maintains its own profile storage directory and does not expose arbitrary JS evaluation over `HubServer.ipc`, so switching to/from Ladybird does not sync cookies/localStorage or probe form dirty state via JS.
- **No embedded DevTools panel, screen sharing, or native context-menu bridge**: DevTools, tab capture/screen share, autofill/password prompts, and custom page context menus remain Chromium/WebKit features.
- **Private AppKit API (`CALayerHost`)**: Remote GPU compositing relies on `CALayerHost` (`setContextId:`), matching Ladybird's own macOS UI (`UI/Qt/PageHostMac.mm`).
