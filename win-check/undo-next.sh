#!/usr/bin/env bash
set -uo pipefail
scripts/agent/ci-status --run 51898602270 --wait --deadline 5400 > /dev/null 2>&1
bash win-check/undo-linux.sh 52528f811d367bed0bb64aefe17a1f8580b2d591
