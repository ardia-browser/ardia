import json, pathlib, subprocess, sys
out = pathlib.Path(sys.argv[1])
font = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
sides = {side: json.loads((out / f"{side}-notes.json").read_text()) for side in ("before", "after")}


def lane(index, side, label):
    data = sides[side]
    notes = data["notes"] + [[data["end"], ""]]
    parts = [f"[{index}:v]trim=start={data['lead'] - 0.6},setpts=PTS-STARTPTS,fps=60,scale=880:-2,setsar=1,pad=iw:ih+84:0:84:white", f"drawtext=fontfile={font}:text='{label}':x=16:y=10:fontsize=26:fontcolor=black"]
    for (at, text), (until, _) in zip(notes, notes[1:]):
        parts.append(f"drawtext=fontfile={font}:text='{text}':x=16:y=46:fontsize=22:fontcolor=0xb00020:enable='between(t,{at + 0.6:.2f},{until + 0.6:.2f})'")
    return ",".join(parts)


graph = f"{lane(0, 'before', 'Before')},pad=iw+12:ih:0:0:white[a];{lane(1, 'after', 'After')}[b];[a][b]hstack=shortest=1"
subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-i", str(out / "before-raw.mp4"), "-i", str(out / "after-raw.mp4"), "-filter_complex", graph, "-an", "-c:v", "libx264", "-preset", "medium", "-crf", "24", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out / "both.mp4")], check=True)
subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-i", str(out / "both.mp4"), "-vf", "fps=1/1.1,scale=700:-2,tile=3x6", "-frames:v", "1", str(out / "sheet.png")], check=True)
print("STEP both", (out / "both.mp4").stat().st_size)
