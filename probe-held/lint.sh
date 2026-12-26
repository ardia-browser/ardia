#!/usr/bin/env bash
set -uo pipefail
for k in lint clippy; do scripts/gpui-checks.sh --crates ardia-app $k > /tmp/$k.txt 2>&1; r=$?; echo "row: $k exit $r"; grep -n "folder_watch" /tmp/$k.txt | cut -c1-220 | sed 's/^/row:   /'; [ $r = 0 ] || { grep -aE "^error" -A6 /tmp/$k.txt | cut -c1-220 | head -40 | sed 's/^/row:   E /'; tail -8 /tmp/$k.txt | cut -c1-220 | sed 's/^/row:   T /'; }; done
