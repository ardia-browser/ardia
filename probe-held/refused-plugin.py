import re, sys, collections
ev = re.compile(r"<EventID>(\d+)</EventID>"); ex = re.compile(r'<Execution ProcessID="(\d+)" ThreadID="(\d+)"'); tm = re.compile(r'SystemTime="[^"T]*T([^"+]+)'); da = re.compile(r'<Data Name="(\w+)">([^<]*)</Data>')
creating, opened, moves, tail, watch = {}, {}, {}, collections.defaultdict(lambda: collections.deque(maxlen=14)), []
othermoves = {}; refused = done = 0; heldok = collections.Counter(); other = collections.Counter(); why = {}; codes = collections.Counter()
def handle(text):
    global refused, done
    m = ev.search(text)
    if not m or m[1] not in ("12", "13", "14", "19", "24", "27", "29", "30"): return
    i = int(m[1]); d = {k: v.strip() for k, v in da.findall(text)}; e = ex.search(text); t = tm.search(text); t = t[1][:15] if t else "?"
    tid = d.get("IssuingThreadId") or (e[2] if e else "?"); pid = e[1] if e else "?"; irp, f = d.get("Irp"), d.get("FileObject"); path = d.get("FileName") or d.get("FilePath") or ""
    if i in (12, 30): creating[irp] = (f, path, pid, tid, t, d.get("CreateOptions"))
    elif i == 24:
        c = creating.pop(irp, None); st = d.get("Status", "0x0")
        if c and int(st, 16) < 0x80000000: opened[c[0]] = c[1:]
        mv = moves.pop(irp, None)
        if mv:
            codes[st] += 1
            if int(st, 16) >= 0x80000000:
                refused += 1; src, pid0, tid0, t0, held = mv
                print(f"REFUSED {st} rename {t0} to {t} by {pid0}/{tid0} of ...{src[-28:]}: {len(held)} open at its start")
                for k, o in held: print(f"    ...{o[0][len(src):]!r} thread {o[2]} opened {o[3]} options {o[4]}" + (" STILL OPEN at the end" if k in opened else " closed meanwhile")); watch.append((k, o))
                for who in dict.fromkeys((o[1], o[2]) for _, o in held):
                    print(f"    thread {who[1]} opened before that:", " | ".join(tail[who]))
            else:
                done += 1; heldok["a watch still open" if any(o[4] == "0x1004000" for _, o in mv[4]) else "no watch open"] += 1
        om = othermoves.pop(irp, None)
        if om and int(st, 16) >= 0x80000000:
            key = (re.sub(r"[0-9a-f]{12,}|-\d+|\.tmp\w+", "*", om[0].split("Temp", 1)[-1]), st); other[key] += 1
            if key not in why or len(om[1]) > len(why[key]): why[key] = om[1]
    elif i == 13 or i == 14:
        o = opened.pop(f, None)
        for w in [w for w in watch if w[0] == f]: watch.remove(w); print(f"    later: {w[1][0][-40:]!r} closed at {t} by {pid}/{tid}")
    elif i in (27, 19, 29) and ".previous-" in path:
        o = opened.get(f)
        if o: src = o[0]; moves[irp] = (src, pid, tid, t, [(k, v) for k, v in opened.items() if k != f and v[0].lower().startswith(src.lower())])
    if i in (19, 27, 29) and ".previous-" not in path:
        o = opened.get(f)
        if o and "\\config" in o[0]: othermoves[irp] = (o[0], [(v[0][len(o[0]):], v[1] + "/" + v[2], v[4]) for k, v in opened.items() if k != f and v[0].lower().startswith(o[0].lower())])
    if i in (12, 30) and "\\data" in path: tail[(pid, tid)].append(t[6:] + " " + path.split("\\data", 1)[1][-46:])
buf = []
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    buf.append(line)
    if "</Event>" in line: handle("".join(buf)); buf = []
print("moves of a plugin folder:", done, "done,", refused, "refused", dict(codes))
print("renames that worked, by watch:", dict(heldok))
for k, n in other.most_common(12): print("other refused rename", k, n, "times; open inside:", why[k][:6])
