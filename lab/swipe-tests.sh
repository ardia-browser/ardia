set -uo pipefail
if [ "$1" = rust ]; then . scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
r() { cargo test --locked -p "$2" --lib -- ${3} > /tmp/$1 2>&1; echo "STEP $1 $?"; grep -aE "^error|FAILED|^test result|panicked" /tmp/$1 | head -12; grep -aA14 "^error\[" /tmp/$1 | head -50; }
r engine ardia-engine "policy"; r ui ardia-ui "swipe peek_expand_back little_ardia::gestures"; r app ardia-app "page_swipe policy"
else bash scripts/linux/apt-install.sh libglib2.0-dev pkg-config > /tmp/apt 2>&1; python3 -m unittest discover -s engine/ardiacore-desktop/tests -p test_desktop_layer.py > /tmp/dl 2>&1; echo "STEP layer $?"; grep -E "^(OK|FAILED|Ran|FAIL|ERROR)|rror:" /tmp/dl | head -12; python3 scripts/engine/series-zero-fuzz.py --platform all --offsets warn > /tmp/zf 2>&1; echo "STEP patches $?"; grep -iE "swipe-back|fail|error|fuzz" /tmp/zf | head -12; tail -4 /tmp/zf; python3 -m unittest discover -s engine/ardiacore-linux/tests -p test_app_host.py > /tmp/ah 2>&1; echo "STEP linux host $?"; grep -E "^(FAIL|ERROR|OK|FAILED)|rror:" /tmp/ah | head; fi
exit 0
