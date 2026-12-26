#!/usr/bin/env bash
export CARGO_TERM_COLOR=never
if [ "$1" = counter ]; then python3 win-check/clock-counter.py; e=$?; fi
bash win-check/clock.sh; r=$?
echo "counter=$e"; exit $((r+e))
