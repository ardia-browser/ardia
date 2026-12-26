#!/usr/bin/env bash
end=$((SECONDS + 14)); while [ $SECONDS -lt $end ]; do now=$(date +%s%3N); xwininfo -root -tree 2>/dev/null | grep -iE '"ardia' | grep -oE ' (1000|900)x[0-9]+\+' | grep -oE '1000|900' | sort -u | sed "s/^/$now /"; sleep 0.03; done
