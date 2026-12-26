#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/../../.." && pwd)
cpu=${1:-x64}
case "$cpu" in
  x64) abi=x86_64 ;;
  arm64) abi=arm64-v8a ;;
  *) echo "Expected x64 or arm64" >&2; exit 64 ;;
esac
pin=$(python3 "$repo/engine/patches/build/chromium-pin.py" commit)
work=$(mktemp -d "${RUNNER_TEMP:?}/ardia-android.XXXXXXXX")
cd "${work:?}"
git clone -q --depth=1 https://chromium.googlesource.com/chromium/tools/depot_tools.git
export PATH="$PWD/depot_tools:$PATH" DEPOT_TOOLS_UPDATE=0
depot_tools/ensure_bootstrap
mkdir chromium
cd chromium
cat > .gclient <<GCLIENT
solutions = [{'managed': False, 'name': 'src',
  'url': 'https://chromium.googlesource.com/chromium/src.git@$pin',
  'custom_vars': {'checkout_pgo_profiles': False, 'source_tarball': False, 'siso_version': 'latest'},
  'custom_deps': {}, 'deps_file': 'DEPS', 'safesync_url': ''}]
target_os = ['android']
target_cpu = ['$cpu']
GCLIENT
gclient sync --no-history --nohooks -j 16
cd src
[[ "$(git rev-parse HEAD)" == "$pin" ]] || { echo "Expected Chromium $pin" >&2; exit 1; }
build/install-build-deps.py --android --no-prompt
gclient runhooks
python3 "$repo/scripts/engine/android/prepare.py" "$PWD"
export PYTHONPATH="$repo/scripts/agent/python-worker-cap${PYTHONPATH:+:$PYTHONPATH}"
gn gen out/Ardia --args="target_os=\"android\" target_cpu=\"$cpu\" is_debug=false symbol_level=0 is_component_build=false chrome_pgo_phase=0"
autoninja -C out/Ardia content_shell_apk content/shell/android:ardia_chromium
python3 "$repo/scripts/engine/android/bundle.py" "$PWD/out/Ardia" "$abi" "$work/engine"
(
  cd "$repo/apps/android"
  sdk="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager"
  ndk=$(sed -n 's/^ndkVersion=//p' ../../packages/mobile-core/android/core.properties)
  "$sdk" "platforms;android-37.0" "build-tools;37.0.0" "ndk;$ndk"
  export CARGO_TARGET_DIR="$repo/target/android" CARGO_BUILD_JOBS=8
  build=(./gradlew --no-daemon --max-workers=8 "-Pardia.core.abis=$abi")
  "${build[@]}" "-PardiaBuildRoot=$work/system" :app:assembleDebug
  tasks=(:app:assembleDebug)
  if [[ "$cpu" == x64 ]]; then tasks+=(:app:assembleDebugAndroidTest); fi
  "${build[@]}" "-PardiaBuildRoot=$work/bundled" "-PardiaChromium=$work/engine" "${tasks[@]}"
)
apk="$work/bundled/app/outputs/apk/debug/app-debug.apk"
base="$work/system/app/outputs/apk/debug/app-debug.apk"
python3 "$repo/scripts/engine/android/check_apk.py" "$base" "$apk" "$abi"
if [[ "$cpu" == x64 ]]; then
  tools/android/avd/avd.py start --avd-config tools/android/avd/proto/android_34_google_apis_x64.textpb
  adb="$ANDROID_HOME/platform-tools/adb"
  "$adb" install "$apk"
  "$adb" install "$work/bundled/app/outputs/apk/androidTest/debug/app-debug-androidTest.apk"
  "$adb" shell am instrument -w com.ardia.browser.chromium.preview.test/com.ardia.android.ChromiumSmoke | tee "$work/smoke.log"
  grep -q 'ARDIA_CHROMIUM_TAB_PASS' "$work/smoke.log"
fi
