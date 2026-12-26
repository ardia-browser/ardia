set -uo pipefail
export DEVELOPER_DIR=/Applications/Xcode_27.1.app/Contents/Developer ARDIA_MOBILE_SIM_ONLY=1 ARDIA_MOBILE_PROFILE=mobile-ci CARGO_PROFILE_DEV_DEBUG=0
say() { echo "$(date +%H:%M:%S) $*"; }
limit() { s=$1; shift; perl -e 'setpgrp; $s=shift; $p=fork; if(!$p){setpgrp;exec @ARGV} $SIG{ALRM}=sub{kill "KILL",-$p; exit 124}; alarm $s; waitpid $p,0; exit($?>>8)' "$s" "$@"; }
rustup target add aarch64-apple-ios-sim >/dev/null 2>&1
scripts/mobile/build-core.sh --force --sim-only --profile mobile-ci > "$RUNNER_TEMP/core.log" 2>&1 || { tail -40 "$RUNNER_TEMP/core.log"; exit 1; }
say "== core built"
device=$(xcrun simctl list devices available -j | python3 -c 'import json,sys; d=json.load(sys.stdin)["devices"]; print(next(x["udid"] for k in sorted(d,reverse=True) if "iOS" in k for x in d[k] if "iPhone" in x["name"]))')
cd apps/iphone/ArdiaRuntime
limit 900 xcodebuild build-for-testing -scheme ArdiaRuntime -destination "id=$device" -derivedDataPath "$RUNNER_TEMP/rt" COMPILER_INDEX_STORE_ENABLE=NO -quiet > "$RUNNER_TEMP/build.log" 2>&1 || { grep -E "error:" "$RUNNER_TEMP/build.log" | sort -u | head; exit 1; }
say "== tests built"
for i in $(seq 1 $(( $(sysctl -n hw.ncpu) / 2 ))); do yes > /dev/null & done
for n in 1 2 3; do limit 60 xcrun simctl shutdown "$device" > /dev/null 2>&1; limit 60 xcrun simctl erase "$device"; limit 60 xcrun simctl boot "$device"; limit 180 xcrun simctl bootstatus "$device" -b > /dev/null
limit 420 xcodebuild test-without-building -scheme ArdiaRuntime -destination "id=$device" -derivedDataPath "$RUNNER_TEMP/rt" > "$RUNNER_TEMP/t.log" 2>&1; say "== run $n exit $? $(grep -oE "Test run with [0-9]+ tests in [0-9]+ suites (passed|failed) after [0-9.]+ seconds" "$RUNNER_TEMP/t.log" | head -1)"
grep -E "✘ Test .* failed after|timed out waiting" "$RUNNER_TEMP/t.log" | sort -u | cut -c1-200; grep -E "Test \"(Every order|A suite runs inside)" "$RUNNER_TEMP/t.log" | grep -E "passed|failed" | cut -c1-160; done
jobs -p | xargs kill > /dev/null 2>&1; true
