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
version=$(sed -n 's/^version = //p' "$repo/engine/patches/build/helium-pins.ini")
work=$(mktemp -d "${RUNNER_TEMP:?}/ardia-android.XXXXXXXX")
results="$RUNNER_TEMP/ardia-comparison"
mkdir "$results"
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?}}"
export CARGO_TARGET_DIR="$repo/target/android" CARGO_BUILD_JOBS=8
sdk="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager"
ndk=$(sed -n 's/^ndkVersion=//p' "$repo/packages/mobile-core/android/core.properties")
"$sdk" "platforms;android-36" "platforms;android-37.0" "build-tools;37.0.0" "ndk;$ndk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$ndk"

assemble() (
  variant=$1
  shift
  cd "$repo/apps/android"
  ./gradlew --no-daemon --max-workers=8 "-Pardia.core.abis=$abi" -PardiaEngineComparison=true \
    "-PardiaBuildRoot=$work/$variant" "$@" :app:assembleDebug :app:assembleDebugAndroidTest
  output="$work/$variant/app/outputs/apk"
  cp "$output/debug/app-debug.apk" "$results/$variant.apk"
  cp "$output/androidTest/debug/app-debug-androidTest.apk" "$results/$variant-test.apk"
)

assemble webview :stageChromiumAsm
python3 "$repo/scripts/engine/android/verify_remapper.py" "$work/webview/root/chromium-asm"
cd "$work"
(
  git clone -q --depth=1 https://chromium.googlesource.com/chromium/tools/depot_tools.git
  export PATH="$work/depot_tools:$work/depot_tools/.cipd_bin:$PATH" DEPOT_TOOLS_UPDATE=0
  "$work/depot_tools/ensure_bootstrap" </dev/null
  "$work/depot_tools/python-bin/python3" --version
  mkdir chromium
  cd chromium
  cat > .gclient <<GCLIENT
solutions = [{'managed': False, 'name': 'src',
  'url': 'https://chromium.googlesource.com/chromium/src.git@refs/tags/$version',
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
  autoninja -j "$(nproc)" -C out/Ardia content_shell_apk content/shell/android:ardia_chromium
)
cd "$work/chromium/src"
if ! python3 "$repo/scripts/engine/android/bundle.py" "$PWD/out/Ardia" "$abi" "$results/engine" "$work/webview/root/chromium-asm"; then
  tar -cf "$results/packaging-inputs.tar" chrome/VERSION out/Ardia/apks/ContentShell.apk \
    out/Ardia/ChromiumJava.aar out/Ardia/obj/content/shell/android/*.javac.jar \
    out/Ardia/gen/content/shell/android/content_shell_manifest/AndroidManifest.xml
  exit 1
fi
assemble chromium "-PardiaChromium=$results/engine"
python3 "$repo/scripts/engine/android/check_apk.py" "$results/webview.apk" "$results/chromium.apk" "$abi"
if [[ "$cpu" == x64 ]]; then
  PATH="$work/depot_tools:$PATH" tools/android/avd/avd.py start --avd-config tools/android/avd/proto/android_34_google_apis_x64.textpb
  adb="$ANDROID_HOME/platform-tools/adb"
  "$adb" install "$results/chromium.apk"
  "$adb" install "$results/chromium-test.apk"
  "$adb" shell am instrument -w com.ardia.browser.chromium.preview.test/com.ardia.android.ChromiumSmoke | tee "$work/smoke.log"
  grep -q 'ARDIA_CHROMIUM_TAB_PASS' "$work/smoke.log"
fi
