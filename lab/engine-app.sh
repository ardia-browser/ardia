set -uo pipefail
root=$PWD; out=$PWD/target/engine-app; mkdir -p "$out"; . scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
git log --oneline -2
lib=$(CARGO_INCREMENTAL=0 scripts/linux/build-gpui.sh app-lib --cpu x64 --profile ci-package --native --target-dir "$root/target/lab" 2> "$out/build.log" | tail -1); echo "STEP build $? $lib"; [ -f "$lib" ] || { tail -40 "$out/build.log"; exit 1; }
xz -T0 -3 -c "$lib" > "$out/app.so.xz"; ls -la "$out"
