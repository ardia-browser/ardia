set -uo pipefail
out=$PWD/target/app-dll; mkdir -p "$out"
CARGO_INCREMENTAL=0 cargo build --locked --profile ci-package -p ardia-app-host --target x86_64-pc-windows-msvc > "$out/build.log" 2>&1; echo "STEP build $?"; grep -aE -A8 "^error" "$out/build.log" | head -30
cp target/x86_64-pc-windows-msvc/ci-package/ardia_app_host.dll "$out/" && ls -la "$out"
exit 0
