#!/usr/bin/env bash
set -uo pipefail
here="$PWD/scripts/agent/keys-film"
out="$PWD/target/film"
work="$RUNNER_TEMP/keys-film"
base=$(cat "$here/base")
mkdir -p "$out/logs" "$work"
rm -rf target/debug
step() {
  local name=$1 rc=0 began=$SECONDS
  shift
  "$@" >"$out/logs/$name.log" 2>&1 || rc=$?
  echo "step $name: exit $rc after $((SECONDS - began))s"
  [ "$rc" = 0 ] || tail -40 "$out/logs/$name.log"
  echo "$rc" >"$work/$name.status"
}
tools() {
  sudo apt-get update -qq
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends xvfb ffmpeg xdotool wmctrl x11-xserver-utils fontconfig fonts-dejavu-core x11-utils openbox
  [ ! -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ] || sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
}
engine() { scripts/linux/fetch-engine.sh --nearest --deepen >"$work/engine.path"; }
blocker() { scripts/linux/fetch-ubo.sh >"$work/ubo.path"; }
app() {
  (cd "$2" && CARGO_INCREMENTAL=0 CARGO_PROFILE_CI_PACKAGE_OPT_LEVEL=2 scripts/linux/build-gpui.sh app-lib --cpu x64 --native --profile ci-package --target-dir "$target") >"$work/$1.path" && cp "$(tail -1 "$work/$1.path")" "$work/$1.so"
}
stage() {
  mkdir -p "$work/$1" "$work/lib-$1" && cp "$work/$1.so" "$work/lib-$1/libardia_app_host.so"
  (cd "$2" && python3 -I scripts/linux/package.py --cpu x64 --out "$(tail -1 "$work/engine.path")" --app-lib "$work/lib-$1/libardia_app_host.so" --allow-host-glibc --stage-only "$work/$1/ardia" --content-blocker "$(tail -1 "$work/ubo.path")")
}
target="$PWD/target"
for name in tools engine blocker; do step "$name" "$name" & done
wait
for name in tools engine blocker; do [ "$(cat "$work/$name.status")" = 0 ] || { echo "$name failed, so no build"; exit 1; }; done
echo "engine: $(tail -1 "$work/engine.path")"
git fetch -q --depth 1 origin "$base" && git worktree add -q --detach "$work/tree" "$base" || { echo "no base"; exit 1; }
step app-before app before "$work/tree"
sleep 1; git diff --name-only --diff-filter=d -z "$base" HEAD | xargs -0 touch -c
step app-after app after "$PWD"
[ -s "$work/after.so" ] && [ -s "$work/before.so" ] || { echo "no app, so no film"; exit 1; }
cmp -s "$work/after.so" "$work/before.so" && { echo "both builds are the same"; exit 1; }
step stage-before stage before "$work/tree"
step stage-after stage after "$PWD"
for side in before after; do
  [ "$(cat "$work/stage-$side.status")" = 0 ] || { echo "no $side package, so no film"; continue; }
  timeout 6m node "$here/keys.mjs" "$out" "$side" "$work/$side/ardia" 2>&1 | tee "$out/$side.log" | cut -c1-6000
done
ls -la "$out" "$out/raw"
exit 0
