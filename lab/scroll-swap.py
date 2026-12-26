import pathlib, sys
folder, script = map(pathlib.Path, sys.argv[1:])
head, tail = b'(function (post) {\n  "use strict";\n  const web = ', b"\n  return receive;\n})"
found = []
for path in sorted(folder.rglob("*")):
    if path.is_file() and not path.is_symlink() and path.stat().st_size > 100000:
        data = path.read_bytes()
        at = data.find(head)
        while at >= 0:
            end = data.index(tail, at) + len(tail)
            found.append((path, at, end))
            at = data.find(head, end)
        if not found and head.decode().encode("utf-16-le") in data:
            print("STEP as UTF-16 in", path)
        if not found and b"hideSelection" in data:
            print("STEP part of the script in", path, data.count(b"hideSelection"))
print("STEP found", [(str(p), a, e - a) for p, a, e in found])
new = b"\n".join(line.lstrip(b" ") for line in script.read_bytes().rstrip(b"\n").split(b"\n"))
if len(found) != 1:
    sys.exit("STEP not swapped")
path, start, end = found[0]
assert len(new) <= end - start, (len(new), end - start)
path.chmod(0o755)
with path.open("r+b") as f:
    f.seek(start)
    f.write(new + b" " * (end - start - len(new)))
print("STEP swapped", path.name, "with", script.name, "was", end - start, "now", len(new))
