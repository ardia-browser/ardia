#!/usr/bin/env bash
set -uo pipefail
[ -n "${JAVA_HOME_17_X64:-}" ] && export JAVA_HOME=$JAVA_HOME_17_X64
sdk="${ANDROID_HOME:-$ANDROID_SDK_ROOT}"; miss=(); bad=0
for p in "platforms;android-36" "platforms;android-37.0" "build-tools;37.0.0" "ndk;$(sed -n 's/^ndkVersion=//p' packages/mobile-core/android/core.properties)"; do [ -f "$sdk/${p//;//}/package.xml" ] || miss+=("$p"); done
if [ "${#miss[@]}" -gt 0 ]; then { yes | "$sdk/cmdline-tools/latest/bin/sdkmanager" --licenses >/dev/null; }; "$sdk/cmdline-tools/latest/bin/sdkmanager" "${miss[@]}" >/dev/null; fi
rustup target add aarch64-linux-android >/dev/null 2>&1
scripts/mobile/build-android-core.sh --abi arm64-v8a --host --profile mobile-ci > core.log 2>&1 || { tail -40 core.log; exit 1; }
tests() { (cd apps/android && ARDIA_MOBILE_PREBUILT=1 ./gradlew -Pardia.core.abis=arm64-v8a -Pardia.core.prebuilt=true --daemon --build-cache --parallel "-Dorg.gradle.jvmargs=-Xmx6g" -PardiaBuildRoot=/tmp/android :app:testDebugUnitTest --tests '*DownloadRetriesTest' --tests '*DownloadRecordsTest' --tests '*IncognitoDownloadListTest' --tests '*DownloadConfirmationTest' :engine:testDebugUnitTest --tests '*ShownPageStaysLoadedTest' > /tmp/gradle.log 2>&1); }
said() { grep -E "FAILED|AssertionError|BUILD|tests completed|^e: |What went wrong" -A1 /tmp/gradle.log | grep -v '^--' | cut -c1-300 | head -"$1"; }
echo "== with the change"; tests; code=$?; said 20; echo "exit $code"; grep -q '^e: ' /tmp/gradle.log && exit 1; [ $code = 0 ] || bad=1
python3 -I - <<'P'
import glob,re
for f in sorted(glob.glob('/tmp/android/*/test-results/testDebugUnitTest/*.xml')): print(re.search(r'<testsuite [^>]*',open(f).read()).group(0)[:200])
P
out() {
  if [ -n "${LIST:-}" ]; then python3 -I - "$2" "$3" "$1" <<'Y'
import sys
n=open(sys.argv[1]).read().count(sys.argv[2]); print("ok " if n==1 else f"STALE({n})",sys.argv[3])
Y
  return; fi
  [ -z "${ONLY:-}" ] || [ "$ONLY" = "$1" ] || return 0
  local name=$1 file=$2 from=$3 to=$4 want=$5; cp "$file" /tmp/keep
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  tests; cp /tmp/keep "$file"
  if grep -qE "$want.* FAILED" /tmp/gradle.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; said 12; bad=1; fi
}
B=apps/android/app/src/main/kotlin/com/ardia/android/browse
echo "== taken out, one at a time"
out "closing the tab" $B/DownloadRetries.kt 'if (retryOf != null) closeEmptyTab(tabId)' 'if (retryOf == "") closeEmptyTab(tabId)' onlyATabThatRetryOpened
out "leaving other tabs open" $B/DownloadRetries.kt 'if (retryOf != null) closeEmptyTab(tabId)' 'closeEmptyTab(tabId)' onlyATabThatRetryOpened
out "telling the download which row it replaces" $B/DownloadRetries.kt 'asks(download.copy(retryOf = retryOf))' 'asks(download)' onlyATabThatRetryOpened
out "removing the old row" $B/DownloadCenter.kt '            replacing[record.id]?.let { remove(it) }' '' aRetryRemovesTheFailedRow
out "keeping the row until the download starts" $B/DownloadCenter.kt '    fun ask(download: PageDownload): Boolean = prompts.offer(download)' '    fun ask(download: PageDownload): Boolean = prompts.offer(download).also { download.retryOf?.let { failed -> writes.trySend { remove(failed) } } }' aRetryThatIsDeclined
out "keeping the row when the new one isn't saved" $B/DownloadCenter.kt '            save(record)
            replacing' '            runCatching { save(record) }
            replacing' aRetryKeepsTheFailedRow
out "trying again with the next save" $B/DownloadCenter.kt '        writes.trySend {
            save(record)
            replacing[record.id]?.let { remove(it) }
            replacing.remove(record.id)' '        val old = replacing.remove(record.id)
        writes.trySend {
            save(record)
            old?.let { remove(it) }' aRetryThatCouldNotReplace
out "loading an unloaded tab" packages/phone/android/src/main/java/com/ardia/browser/DevelopmentWebViewEngine.kt '?.also { roster.prime(id) } != null' ' != null' anUnloadedBackgroundTab
(cd apps/android && ./gradlew --stop >/dev/null 2>&1)
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
