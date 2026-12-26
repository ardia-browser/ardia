#!/bin/bash
# Writes apps/iphone/ArdiaUI/Sources/ArdiaSettings/Resources/RustCrateNotices.json: the licence of every third-party Rust
# crate in ArdiaMobileFFI.xcframework, which the iPhone shows under Settings › About › Open Source Licenses › Rust Libraries.
# Usage: scripts/mobile/core-notices.sh [--out FILE] [--check]
# Run scripts/mobile/build-core.sh first. Scans both XCFramework slices and fails on a crate the notices can't cover.
# --check writes nothing and fails when the bundled file differs from a fresh one. Run it after any Cargo.lock change.
# Needs the rust-src component, Python 3.11+ and network access to GitHub for the standard licence texts.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
bundled="$root/apps/iphone/ArdiaUI/Sources/ArdiaSettings/Resources/RustCrateNotices.json"
out="$bundled"
check=0
while (($#)); do
  case "$1" in
    --out) shift; out="${1:?--out needs a file}" ;;
    --out=*) out="${1#--out=}" ;;
    --check) check=1 ;;
    -h|--help) sed -n '2,7p' "$0"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

. "$root/scripts/lib/cargo-path.sh"
ardia_cargo_on_path cargo rustc

cd "$root"
if ! python3 -I -c 'import sys; sys.exit(sys.version_info < (3, 11))'; then
  echo "error: python3 is older than 3.11. Put Python 3.11 or newer first on PATH, then run this again." >&2
  exit 1
fi
framework="$root/packages/mobile-core/ArdiaMobileFFI.xcframework"
if [[ ! -d "$(rustc --print sysroot)/lib/rustlib/src/rust/library" ]]; then
  echo "error: the rust-src component is missing. Run rustup component add rust-src, then run this again." >&2
  exit 1
fi

work="$(mktemp -d "${TMPDIR:-/tmp}/ardia-core-notices.XXXXXX")"
trap 'rm -rf "$work"' EXIT
cargo metadata --quiet --locked --format-version 1 > "$work/metadata.json"
archives=()
trees=()
for slice in ios-arm64 ios-arm64-simulator; do
  target=aarch64-apple-ios
  if [[ "$slice" == ios-arm64-simulator ]]; then
    target=aarch64-apple-ios-sim
  fi
  archive="$framework/$slice/libardia_mobile.a"
  if [[ ! -f "$archive" ]]; then
    echo "error: $archive is missing. Run scripts/mobile/build-core.sh, then run this again." >&2
    exit 1
  fi
  archives+=(--archive "$target" "$archive")
  cargo tree --quiet --locked -p ardia-mobile --target "$target" -e normal --prefix none --format "{p}" > "$work/tree-$target.txt"
  trees+=("$work/tree-$target.txt")
done

fresh="$out"
if [[ $check -eq 1 ]]; then
  fresh="$work/RustCrateNotices.json"
fi
mkdir -p "$(dirname "$fresh")"
python3 -I "$root/scripts/phonon/phonon-notices.py" --json --allow MPL-2.0 --omit-local --omit-proc-macros --root "$root" \
  --metadata "$work/metadata.json" --out "$fresh" "${archives[@]}" "${trees[@]}"
if [[ $check -eq 1 ]]; then
  if ! cmp -s "$fresh" "$bundled"; then
    echo "error: $bundled is out of date. Run scripts/mobile/core-notices.sh, then commit the result." >&2
    exit 1
  fi
  echo "Rust crate notices are up to date"
fi
