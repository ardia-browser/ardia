#!/usr/bin/env bash
set -euo pipefail
command -v ffmpeg >/dev/null || { sudo apt-get update -qq; sudo apt-get install -y -qq ffmpeg >/dev/null; }
mkdir -p target/film-out
O=target/film-android; cat $O/result.json; ls -l $O
python3 -I - "$O" <<'P'
import importlib.machinery,importlib.util,pathlib,sys
l=importlib.machinery.SourceFileLoader("f","target/film-tool/film-android"); m=importlib.util.module_from_spec(importlib.util.spec_from_loader("f",l)); l.exec_module(m)
o=pathlib.Path(sys.argv[1]); m.stitch(o/"before.mp4",o/"after.mp4",pathlib.Path("target/film-out/film-retry-android.mp4"))
P
cp "$O"/*.png target/film-out/ 2>/dev/null || true
V=target/film-out/film-retry-android.mp4; L=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$V"); echo "length $L"
ffmpeg -v error -y -i "$V" -vf "fps=8/$L,scale=420:-1,tile=4x2" -frames:v 1 target/film-out/frames.png
shots=(); for s in before after; do for n in tabs-before failed asked list tabs-after; do f="$O/$s-$n.png"; [ -f "$f" ] && shots+=("$f"); done; done; echo "${#shots[@]} shots"
if [ "${#shots[@]}" = 10 ]; then args=(); for f in "${shots[@]}"; do args+=(-i "$f"); done
  g=""; for i in $(seq 0 9); do c=0xB3261E; [ "$i" -ge 5 ] && c=0x1B7F37; g+="[$i:v]scale=300:-1,pad=iw+10:ih+10:5:5:$c[v$i];"; done
  ffmpeg -v error -y "${args[@]}" -filter_complex "$g[v0][v1][v2][v3][v4]hstack=5[a];[v5][v6][v7][v8][v9]hstack=5[b];[a][b]vstack" -frames:v 1 target/film-out/shots.png; fi
cp $O/result.json $O/*.log target/film-out/ 2>/dev/null || true; ls -l target/film-out
