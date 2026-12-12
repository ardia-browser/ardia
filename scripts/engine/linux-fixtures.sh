#!/usr/bin/env bash
set -uo pipefail
usage='usage: scripts/engine/linux-fixtures.sh [--shard I/N | --only FILE,FILE...] [--jobs N] [--logs DIR]'
jobs=$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4)
logs=""
only=""
shard=1
shards=1
while [ $# -gt 0 ]; do
  case "$1" in
    -h|--help) echo "$usage"; exit 0 ;;
    --jobs) jobs=$2; shift 2 ;;
    --logs) logs=$2; shift 2 ;;
    --only) only=$2; shift 2 ;;
    --shard) case "$2" in */*) shard=${2%/*}; shards=${2#*/} ;; *) echo "$usage" >&2; exit 64 ;; esac; shift 2 ;;
    *) echo "$usage" >&2; exit 64 ;;
  esac
done
if ! [[ "$shard" =~ ^[0-9]+$ && "$shards" =~ ^[0-9]+$ ]] || [ "$shard" -lt 1 ] || [ "$shard" -gt "$shards" ]; then
  echo "$usage" >&2
  exit 64
fi
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root" || exit 1
[ -n "$logs" ] || logs=$(mktemp -d)
mkdir -p "$logs"
export PYTHONDONTWRITEBYTECODE=1
failed=()

mine() {
  awk -v shard="$shard" -v shards="$shards" '(NR - 1) % shards == shard - 1'
}

run_pool() {
  local mode=$1
  shift
  local files=("$@")
  local started=$SECONDS
  local results
  # shellcheck disable=SC2016
  results=$(printf '%s\n' "${files[@]}" | xargs -P "$jobs" -I{} bash -c '
    file=$1
    logs=$2
    name=${file//\//-}
    begun=$(date +%s)
    case "$file" in
      engine/ardiacore-linux/tests/*.py)
        (cd "$(dirname "$file")" && timeout 600 python3 -m unittest "$(basename "$file" .py)") >"$logs/$name.log" 2>&1
        rc=$?
        ;;
      *.py)
        timeout 900 python3 -m unittest discover -s "$(dirname "$file")" -p "$(basename "$file")" >"$logs/$name.log" 2>&1
        rc=$?
        ;;
      *.mjs)
        timeout 600 node --test "$file" >"$logs/$name.log" 2>&1
        rc=$?
        ;;
      *)
        exit 64
        ;;
    esac
    echo "$rc $name $(( $(date +%s) - begun ))"
  ' bash {} "$logs")
  local rc name seconds
  while read -r rc name seconds; do
    [ -n "$name" ] || continue
    if [ "$rc" -eq 0 ]; then
      if [ "$mode" = only ]; then
        echo "ok    ${seconds}s  $name"
      fi
    else
      echo "FAIL  ${seconds}s  $name (exit $rc, $logs/$name.log)"
      tail -40 "$logs/$name.log" | sed 's/^/      /'
      failed+=("$name")
    fi
  done <<<"$results"
  if [ "$mode" = full ] && [ "${#failed[@]}" -eq 0 ]; then
    echo "ok    $((SECONDS - started))s  linux-fixtures (${#files[@]} modules, shard $shard of $shards)"
    sort -k3,3nr <<<"$results" | awk 'NR <= 10 { print "        " $3 "s  " $2 }'
  fi
}

if [ -n "$only" ]; then
  IFS=, read -ra picked <<<"$only"
  for file in "${picked[@]}"; do
    [ -f "$file" ] || { echo "no fixture module $file" >&2; exit 64; }
    case "$file" in
      *.py|*.mjs) ;;
      *) echo "$usage" >&2; exit 64 ;;
    esac
  done
  run_pool only "${picked[@]}"
  if [ "${#failed[@]}" -gt 0 ]; then
    echo "failed: ${failed[*]}"
    exit 1
  fi
  echo "the ${#picked[@]} Linux engine fixture modules this change reaches passed"
  exit 0
fi

all_files=()
if [ -f engine/ardiacore-linux/tests/bootstrap.test.mjs ]; then
  all_files+=(engine/ardiacore-linux/tests/bootstrap.test.mjs)
fi
for dir in \
  engine/chromium/src/chrome/browser/ardia/tests \
  engine/patches/build/tests \
  engine/ardiacore-desktop/tests \
  engine/ardiacore-linux/tests; do
  [ -d "$dir" ] || continue
  while IFS= read -r file; do
    [ -n "$file" ] && all_files+=("$file")
  done < <(find "$dir" -maxdepth 1 -name 'test_*.py' | sort)
done

selected=()
if [ "${#all_files[@]}" -gt 0 ]; then
  while IFS= read -r file; do
    [ -n "$file" ] && selected+=("$file")
  done < <(printf '%s\n' "${all_files[@]}" | mine)
fi

if [ "${#selected[@]}" -gt 0 ]; then
  run_pool full "${selected[@]}"
fi

if [ "${#failed[@]}" -gt 0 ]; then
  echo "failed: ${failed[*]}"
  exit 1
fi
echo "all Linux engine fixtures passed (shard $shard of $shards)"
