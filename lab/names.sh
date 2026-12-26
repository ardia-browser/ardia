set -uo pipefail
out=$PWD/target/names; mkdir -p "$out"; for t in tar xz addr2line c++filt gh; do command -v $t >/dev/null || echo "missing $t"; done
git fetch -q --depth 1 origin tag v0.2.53 tag v0.2.53-nightly.7
for t in v0.2.53 v0.2.53-nightly.7; do rm -rf "$RUNNER_TEMP/tree"; git worktree add -q --detach "$RUNNER_TEMP/tree" $t || exit 1
  key=$(cd "$RUNNER_TEMP/tree" && engine/engine-key.sh --platform linux | cut -c1-12); git worktree remove --force "$RUNNER_TEMP/tree"; echo "ENGINE $t $key"
  n=ArdiaCore-$key-linux-x64-symbols.tar.xz; curl -fsSL --retry 3 -o "$RUNNER_TEMP/$t.tar.xz" "https://github.com/ardia-browser/ardia/releases/download/engine-$key/$n" || { echo "no $n"; continue; }
done
python3 -I - "$RUNNER_TEMP" <<'P'
import json, subprocess, sys
for name, one in json.load(open("lab/frames.json")).items():
    pack = f"{sys.argv[1]}/{'v0.2.53-nightly.7' if name.startswith('n7') else 'v0.2.53'}.tar.xz"
    done = subprocess.run(["python3", "scripts/linux/symbolize.py", "--symbols", pack, "--build-id", one["build"], *one["offsets"]], capture_output=True, text=True)
    print("DUMP", name, "signal", one["signal"], done.returncode, done.stderr[-300:])
    kept = [l for l in done.stdout.splitlines() if "::" in l]
    for line in kept[:45]: print("  FRAME", line[:170])
P
exit 0
