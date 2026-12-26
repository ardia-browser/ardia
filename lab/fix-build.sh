set -uo pipefail
root=$PWD; mkdir -p target/fixed; . scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
git log --oneline -3; git diff --stat HEAD~1 -- crates | tail -3
lib=$(CARGO_INCREMENTAL=0 scripts/linux/build-gpui.sh app-lib --cpu x64 --profile ci-package --native --target-dir "$root/target/lab" 2> target/fixed/build.log | tail -1); echo "STEP build $? $lib"; [ -f "$lib" ] || { tail -40 target/fixed/build.log; exit 1; }
xz -T0 -3 -c "$lib" > target/fixed/app.so.xz; ls -la target/fixed
