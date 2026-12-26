import re, sys, collections
names = dict(l.strip().split(" ", 1) for l in open(sys.argv[2], errors="replace") if " " in l.strip())
ev = re.compile(r"<EventID>(\d+)</EventID>"); ex = re.compile(r'<Execution ProcessID="(\d+)" ThreadID="(\d+)"'); tm = re.compile(r'SystemTime="[^"T]*T([^"]+?)"'); da = re.compile(r'<Data Name="(\w+)">([^<]*)</Data>')
opened, ids, shown, seen, closed = {}, collections.Counter(), 0, 0, collections.deque(maxlen=60000)
def handle(text):
    global shown, seen
    m = ev.search(text)
    if not m: return
    i = int(m[1]); ids[i] += 1
    if ids[i] == 1: print("sample", i, re.sub(r"\s+", " ", text)[-420:])
    d = {k: v.strip() for k, v in da.findall(text)}; e = ex.search(text); t = tm.search(text); pid, tid = (e[1], e[2]) if e else ("?", "?"); t = t[1] if t else "?"
    f = d.get("FileObject"); path = d.get("FileName") or d.get("FilePath") or ""
    if i in (12, 30): opened[f] = (path, pid, tid, t, d.get("CreateOptions"), d.get("ShareAccess"))
    elif i in (13, 14):
        if i == 13 and f in opened: o = opened.pop(f); closed.append((o, t))
    elif i in (19, 27) or "aside-" in path:
        if "aside-" not in path: return
        seen += 1; rf = opened.get(f); src = rf[0] if rf else None
        if not src: return
        inside = [(k, o) for k, o in opened.items() if k != f and o[0].lower().startswith(src.lower())]
        if inside and shown < 12:
            shown += 1; print(f"rename at {t} by {pid}/{tid} of ...{src[-40:]}: {len(inside)} open")
            waiting.append((t, src, [k for k, _ in inside]))
            for _, o in inside[:8]: print(f"    open: ...{o[0][len(src)-1:]!r} by {names.get(o[1], 'ended')} {o[1]}/{o[2]} since {o[3]} options {o[4]} share {o[5]}")
waiting = []; buf = []
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    buf.append(line)
    if "</Event>" in line: handle("".join(buf)); buf = []
print("events", dict(ids.most_common(14)), "renames to aside", seen, "with something open", shown)
