#!/usr/bin/env bash
set -uo pipefail
device="$(xcrun simctl list devices available -j | python3 -I -c 'import json,sys; d=json.load(sys.stdin)["devices"]; print(next(x["udid"] for k,v in d.items() if "iOS" in k for x in v if x["name"].startswith("iPhone")))')"
echo "device $device"
xcrun simctl boot "$device" || true
work=$(mktemp -d)
(cd apps/iphone/ArdiaUI && swift test --disable-index-store --filter "SavedBackListTests|StoredPagesClearTests" > "$work/ui" 2>&1) &
ui=$!
scripts/ci/rustup.sh target add aarch64-apple-ios-sim || { echo "no simulator target"; exit 1; }
scripts/mobile/build-core.sh --force --sim-only --profile mobile-ci > "$work/core" 2>&1 || { tail -60 "$work/core"; exit 1; }
cd apps/iphone/ArdiaRuntime || exit 1
args=(-scheme ArdiaRuntime SWIFT_SUPPRESS_WARNINGS=NO -destination "id=$device" -derivedDataPath "$work/dd" COMPILER_INDEX_STORE_ENABLE=NO)
xcodebuild build-for-testing "${args[@]}" > "$work/build" 2>&1 || { grep -E "error:" -A6 "$work/build" | head -60; tail -15 "$work/build"; exit 1; }
xcrun simctl bootstatus "$device" -b > /dev/null
xcodebuild test-without-building "${args[@]}" -only-testing:ArdiaRuntimeTests/BackListAfterDeletingHistoryTests -only-testing:ArdiaRuntimeTests/StoppedHistoryMoveTests -only-testing:ArdiaRuntimeTests/PageTitleCommitTests -only-testing:ArdiaRuntimeTests/StoppedRedirectTests > "$work/test" 2>&1
code=$?
grep -E "recorded an issue|Test .*(passed|failed)|Test run|error:|Expectation|timed out" "$work/test" | grep -v ProcessAssertion | cut -c1-500 | sort -u | head -80
echo "xcodebuild exit $code"
wait "$ui"; uicode=$?
grep -E "SavedBackList|cleaning|deleted page|never taken|every choice|error:|Test run|failed" "$work/ui" | cut -c1-400 | head -40
echo "swift test exit $uicode"
[ $code = 0 ] && [ $uicode = 0 ] && echo "ALL AS EXPECTED"
exit $((code + uicode))
