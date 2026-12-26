#!/usr/bin/env bash
set -euo pipefail
O=$1; shift; S=$RUNNER_TEMP/both; X=$PWD; mkdir -p "$O"
scripts/linux/apt-install.sh libxcb1-dev libx11-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig-dev libfreetype-dev libasound2t64 libasound2-dev libssl-dev pkg-config lld mold > "$O/apt.txt" 2>&1 & A=$!
git clone -q --filter=blob:none --no-checkout https://github.com/ardia-browser/ardia.git "$S"; cd "$S"
git fetch -q origin "$HEAD_SHA" "$OTHER_SHA"; git checkout -q --detach "$HEAD_SHA"; git config user.name run; git config user.email run@localhost
git merge -q --no-edit "$OTHER_SHA" || python3 "$X/uh-lin/resolve.py" crates/ardia-app/src/idle_profiles.rs
[ -z "$(git diff --name-only --diff-filter=U | grep -v idle_profiles.rs || true)" ]; ! grep -rn '^<<<<<<<\|^>>>>>>>' crates/ardia-app/src
git diff --stat "$HEAD_SHA" -- crates | tail -8; wait $A
L=$(FAST_CI=1 CARGO_INCREMENTAL=0 scripts/linux/build-gpui.sh app-lib --cpu x64 --profile ci-package --target-dir "$RUNNER_TEMP/both-target" 2> >(tail -40 >&2)); L=$(tail -1 <<<"$L"); ls -la "$L"
cd "$X"; APP_LIB=$L bash uh-lin/run.sh "$O" after "$@"
