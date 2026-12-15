#!/bin/bash
set -euo pipefail

root="$(mktemp -d "${TMPDIR:-/tmp}/mobile build.XXXXXX")"
trap 'rm -rf "$root"' EXIT
export HOME="$root/home" TMPDIR="$root/temp files/" CARGO_TARGET_DIR="$root/target"
export PATH="$root/bin:$PATH"
package="$root/packages/mobile-core"
framework="$package/ArdiaMobileFFI.xcframework"
build="$root/scripts/mobile/build-core.sh"
mkdir -p "$root/bin" "$root/scripts/mobile" "$TMPDIR" "$package" "$CARGO_TARGET_DIR/debug"
cp "$(dirname "$0")/build-core.sh" "$build"
git init -q "$root"
ln -s /usr/bin/true "$root/bin/cargo"
ln -s /usr/bin/true "$root/bin/rustc"
for target in aarch64-apple-ios aarch64-apple-ios-sim; do
  mkdir -p "$CARGO_TARGET_DIR/$target/mobile"
  touch "$CARGO_TARGET_DIR/$target/mobile/libardia_mobile.a"
done
cat > "$CARGO_TARGET_DIR/debug/uniffi-bindgen-swift" <<'BINDGEN'
#!/bin/bash
touch "${!#}/ardia_mobileFFI.h" "${!#}/ArdiaMobile.swift"
BINDGEN
cat > "$root/bin/xcodebuild" <<'XCODE'
#!/bin/bash
set -eu
out="${!#}"
mkdir -p "$out"
if [[ -n "${FAIL_BUILD:-}" ]]; then exit 42; fi
if [[ "$*" == *aarch64-apple-ios-sim* ]]; then
  if [[ -n "${NESTED_BUILD:-}" ]]; then
    "$NESTED_BUILD" --force --device-only
  fi
  touch "$out/simulator"
else
  touch "$out/device-only"
fi
XCODE
chmod +x "$CARGO_TARGET_DIR/debug/uniffi-bindgen-swift" "$root/bin/xcodebuild"
"$build" --force
failed=0
FAIL_BUILD=1 "$build" --force --device-only && exit 1
"$build" --check
[[ -f "$framework/simulator" ]] || { echo "failed build replaced the cached simulator slice"; failed=1; }
NESTED_BUILD="$build" "$build" --force
"$build" --check
[[ -f "$framework/simulator" && ! -f "$framework/device-only" ]] || { echo "overlapping builds mixed their slices"; failed=1; }
[[ -z "$(find "$TMPDIR" -mindepth 1 -name 'ardia-mobile-core.*' -print -quit)" ]] || exit 1
[[ $failed -eq 0 ]] || exit 1
echo "failed and overlapping builds preserve a complete mobile core"
