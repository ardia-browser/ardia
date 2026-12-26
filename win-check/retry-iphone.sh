#!/usr/bin/env bash
set -uo pipefail
device="$(xcrun simctl list devices available -j | python3 -I -c 'import json,sys; d=json.load(sys.stdin)["devices"]; print(next(x["udid"] for k,v in d.items() if "iOS" in k for x in v if x["name"].startswith("iPhone")))')"
xcrun simctl boot "$device" || true
work=$(mktemp -d); bad=0
scripts/ci/rustup.sh target add aarch64-apple-ios-sim || exit 1
scripts/mobile/build-core.sh --force --sim-only --profile mobile-ci > "$work/core" 2>&1 || { tail -60 "$work/core"; exit 1; }
args=(-scheme ArdiaRuntime -destination "id=$device" -derivedDataPath "$work/dd" COMPILER_INDEX_STORE_ENABLE=NO)
tests() { (cd apps/iphone/ArdiaRuntime && xcodebuild build-for-testing "${args[@]}" > "$work/build" 2>&1) || { grep -E "error:" -A6 "$work/build" | head -60; return 9; }
  (cd apps/iphone/ArdiaRuntime && xcodebuild test-without-building "${args[@]}" -only-testing:ArdiaRuntimeTests/RetryClearsUpTests -only-testing:ArdiaRuntimeTests/AdapterTests -only-testing:ArdiaRuntimeTests/AdapterRuleTests > "$work/test" 2>&1); }
said() { grep -E "recorded an issue|Test case.*(passed|failed)|Test .*(passed|failed)|Test run|error:|timed out" "$work/test" | grep -v ProcessAssertion | cut -c1-420 | sort -u | head -"$1"; }
xcrun simctl bootstatus "$device" -b > /dev/null
echo "== with the change"; tests; code=$?; said 60; [ $code = 0 ] || bad=1; echo "exit $code"
[ $code = 9 ] && exit 1
grep -aq "old row goes only after the new one is saved.* passed" "$work/test" || { echo "UNEXPECTED: the test of the saved row didn't pass or run"; bad=1; }
out() {
  if [ -n "${LIST:-}" ]; then python3 -I - "$2" "$3" "$1" <<'Y'
import sys
n=open(sys.argv[1]).read().count(sys.argv[2]); print("ok " if n==1 else f"STALE({n})",sys.argv[3])
Y
  return; fi
  [ -z "${ONLY:-}" ] || [[ "$1" =~ $ONLY ]] || return 0
  local name=$1 file=$2 from=$3 to=$4; cp "$file" "$work/keep"
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  tests; local c=$?; cp "$work/keep" "$file"
  broken="$(grep -aE 'The old row goes.*recorded an issue|RetryClearsUpTests.swift.*(issue|error)|old row goes only after.*recorded an issue|AdapterTests.swift.*(issue|error)' "$work/test" | grep -aoE '(place|answer|arguments?) → [^ ]+( \([^)]*\))?|(RetryClearsUp|Adapter)Tests.swift:[0-9]+:[0-9]+: .*' | cut -c1-260 | sort | uniq -c | head -8)"
  if [ $c != 9 ] && [ $c != 0 ] && [ -n "$broken" ]; then echo "ok, without $name the Retry test fails"; echo "$broken"; else echo "UNEXPECTED: without $name (exit $c)"; grep -aE "issue|error" "$work/test" | head -5 | cut -c1-300; bad=1; fi
}
R=apps/iphone/ArdiaUI/Sources/ArdiaWeb/Downloads/DownloadRetry.swift; T=apps/iphone/ArdiaUI/Sources/ArdiaWeb/Host/WebTab.swift
echo "== taken out, one at a time"
out "closing the tab" $R '    model.closeTab(id: tab.id, goingBackTo: retry.cameFrom)' '    _ = model'
out "removing the old row" $R '    if starts, let started' '    if starts, tab.id.isEmpty, let started'
out "keeping the row of a cancelled retry" $R '    if starts, let started = downloads.items.last?.id {' '    if let started = downloads.items.last?.id {'
out "keeping the last Incognito tab" $R 'guard let model, !tab.isPrivate || model.tabs.tabs.contains(where: { $0.isPrivate && $0.id != tab.id }) else' 'guard let model else'
out "going back to the earlier tab" $R 'goingBackTo: retry.cameFrom' 'goingBackTo: tab.id'
out "leaving the Archive" $R '    if !tab.isPrivate { emptyTabClosed?(tab.id) }' ''
out "waiting after a crash" $T 'if processEnds == earlierEnds { ' 'if processEnds >= earlierEnds { '
Q=apps/iphone/ArdiaRuntime/Sources/ArdiaRuntime/DownloadRecorder.swift
out "waiting until the new row is saved" $Q 'guard await write(record), let replaced' 'guard await write(record) || true, let replaced'
out "removing the old row once" $Q '!removed.contains(replaced) else' 'removed.contains(replaced) || !removed.contains(replaced) else'
out "trying the removal again" $Q 'if await remove(replaced) {' 'if await remove(replaced) || true {'
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
