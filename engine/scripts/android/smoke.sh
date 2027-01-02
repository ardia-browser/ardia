#!/usr/bin/env bash
set -euo pipefail

tree=${1:?}
results="$RUNNER_TEMP/ardia-comparison"
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?}}"
cd "$tree/chromium/src"
PATH="$tree/depot_tools:$PATH" tools/android/avd/avd.py start --avd-config tools/android/avd/proto/android_34_google_apis_x64.textpb
adb="$ANDROID_HOME/platform-tools/adb"
"$adb" install "$results/chromium.apk"
"$adb" install "$results/chromium-test.apk"
"$adb" shell am instrument -w com.ardia.browser.chromium.preview.test/com.ardia.android.ChromiumSmoke | tee "$results/smoke.log"
"$adb" exec-out screencap -p > "$results/chromium-smoke.png" || true
grep -q 'ARDIA_CHROMIUM_TAB_PASS' "$results/smoke.log"
