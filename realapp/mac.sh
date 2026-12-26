set -euo pipefail
scripts/agent/film-macos-app before --before "$1" --out target/before
scripts/agent/film-macos-app after --out target/after
mkdir -p target/realapp
node realapp/drive.mjs "$PWD/target/before/Ardia.app" before mac 3 target/realapp
node realapp/drive.mjs "$PWD/target/after/Ardia.app" after mac 5 target/realapp
grep -hE "RESULT|SUMMARY" target/realapp/*/log.txt
