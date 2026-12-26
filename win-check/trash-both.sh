#!/usr/bin/env bash
bash win-check/trash-rule.sh; a=$?
echo "== backlog counter-checks"; bash win-check/undo.sh; b=$?
exit $((a + b))
