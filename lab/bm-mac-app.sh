set -uo pipefail
mkdir -p target/bin; GPUI_CHECKS_OUT=$PWD/target/bundle scripts/gpui-checks.sh bundle > target/bin/build.log 2>&1; b=$?; echo "STEP bundle $b"; [ $b = 0 ] || { tail -30 target/bin/build.log; exit 1; }
[ -x target/bundle/Ardia.app/Contents/MacOS/ardia ] || exit 1; tar -C target/bundle -cJf target/bin/app.txz Ardia.app; ls -la target/bin target/bundle/Ardia.app/Contents/Frameworks
