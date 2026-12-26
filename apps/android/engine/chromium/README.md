# Embedded Chromium preview

Engine Android builds Ardia's Compose app with a bundled Chromium engine. It checks out the
desktop Chromium revision from `engine/patches/build/helium-pins.ini` and applies the five
portable patches selected by `scripts/engine/android/prepare.py` in series order. The workflow
rejects missing, duplicate, restricted and offset patches. Chromium sources and binaries stay
on the runner.

Chromium's Android Content Shell supplies the native library, generated JNI bindings, assets
and rendering surface. The build turns those pieces into an AAR. Its manifest includes the
child process services, without the shell launcher or its intent filters. Gradle assigns final
resource IDs, so the packaging step remaps Chromium's resource references to the AAR namespace.
The only launcher is Ardia's. The Rust core, address field, tab strip and settings belong to
the same app as the engine.

The preview builds with `-PardiaChromium=<engine directory>` and one matching
`-Pardia.core.abis=<abi>`. The directory contains `ArdiaChromium.aar`, `abi` and `version`.
The app ID is `com.ardia.browser.chromium.preview`. The Gradle selector disables release
variants and refuses upgrade targets. Normal builds use the system provider.

Ordinary web tabs each hold a Chromium WebContents. Switching tabs moves the shared rendering
surface between them. Private browsing and restored WebView state stay on the WebView path.
A Chromium page cannot create an unmanaged popup. Native Chromium data clearing, session
serialization, permission and blocking integrations, media controls, reading, find, zoom and
tab previews are incomplete. Use a disposable emulator and test data. Removing the preview
package clears its profile.

The x64 job runs the Ardia instrumentation test on Android 14. It opens local pages in two
real browser tabs, verifies the active WebContents and history after a switch, reloads and
closes both tabs. The arm64 dispatch builds the device APK. Each job reports the size
difference between two single-ABI debug APKs. This excludes any estimate of Play download
size. Neither job publishes a release.
