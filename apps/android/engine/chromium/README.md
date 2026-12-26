# One Android tab on Chromium

The Engine Android workflow builds Chromium Content Shell in a fresh checkout. It reads the same
Chromium commit as desktop from `engine/patches/build/helium-pins.ini`. The Android build applies
the five portable patches listed in `scripts/engine/android/prepare.py` in desktop series order.
It rejects a missing patch, a platform restriction, a skipped file or a hunk that moves. A pin
update needs a passing build and test against the new sources.

`content-shell.patch` wires the shell controls to `ChromiumNavigation`. It implements the
`PageNavigation` interface that the Kotlin browser already uses through `Page`. The tab owns
one Chromium `WebContents`. Chromium handles rendering, network requests and history.

On an internal pull request with Engine CI enabled, the x64 job builds the instrumentation APK.
It opens two offline pages in the Android 14 emulator, checks both history directions and reload,
then calls Stop. A missing, skipped or retried test fails the job. A manual arm64 run builds
the standalone shell for a device and skips the emulator. Neither job publishes an APK.

The shell has its own Android application ID and storage. The Gradle app still uses WebView.
Switching the app needs a complete `Page` implementation, including private sessions, saved tabs,
site permissions, content blocking, media and downloads. Desktop window integration and the
desktop Helium patch stack are outside this target.
