#!/usr/bin/env bash
set -uo pipefail
device="$(xcrun simctl list devices available -j | python3 -I -c 'import json,sys; d=json.load(sys.stdin)["devices"]; print(next(x["udid"] for k,v in d.items() if "iOS" in k for x in v if x["name"].startswith("iPhone")))')"
xcrun simctl boot "$device" || true; work=$(mktemp -d)
scripts/ci/rustup.sh target add aarch64-apple-ios-sim || exit 1
scripts/mobile/build-core.sh --force --sim-only --profile mobile-ci > "$work/core" 2>&1 || { tail -40 "$work/core"; exit 1; }
S=$PWD/apps/iphone/ArdiaRuntime/Sources/ArdiaRuntime/SavedDownloads.swift; cd apps/iphone/ArdiaRuntime || exit 1
args=(-scheme ArdiaRuntime SWIFT_SUPPRESS_WARNINGS=NO -destination "id=$device" -derivedDataPath "$work/dd" COMPILER_INDEX_STORE_ENABLE=NO)
round() { xcodebuild build-for-testing "${args[@]}" > "$work/build" 2>&1 || { grep -E "error:" -A4 "$work/build" | head -40; return 9; }
  xcrun simctl bootstatus "$device" -b > /dev/null; xcodebuild test-without-building "${args[@]}" "$@" > "$work/test" 2>&1; local c=$?
  grep -E "recorded an issue|Test run|error:|Expectation" "$work/test" | grep -v ProcessAssertion | cut -c1-300 | sort -u | head -25; return $c; }
echo "== with the fix"; round -only-testing:ArdiaRuntimeTests/SavedDownloadsTests -only-testing:ArdiaRuntimeTests/AdapterTests -only-testing:ArdiaRuntimeTests/RetryClearsUpTests || exit 1
cp "$S" "$work/kept"; bad=0
counter() { cp "$work/kept" "$S"; python3 -I - "$S" "$2" "$3" <<'PY' || { echo "PATTERN $1"; bad=1; return; }
import sys
f,a,b=sys.argv[1:]; s=open(f).read(); assert s.count(a)==1; open(f,"w").write(s.replace(a,b))
PY
  round -only-testing:ArdiaRuntimeTests/SavedDownloadsTests > "$work/said"; local c=$?; [ $c = 9 ] && { echo "NOBUILD $1"; cat "$work/said"; bad=1; return; }
  [ $c = 0 ] && { echo "MISSED $1"; bad=1; } || echo "CAUGHT $1: $(grep -oE 'Test [a-zA-Z]+\(\) recorded' "$work/said" | sort -u | tr '\n' ' ')"; }
counter "only the exact name" 'return fitting.count == 1 ? fitting[0] : nil' 'return nil'
counter "several fit" 'fitting.count == 1 ?' '!fitting.isEmpty ?'
counter "made before" 'created >= record.startedMs - 1000 && ' ''
counter "made after" ' && created <= finished + 1000' ' && finished > 0'
cp "$work/kept" "$S"; [ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
