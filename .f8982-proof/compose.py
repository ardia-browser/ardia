import json, os, subprocess, sys

kit = os.path.dirname(os.path.abspath(__file__))
src, heading, out = sys.argv[1], sys.argv[2], sys.argv[3]
steps = json.load(open(os.path.join(src, "steps.json")))
frames = os.path.join(src, "cards")
os.makedirs(frames, exist_ok=True)
previous = None
listing = []
for i, s in enumerate(steps):
    title = s["title"] or ""
    count = title.split(" ")[1] if " " in title else "0"
    state = title.split(" ")[0] if title else "?"
    detail = f"Active: {s['active']}   |   page state: {state}, toggles: {count}"
    ok = True
    if s["step"].startswith("pressed Space") or s["step"].startswith("pressed K"):
        moved = previous is not None and count != previous
        ok = moved
        detail += "   ->  key reached the page" if moved else "   ->  key LOST (page did not toggle)"
    previous = count
    card = os.path.join(frames, f"{i:02d}.png")
    subprocess.run([os.path.join(kit, "card"), s["image"], heading, s["step"], detail, card, "ok" if ok else "bad"], check=True)
    listing.append(card)
with open(os.path.join(frames, "list.txt"), "w") as f:
    for card in listing:
        f.write(f"file '{card}'\nduration 1.6\n")
    f.write(f"file '{listing[-1]}'\n")
import shutil
if not shutil.which("ffmpeg"):
    print("cards only")
    sys.exit(0)
subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", os.path.join(frames, "list.txt"),
                "-vf", "fps=30,format=yuv420p", "-c:v", "libx264", "-crf", "18", out], check=True)
print(out)
