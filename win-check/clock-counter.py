import subprocess,sys
P="crates/ardia-sync-merge/src/"
I=P+"scope/interrupted.rs"
CASES=[
 ("the wait never ends",I,"now.saturating_sub(file.since) <= options.damaged_give_up","true"),
 ("a failed round starts the day again",I,"state.runtime.lost.entry(id).or_insert(lost);","state.runtime.lost.insert(id, lost);"),
 ("the computer's clock counts",I,"(options.through_sleep)()","crate::now_ms()"),
 ("a clock that stops in sleep",P+"clocks/platform/unix.rs","seconds * 1000 + nanos / 1_000_000","{ let _ = (seconds, nanos); super::steady_ms() as Millis }"),
]
bad=[n for n,f,a,b in CASES if a not in open(f).read()]
if bad or "--list" in sys.argv: print(bad or "all patterns match"); sys.exit(bool(bad))
for n,f,a,b in CASES:
    s=open(f).read(); open(f,"w").write(s.replace(a,b))
    r=subprocess.run(["cargo","test","-p","ardia-sync-merge","--lib","--","interrupted","clocks"],capture_output=True,text=True)
    open(f,"w").write(s)
    failed=sorted({l.split()[1] for l in r.stdout.splitlines() if l.startswith("test ") and l.endswith("FAILED")})
    print(("CAUGHT  " if failed else "MISSED  " if "running " in r.stdout else "NOBUILD ")+n,failed,flush=True)
    if not failed: bad.append(n); print("\n".join(l for l in r.stderr.splitlines() if l.startswith("error"))[:500])
sys.exit(bool(bad))
