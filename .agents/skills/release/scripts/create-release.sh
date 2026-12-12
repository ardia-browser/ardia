#!/usr/bin/env bash
set -euo pipefail

usage="usage: create-release.sh <repo> <tag> <asset>... -- <gh release create options>"
repo="${1:?$usage}"
tag="${2:?$usage}"
shift 2
assets=()
while [ $# -gt 0 ] && [ "$1" != -- ]; do
  assets+=("$1")
  shift
done
[ $# -gt 0 ] || { echo "error: $usage" >&2; exit 64; }
shift
die() { echo "error: $*" >&2; exit 1; }
work="$(mktemp -d "${TMPDIR:-/tmp}/create-release.XXXXXX")"
trap 'rm -rf "$work"' EXIT

if gh release view "$tag" -R "$repo" --json isDraft,assets >"$work/release.json" 2>"$work/err"; then
  jq -e '.isDraft == true' "$work/release.json" >/dev/null \
    && die "$tag exists as a draft release; publish or delete it on GitHub before rerunning"
  jq -r '.assets[].name' "$work/release.json" >"$work/names"
  for asset in "${assets[@]}"; do
    name="${asset##*/}"
    grep -qxF "$name" "$work/names" \
      || die "$tag exists but has no $name: an earlier run stopped while it uploaded, so delete $tag on GitHub and publish again"
  done
  echo "PASS  $tag exists with its ${#assets[@]} assets: an earlier run created it, so nothing is uploaded again"
  exit 0
fi
grep -qi 'not found' "$work/err" || die "couldn't read $tag from $repo: $(cat "$work/err")"
gh release create "$tag" -R "$repo" "$@" "${assets[@]}"
