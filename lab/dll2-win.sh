set -uo pipefail
out=$PWD/target/dll; dll=target/x86_64-pc-windows-msvc/ci-package/ardia_app_host.dll
export PYTHONUTF8=1
build() { mkdir -p "$out/$1"; python lab/stamps.py same || exit 1; CARGO_INCREMENTAL=0 cargo build --locked --profile ci-package -p ardia-app-host --target x86_64-pc-windows-msvc > "$out/$1/build.log" 2>&1; b=$?; echo "STEP build $1 $b"; [ $b = 0 ] || { grep -A12 "^error" "$out/$1/build.log" | head -40; exit 1; }; cp "$dll" "$out/$1/"; git checkout -q -- crates; }
build fixed
git apply -R --ignore-whitespace lab/fix.patch || exit 1; git -c user.name=t -c user.email=t@t commit -qam base; build base
sha256sum "$out"/*/ardia_app_host.dll
