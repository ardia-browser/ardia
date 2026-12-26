p = "crates/ardia-platform/src/windows/mod.rs"; t = open(p, encoding="utf8").read()
for old, new in (("    let thread = thread.spawn(work)?;\n    let _ = lower(&thread);\n    Ok(thread)\n", "    thread.spawn(crate::scheduling::background(work))\n"),):
    assert t.count(old) == 1
    t = t.replace(old, new)
open(p, "w", encoding="utf8", newline="\n").write(t)
