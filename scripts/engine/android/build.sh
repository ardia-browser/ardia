#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/../../.." && pwd)
cpu=${1:-x64}
case "$cpu" in
  x64) target=content_shell_test_apk ;;
  arm64) target=content_shell_apk ;;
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
autoninja -C out/Ardia "$target"
if [[ "$cpu" == x64 ]]; then
  out/Ardia/bin/run_content_shell_test_apk \
    --avd-config tools/android/avd/proto/android_34_google_apis_x64.textpb \
    --num-retries=0 -f 'ArdiaNavigationTest#testOneTab' --json-results-file=out/Ardia/results.json
  jq -e '[.per_iteration_data[][][] | .status] == ["SUCCESS"]' out/Ardia/results.json
fi
