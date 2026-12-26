#!/usr/bin/env bash
set -uo pipefail
number=$1 what=$2 build=$3 round=$4; name=$what-$build-$round; case $build in base) app=$BASE;; fix) app=$FIX;; esac
for try in 1 2 3; do
  screen=$((100 + number * 4 + try)); log=$OUT/units/$name.try$try.txt; pictures=$OUT/pictures/$name-$try; mkdir -p "$pictures"
  timeout -k 20 400 xvfb-run -n "$screen" -s "-screen 0 $([[ $what == *-large ]] && echo 2560x1480 || echo 1600x1000)x24" dbus-run-session -- bash ci-more/with-wm.sh node ci-more/check.mjs "$app" "$build" "$pictures" "$what" > "$log" 2>&1 < /dev/null; code=$?
  for one in /proc/[0-9]*; do if tr '\0' '\n' < "$one/environ" 2>/dev/null | grep -qx "DISPLAY=:$screen"; then kill -9 "${one#/proc/}" 2>/dev/null; fi; done
  if [ "$code" = 0 ] && [ "$(grep -ac '^TRY ' "$log")" = 1 ] && ! grep -aqE '^TRY .*(NO RESULT|NOT REACHED)' "$log"; then cp "$log" "$OUT/good/$name.txt"; echo "$(date +%H:%M) good $name, try $try"; exit 0; fi
  echo "$(date +%H:%M) no result: $name, try $try, exit $code: $(grep -a '^TRY ' "$log" | cut -c1-200)"
done
echo "$name" >> "$OUT/broken.txt"; exit 0
