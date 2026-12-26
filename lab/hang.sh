set -uo pipefail
find "$AGENT_DOWNLOADS" -type f | head; s=$(find "$AGENT_DOWNLOADS" -name '*symbols.tar.xz' | head -1); [ -n "$s" ] || { echo "no symbols"; exit 1; }
python3 -I - "$s" <<'P'
import json,subprocess,sys
one=json.load(open("lab/hang.json"))["hang"]
r=subprocess.run(["python3","scripts/linux/symbolize.py","--symbols",sys.argv[1],"--build-id",one["build"],*one["offsets"]],capture_output=True,text=True)
print(r.stderr[-300:])
for l in r.stdout.splitlines():
    if "::" in l and not any(x in l for x in ("partition_alloc","allocator_shim","std::__Cr")): print("FRAME",l[:190])
P
exit 0
