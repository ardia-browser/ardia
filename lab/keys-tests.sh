set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
for c in fmt clippy; do scripts/gpui-checks.sh --crates ardia-ui $c > /tmp/$c.log 2>&1; echo "STEP $c $?"; grep -aE -A9 "^error|^Diff" /tmp/$c.log | head -40; done
exit 0
