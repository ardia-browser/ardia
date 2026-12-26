#!/usr/bin/env bash
set -uo pipefail
D=$(cygpath -u "$AGENT_DOWNLOADS"); mkdir -p in; tar -xzf "$(find "$D" -name artifact.tgz | head -1)" -C in; k=$(find in -name kept.etl | head -1); export MSYS_NO_PATHCONV=1
tracerpt "$(cygpath -w "$PWD/$k")" -o "$(cygpath -w "$PWD/held.xml")" -of XML -y > tr.txt 2>&1 || tail -3 tr.txt
python3 probe-held/refused.py held.xml 2>&1 | cut -c1-900 | sed 's/^/row: /'
