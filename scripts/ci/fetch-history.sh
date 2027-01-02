#!/usr/bin/env bash
set -euo pipefail

tags=()
if [ "${1:-}" = --tags ]; then
  tags=("+refs/tags/*:refs/tags/*")
  shift
fi

limit=()
if command -v timeout >/dev/null; then limit=(timeout -k 5 "${FETCH_HISTORY_TIMEOUT:-90}"); fi

again() {
  local attempt
  for attempt in 1 2 3; do
    if "$@"; then return 0; fi
    if [ "$attempt" -lt 3 ]; then sleep "$((attempt * ${FETCH_HISTORY_PAUSE:-2}))"; fi
  done
  return 1
}

fetch_once() {
  local depth=()
  if [ "$(git rev-parse --is-shallow-repository)" = true ]; then depth=(--unshallow); fi
  ${limit[@]+"${limit[@]}"} git fetch --quiet --no-tags --no-write-fetch-head --no-recurse-submodules ${depth[@]+"${depth[@]}"} origin "$@"
}

find_branch() {
  found=$(${limit[@]+"${limit[@]}"} git ls-remote origin "refs/heads/$1")
}

again fetch_once "+refs/heads/main:refs/remotes/origin/main" ${tags[@]+"${tags[@]}"}

base=${GITHUB_BASE_REF:-main}
if [ "$base" != main ]; then
  again find_branch "$base"
  if [ -n "$found" ]; then
    again fetch_once "+refs/heads/$base:refs/remotes/origin/$base"
  else
    echo "::notice::The base branch $base is gone from origin, so origin/$base is not fetched"
  fi
fi

for commit in "$@"; do
  if [[ ! $commit =~ ^[0-9a-f]{40}$ || $commit =~ ^0+$ ]]; then continue; fi
  if GIT_NO_LAZY_FETCH=1 git cat-file -e "$commit^{commit}" 2>/dev/null; then continue; fi
  again fetch_once "$commit" || echo "::warning::origin does not serve $commit"
done
