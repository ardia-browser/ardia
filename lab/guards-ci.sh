set -uo pipefail
t() { n=$1; shift; timeout 400 "$@" > "/tmp/$n.log" 2>&1; echo "STEP $n $? $(grep -aE '^ℹ (pass|fail)' /tmp/$n.log | tr '\n' ' ')"; grep -aE '^✖ |exceeds|^    new |dropped to|error\[' "/tmp/$n.log" | sort -u | head -8 | cut -c1-220; }
t gpui node --test scripts/gpui-invariants.test.mjs & t conv node apps/browser/src/conventions.test.mjs & t parity node scripts/parity-check.mjs & t reach node scripts/lint-render-reach.mjs & wait
t patterns scripts/lint-patterns.sh; tail -2 /tmp/patterns.log | cut -c1-200
exit 0
