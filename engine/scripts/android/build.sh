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
tree="${ARDIA_ANDROID_TREE:-$work}"
mkdir -p "$tree" "$tree/gradle-home" "$tree/cargo-target"
results="$RUNNER_TEMP/ardia-comparison"
mkdir -p "$results"
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?}}"
export GRADLE_USER_HOME="$tree/gradle-home"
export CARGO_TARGET_DIR="$tree/cargo-target" CARGO_BUILD_JOBS=8
sdk="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager"
ndk=$(sed -n 's/^ndkVersion=//p' "$repo/mobile/core/android/core.properties")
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

cd "$tree"
(
  if [[ ! -d "$tree/depot_tools/.git" ]]; then
    git clone -q --depth=1 https://chromium.googlesource.com/chromium/tools/depot_tools.git "$tree/depot_tools"
  fi
  export PATH="$tree/depot_tools:$tree/depot_tools/.cipd_bin:$PATH" DEPOT_TOOLS_UPDATE=0
  "$tree/depot_tools/ensure_bootstrap" </dev/null
  "$tree/depot_tools/python-bin/python3" --version
  mkdir -p "$tree/chromium"
  cd "$tree/chromium"
  cat > .gclient <<GCLIENT
solutions = [{'managed': False, 'name': 'src',
  'url': 'https://chromium.googlesource.com/chromium/src.git@refs/tags/$version',
  'custom_vars': {'checkout_pgo_profiles': False, 'source_tarball': False, 'siso_version': 'latest'},
  'custom_deps': {}, 'deps_file': 'DEPS', 'safesync_url': ''}]
target_os = ['android']
target_cpu = ['$cpu']
GCLIENT
  gclient sync --no-history --nohooks --reset --force -j 16
  cd src
  [[ "$(git rev-parse HEAD)" == "$pin" ]] || { echo "Expected Chromium $pin" >&2; exit 1; }
  build/install-build-deps.py --android --no-prompt
  gclient runhooks
  python3 "$repo/engine/scripts/android/prepare.py" "$PWD"
  gn_flags=$(python3 "$repo/engine/scripts/android/prepare.py" --gn-args "$cpu")
  PYTHONPATH="$repo/scripts/dev/agent/python-worker-cap${PYTHONPATH:+:$PYTHONPATH}" \
    gn gen out/Ardia --root-target="//ardia/android:all" --args="$gn_flags"
  gn check out/Ardia --root-target="//ardia/android:all" "//ardia/android:*"
) &
prepare=$!
trap 'wait' EXIT
assemble webview :stageChromiumAsm
python3 "$repo/engine/scripts/android/verify_remapper.py" "$work/webview/root/chromium-asm"
wait "$prepare"
trap - EXIT
cd "$tree/chromium/src"
native="$RUNNER_TEMP/ardia-native"
files=(apks/ArdiaChromium.apk ArdiaChromiumJava.aar obj/ardia/android/ardia_chromium_apk.javac.jar
  gen/ardia/android/ardia_chromium_manifest/AndroidManifest.xml)
if [[ ${NATIVE_HIT:-} == true ]]; then
  echo "Reusing Chromium $pin for $cpu"
  (
    cd "$native"
    sha256sum "${files[@]}" | cmp - SHA256SUMS
    cp --parents "${files[@]}" "$tree/chromium/src/out/Ardia/"
  )
else
  (
    export PATH="$tree/depot_tools:$tree/depot_tools/.cipd_bin:$PATH" DEPOT_TOOLS_UPDATE=0
    autoninja -j "$(nproc)" -C out/Ardia ardia/android:ardia_chromium_apk ardia/android:ardia_chromium_aar
    if [[ -n ${GITHUB_OUTPUT:-} ]]; then
      mkdir -p "$native"
      cd out/Ardia
      cp --parents "${files[@]}" "$native/"
      sha256sum "${files[@]}" > "$native/SHA256SUMS"
    fi
  )
fi
if ! python3 "$repo/engine/scripts/android/bundle.py" "$PWD/out/Ardia" "$abi" "$results/engine" "$work/webview/root/chromium-asm"; then
  tar -cf "$results/packaging-inputs.tar" chrome/VERSION out/Ardia/apks/ArdiaChromium.apk \
    out/Ardia/ArdiaChromiumJava.aar out/Ardia/obj/ardia/android/*.javac.jar \
    out/Ardia/gen/ardia/android/ardia_chromium_manifest/AndroidManifest.xml
  exit 1
fi
assemble chromium "-PardiaChromium=$results/engine"
python3 "$repo/engine/scripts/android/check_apk.py" "$results/webview.apk" "$results/chromium.apk" "$abi"
if [[ "$cpu" == x64 ]]; then
  if [[ ${2:-} == --defer-smoke ]]; then
    echo "tree=$tree" >> "${GITHUB_OUTPUT:?}"
  else
    "$repo/engine/scripts/android/smoke.sh" "$tree"
  fi
fi
