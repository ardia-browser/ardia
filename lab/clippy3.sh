for c in ardia-engine ardia-ui ardia-app; do scripts/gpui-checks.sh --crates $c clippy > /tmp/cl-$c 2>&1; echo "STEP clippy $c $?"; grep -aE "^error|^warning: unused|^  *-->" /tmp/cl-$c | grep -v third_party | head -12; done
exit 0
