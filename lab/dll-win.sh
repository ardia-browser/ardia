set -uo pipefail
out=$PWD/target/dll; mkdir -p "$out"; git diff --stat v0.2.53 HEAD -- crates third_party packages Cargo.lock 2>/dev/null | tail -1; dll=target/x86_64-pc-windows-msvc/ci-package/ardia_app_host.dll
CARGO_INCREMENTAL=0 cargo build --locked --profile ci-package -p ardia-app-host --target x86_64-pc-windows-msvc > "$out/build.log" 2>&1; b=$?; echo "STEP build $b"; [ $b = 0 ] || { grep -A12 "^error" "$out/build.log" | head -40; exit 1; }
cp "$dll" "$out/"; ls -la "$out"
