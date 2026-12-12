#!/bin/bash
set -u
name=$1
app=$2
heading=$3
cd "$(dirname "$0")"
read -r player webkit second < <(./setup.sh "$name" "$app" | tail -1)
python3 - "$name" "$player" "$second" <<'EOF'
import sys, time
sys.argv = ["x", "x", sys.argv[1], sys.argv[2], sys.argv[3]]
import drive
c = drive.Client()
player, second = sys.argv[3], sys.argv[4]
listing = c.call("tabs.list", {})
tabs = drive.flat(listing)
gone = [t["id"] for t in tabs if not t.get("url") or t["id"] == second]
if gone:
    c.call("apply", {"ops": [{"op": "tab.close", "tabs": gone}]})
c.call("apply", {"ops": [{"op": "tab.activate", "tab": player}]})
time.sleep(1)
print([(t["id"], t.get("url")) for t in drive.flat(c.call("tabs.list", {}))])
EOF
sleep 2
out="${FILM_ROOT:-$HOME/f8d}/film-$name"
rm -rf "$out"
GAP=1.5 timeout 120 python3 drive.py film "$name" "$player" "$webkit" "$out" "space,cmd-2,cmd-1,space,k,cmd-2,cmd-1,space"
python3 compose.py "$out" "$heading" "$out.mp4"
