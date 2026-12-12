#!/bin/bash
set -u
name=$1
app=$2
cd "$(dirname "$0")"
ARDIA_LOG=${ARDIA_LOG:-info,ardia_ui::window=debug,ardia_app::coordinator=debug} timeout 90 python3 drive.py start "$name" "$app" >/dev/null 2>&1
for i in $(seq 1 60); do [ -S "$HOME/f8d/$name/ArdiaControl.sock" ] && break; sleep 1; done
sleep 3
printf "%s\n" \
  'settings.set {"values":{"websiteEngines":{"http://127.0.0.1:8712":"webkit"}}}' \
  'apply {"ops":[{"op":"open","urls":["http://127.0.0.1:8711/player.html","http://127.0.0.1:8712/webkit.html","http://127.0.0.1:8711/player.html?b=1"],"activate":true}]}' \
  'tabs.list {}' | timeout 60 python3 drive.py repl "$name" > "$HOME/f8d/$name.setup.json" 2>&1
python3 - "$HOME/f8d/$name.setup.json" "$name" <<'EOF'
import json, re, sys, subprocess
text = open(sys.argv[1]).read()
ids = re.findall(r'"id": "(tab-[^"]+)",\s*\n\s*"url": "([^"]*)"', text)
blank = [i for i, u in ids if u == ""]
player = next(i for i, u in ids if u.endswith("8711/player.html"))
second = next(i for i, u in ids if "b=1" in u)
webkit = next(i for i, u in ids if "8712" in u)
if blank:
    subprocess.run(["python3", "drive.py", "repl", sys.argv[2]], input="apply " + json.dumps({"ops": [{"op": "tab.close", "tabs": sorted(set(blank))}]}) + "\n", text=True, capture_output=True)
print(player, webkit, second)
EOF
