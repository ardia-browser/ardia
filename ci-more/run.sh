#!/usr/bin/env bash
set -uo pipefail
export OMP_THREAD_LIMIT=1
root=$PWD; base=$1 fix=$2 rounds=${3:-3} workers=${4:-4} plan=${5:-follow-row-restart,follow-group-restart,follow-row-control,follow-group-control,follow-row-sleep,follow-group-sleep}; case $plan in *-box-*) name=more-box;; *-typed0-*) name=more-typed;; *-held*) name=more-held;; *swift-here-tab-twice,*) name=more-twice-main;; *swift-here-tab-twice*) name=more-twice;; *-unsaved-*) name=more-unsaved;; *swift-tab-300ms-mark*) name=more-both;; *gap-tab-reload*) name=more-early;; *swift-tab-60ms-close*) name=more-newtab;; *-swift-press-10ms*) name=more-order;; *-swift-*) name=more-swift;; *unpin*) name=more-unpinned;; *-bar*) name=more-bar-last;; *leftover*) name=more-leftover3;; *holder*) name=more-holder;; *splitend*) name=more-folder;; *gap*) name=more-gap;; *next-*) name=more-lostkey;; *) name=more-next;; esac; out=$root/target/$name; mkdir -p "$out"/{units,good,pictures,film} "$HOME/fix2"; w=$(mktemp -d "$HOME/fix2/XXXXXX"); export OUT=$out
say() { echo "$*" | tee -a "$out/results.txt"; }
stop() { say "VERDICT FAILED: $1"; exit 1; }
sides="base fix"; [ "$fix" != none ] || { sides=base; fix=$base; }
[[ $base =~ ^[0-9a-f]{40}$ && $fix =~ ^[0-9a-f]{40}$ ]] || stop "full commits are needed"
git fetch -q --depth 60 origin "$fix" && git merge-base --is-ancestor "$base" "$fix" || stop "the fix isn't there, or it isn't built on the base"
say "COMMITS on top of $base: $(git log --reverse --format='%H' "$base..$fix" | tr '\n' ' ')"
say "CHANGED by the fix: $(git diff --name-only "$base" "$fix" | tr '\n' ' ')"
sudo apt-get update -q > /dev/null 2>&1; sudo apt-get install -y -q xvfb dbus-x11 mold libxtst6 mesa-vulkan-drivers imagemagick tesseract-ocr x11-utils openbox icewm xinput xdotool ffmpeg fonts-dejavu-core > "$out/apt.log" 2>&1 || { tail -5 "$out/apt.log"; stop "apt"; }
sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0 > /dev/null 2>&1 || true
git worktree add -q --detach "$HOME/tested" "$base" && cp -R ci-more "$HOME/tested/" && cd "$HOME/tested" || stop "no worktree"
scripts/linux/fetch-engine.sh --nearest --deepen > "$w/pinned" 2> "$out/fetch.log" || { tail -20 "$out/fetch.log"; stop "the pinned engine"; }
engine=$(tail -1 "$w/pinned"); [ -f "$engine/manifest.json" ] || stop "no engine at '$engine'"
for side in $sides; do
  commit=${!side}; git checkout -q --detach "$commit" && [ "$(git rev-parse HEAD)" = "$commit" ] && git diff --quiet HEAD || stop "$side isn't checked out cleanly"
  lib=$(scripts/linux/build-gpui.sh app-lib --cpu x64 --native 2> "$out/build-$side.log" | tail -1); [ -f "$lib" ] || { tail -60 "$out/build-$side.log"; stop "build of $side"; }
  mkdir "$w/$side-engine"; cp "$lib" "$w/$side.so"; cp -a "$engine/." "$w/$side-engine/"
  python3 scripts/linux/package.py --out "$w/$side-engine" --app-lib "$w/$side.so" --stage-only "$w/$side" --no-ubo-seed --allow-host-glibc > "$out/package-$side.log" 2>&1 || { tail -20 "$out/package-$side.log"; stop "package of $side"; }
  say "BUILT $side from exactly $(git rev-parse HEAD), app $(sha256sum "$w/$side.so" | cut -c1-16), after $((SECONDS / 60)) min"
done
holds() { want=$(sha256sum "$2" | cut -c1-64); find "$w/$1" -type f -size +100M -exec sha256sum {} + | cut -c1-64 | grep -qx "$want"; }
holds base "$w/base.so" || stop "the package doesn't hold its own app"; if [ "$sides" != base ]; then holds fix "$w/fix.so" && ! holds base "$w/fix.so" && ! holds fix "$w/base.so" || stop "the packages don't hold their own apps"; fi
launch() { find "$w/$1" -path '*bin/ardia' -type f -perm -u+x | head -1; }
BASE=$(launch base); FIX=$BASE; [ "$sides" = base ] || FIX=$(launch fix); export BASE FIX; [ -n "$BASE" ] && [ -n "$FIX" ] || stop "an app has no launcher"
n=0; wanted=0; for one in ${plan//,/ }; do for b in $sides; do wanted=$((wanted + 1)); done; done
for r in $(seq "$rounds"); do for one in ${plan//,/ }; do for b in $sides; do n=$((n + 1)); echo "$n $one $b $r" >> "$w/list"; done; done; done
xargs -P "$workers" -L 1 bash ci-more/unit.sh < "$w/list" 2>&1 | tee -a "$out/results.txt"
filming=${6:-nofilm}; for b in base fix; do
  [ "$filming" = film ] || break
  for take in 1 2 3; do
    dir=$out/film/$b-$take; mkdir -p "$dir"; case $b in base) app=$BASE;; *) app=$FIX;; esac
    timeout -k 20 300 xvfb-run -n $((900 + take)) -s "-screen 0 2080x880x24" dbus-run-session -- bash ci-more/with-wm.sh node ci-more/check.mjs "$app" "$b" "$dir" row film > "$dir/log.txt" 2>&1 < /dev/null
    line=$(grep -a '^FILM ' "$dir/log.txt"); [ -n "$line" ] || { say "no film: $b, take $take: $(tail -3 "$dir/log.txt" | tr '\n' ' ' | cut -c1-300)"; continue; }
    say "$line"; at=$(sed -n "s/.*A's window at \([0-9]*\),\([0-9]*\).*/\1 \2/p" <<< "$line"); python3 ci-more/frames.py "$dir/$b.mkv" ${at} "$b" | tee -a "$out/results.txt"
    ffmpeg -y -loglevel error -i "$dir/$b.mkv" -c:v libx264 -preset slow -crf 16 -pix_fmt yuv420p "$out/film/$b.mp4"; rm "${dir:?}/${b:?}.mkv"; break
  done
done
font=$(fc-match -f '%{file}' 'DejaVu Sans:bold')
[ -f "$out/film/base.mp4" ] && [ -f "$out/film/fix.mp4" ] && ffmpeg -y -loglevel error -i "$out/film/base.mp4" -i "$out/film/fix.mp4" -filter_complex "[0:v]pad=iw:ih+44:0:44:white,drawtext=fontfile=$font:text='Before':x=16:y=9:fontsize=26[a];[1:v]pad=iw:ih+44:0:44:white,drawtext=fontfile=$font:text='After':x=16:y=9:fontsize=26[b];[a][b]vstack=shortest=1" -c:v libx264 -preset slow -crf 18 -pix_fmt yuv420p "$out/film/before-after.mp4"
films=$([ -f "$out/film/before-after.mp4" ] || [ "$filming" != film ] && echo yes || echo NO); say "FILM $filming, complete: $films"
for f in "$out"/good/*.txt; do echo "=== ${f##*/}"; cat "$f"; done
if [ -f "$out/broken.txt" ]; then while read -r b; do for f in "$out/units/$b".try*.txt; do echo "=== BROKEN ${f##*/}"; tail -30 "$f"; done; done < "$out/broken.txt"; fi
grep -a '^FILM\|^FRAMES\|^BUILT' "$out/results.txt" | sort -u
node ci-more/summary.mjs "$out" "$wanted" "$rounds" | tee -a "$out/results.txt"; code=${PIPESTATUS[0]}; [ "$films" = yes ] || code=1
echo "DONE after $((SECONDS / 60)) min"; exit "$code"
