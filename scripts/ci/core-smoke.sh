#!/usr/bin/env bash
set -euo pipefail

cargo build --locked --release -p engine-ffi -p import-ffi
work_dir=$(mktemp -d "${RUNNER_TEMP:-/tmp}/core-smoke.XXXXXX")
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$work_dir"' EXIT
export ARDIA_IMPORT_FFI_PREBUILT=1
flags=(-Wall -Wextra -Werror -pedantic -I crates/engine-ffi/include)
libs=(-lpthread -ldl -lm)
release="${CARGO_TARGET_DIR:-target}/release"
pids=()
logs=()

ARDIA_REQUIRE_IMPORT_CROSSCHECK=rust,linux python3 -I crates/import-core/tests/import-netscape/test_import_netscape.py -v >"$work_dir/import-netscape.log" 2>&1 &
pids+=($!)
logs+=("$work_dir/import-netscape.log")
ARDIA_REQUIRE_IMPORT_CROSSCHECK=rust python3 -I crates/import-core/tests/import-bookmarks/test_import_bookmarks.py -v >"$work_dir/import-bookmarks.log" 2>&1 &
pids+=($!)
logs+=("$work_dir/import-bookmarks.log")
ARDIA_REQUIRE_LINUX_CROSSCHECK=1 python3 -I crates/import-core/tests/linux-sync/test_linux_sync.py -v >"$work_dir/linux-sync.log" 2>&1 &
pids+=($!)
logs+=("$work_dir/linux-sync.log")

(
  cc -std=c11 "${flags[@]}" crates/import-core/tests/c/smoke.c "$release/libardia_core.a" "${libs[@]}" -o "$work_dir/smoke-c"
  "$work_dir/smoke-c"
) >"$work_dir/smoke-c.log" 2>&1 &
pids+=($!)
logs+=("$work_dir/smoke-c.log")
(
  cc -std=c11 "${flags[@]}" crates/import-core/tests/c/import_smoke.c "$release/libardia_import.a" "${libs[@]}" -o "$work_dir/import_smoke-c"
  "$work_dir/import_smoke-c"
) >"$work_dir/import_smoke-c.log" 2>&1 &
pids+=($!)
logs+=("$work_dir/import_smoke-c.log")
(
  c++ -std=c++17 "${flags[@]}" crates/import-core/tests/cpp/smoke.cc "$release/libardia_core.a" "${libs[@]}" -o "$work_dir/smoke-cpp"
  "$work_dir/smoke-cpp"
) >"$work_dir/smoke-cpp.log" 2>&1 &
pids+=($!)
logs+=("$work_dir/smoke-cpp.log")
(
  c++ -std=c++17 "${flags[@]}" crates/import-core/tests/cpp/import_smoke.cc "$release/libardia_import.a" "${libs[@]}" -o "$work_dir/import_smoke-cpp"
  "$work_dir/import_smoke-cpp"
) >"$work_dir/import_smoke-cpp.log" 2>&1 &
pids+=($!)
logs+=("$work_dir/import_smoke-cpp.log")

rc=0
for i in "${!pids[@]}"; do
  status=0
  wait "${pids[$i]}" || status=$?
  cat "${logs[$i]}"
  if [ "$status" -ne 0 ] && [ "$rc" -eq 0 ]; then
    rc=$status
  fi
done
exit "$rc"
