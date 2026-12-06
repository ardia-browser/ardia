#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd -P)"
app="${1:?usage: build-challenge-helper.sh <Ardia.app>}"
dest="$app/Contents/Helpers"
mkdir -p "$dest"
cp "$root/scripts/local-challenge/sidecar.py" "$dest/ard-challenge-helper"
chmod +x "$dest/ard-challenge-helper"
echo "$dest/ard-challenge-helper"
