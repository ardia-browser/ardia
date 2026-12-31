#!/usr/bin/env bash
# Runs a command with TMPDIR on a fresh APFS RAM disk on macOS, detaching on
# exit and falling back to the SSD with a warning if creation fails.
#
#   scripts/ci/ramdisk-tmpdir.sh <command> [args...]
#   ARDIA_RAMDISK_SECTORS=8388608 scripts/ci/ramdisk-tmpdir.sh <command> [args...]
set -euo pipefail
case "${1:-}" in -h | --help) awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"; exit 0 ;; esac
target=TMPDIR
if [ "${1:-}" = --tests-only ]; then
  target=ARDIA_TEST_TMPDIR
  shift
fi
[ $# -gt 0 ] || { echo "ramdisk-tmpdir: missing command" >&2; exit 64; }

sectors="${ARDIA_RAMDISK_SECTORS:-8388608}"
vol="ardia-ci-tmp-$$-${RANDOM}"
dev=""
mnt=""

cleanup() {
  if [ -n "$dev" ]; then
    if hdiutil detach "$dev" -quiet >/dev/null 2>&1 || hdiutil detach "$dev" -force -quiet >/dev/null 2>&1; then
      dev=""
    fi
  fi
  if [ -n "$mnt" ]; then
    rmdir "$mnt" 2>/dev/null || true
    mnt=""
  fi
}
trap cleanup EXIT

attach_ramdisk() {
  local raw node pending="" status=0
  if ! [[ "$sectors" =~ ^[1-9][0-9]*$ ]]; then
    return 1
  fi
  trap 'pending=TERM' TERM
  trap 'pending=INT' INT
  trap 'pending=HUP' HUP
  raw=$(trap '' TERM INT HUP; exec hdiutil attach -nomount "ram://${sectors}" 2>/dev/null) || status=$?
  dev=${raw%%[[:space:]]*}
  trap - TERM INT HUP
  if [ -n "$pending" ]; then
    kill -s "$pending" "$$"
    return 1
  fi
  [ "$status" -eq 0 ] || return 1
  [ -n "$dev" ] || return 1
  diskutil erasevolume APFS "$vol" "$dev" >/dev/null 2>&1 || return 1
  node=$(mount | awk -v at="/Volumes/${vol}" '$3 == at { print $1 }')
  [ -n "$node" ] || return 1
  chmod 1777 "/Volumes/${vol}" || return 1
  diskutil unmount "$node" >/dev/null 2>&1 || return 1
  mnt=$(mktemp -d /private/tmp/ardia-ram.XXXXXX) || return 1
  mount_apfs -o owners "$node" "$mnt" >/dev/null 2>&1 || return 1
  mkdir "${mnt}/tmp" || return 1
}

if attach_ramdisk; then
  if env "$target=${mnt}/tmp" "$@"; then
    rc=0
  else
    rc=$?
  fi
else
  cleanup
  echo "::warning::Could not create APFS RAM disk (${sectors} sectors); falling back to SSD TMPDIR" >&2
  if "$@"; then
    rc=0
  else
    rc=$?
  fi
fi

exit "$rc"
