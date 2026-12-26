import subprocess,sys
P="crates/ardia-sync/src/adapters/pinned/"
T=P+"told_pages.rs"
CASES=[
 ("pins aren't held at all",P+"extract.rs","let mut values = pinned_values(&s, profile, &|k| cx.base(k), &recorded, cx.now);","let mut values = pinned_values(&s, profile, &|k| cx.base(k), &recorded, cx.now);\n    let raw = values.clone();"),
 ("a sent page is sent again",T,"let answered = told.page == *here || here.url != shared.url;","let answered = false;"),
 ("another page's answer isn't final",T,"let answered = told.page == *here || here.url != shared.url;","let answered = told.page == *here;"),
 ("titles never rest",T,"} else if told.titled_at.is_some_and(rests) {","} else if false && told.titled_at.is_some_and(rests) {"),
 ("a new page is held back",T,"told.page.url == here.url && (told.copy == *copy || here.url == shared.url)","told.copy == *copy || here.url == shared.url"),
 ("another window's page counts as this one's",T,"told.page.url == here.url && (told.copy == *copy || here.url == shared.url)","told.page.url == here.url && (true || told.copy == *copy)"),
 ("a held page keeps the old window",T,"            told.copy.clone_from(&here.0);\n",""),
 ("any copy clears the memory",T,"                pages.entry(key).or_insert_with(|| {\n                    let (url, title) = (t.url.clone(), t.title.clone());\n                    (t.id.to_string(), Page { url, title })\n                });","                let (url, title) = (t.url.clone(), t.title.clone());\n                pages.insert(key, (t.id.to_string(), Page { url, title }));"),
 ("pages are forgotten before the install",P+"open_tabs.rs","                let wrote = edited.then(|| (s.clone(), next.clone()));\n","                super::told_pages::forget_pages_sync_wrote(cx, profile, OPEN_TAB, Some((s.clone(), next.clone())));\n                let wrote = edited.then(|| (s.clone(), next.clone()));\n"),
 ("a pin's send isn't remembered",P+"extract.rs","            outgoing.sent(&cycle, &profile, keys);\n",""),
 ("an open tab's send isn't remembered",P+"open_tabs.rs","                outgoing.sent(&cycle, &profile, keys);\n",""),
 ("a waiting title stays behind",T,"Next::Rests if same_but_for(title, value, &was) => {","Next::Rests => {"),
 ("pages sync wrote stay remembered",P+"apply.rs","            super::told_pages::forget_pages_sync_wrote(cx, profile, PIN_TAB, wrote);\n",""),
 ("a title changed here counts as sync's",P+"mod.rs","        open_tabs::note_pin_pages(","        told_pages::forget_pages_sync_wrote(&self.cx, &self.profile, PIN_TAB, Some(((*before).clone(), (*after).clone())));\n        open_tabs::note_pin_pages("),
]
bad=[]
for name,f,a,b in CASES:
    s=open(f).read()
    if s.count(a)!=1: bad.append(name+": pattern found %d times"%s.count(a))
if bad or "--list" in sys.argv: print("\n".join(bad) or "all patterns match"); sys.exit(bool(bad))
base=subprocess.run(["cargo","test","-p","ardia-sync","--lib","--","idle_pages","told_pages"],capture_output=True,text=True)
print("\n".join(l for l in (base.stdout+base.stderr).splitlines() if l.startswith(("test ","error")) or "panicked" in l),flush=True)
if base.returncode: print("the tests must pass before anything is taken out"); sys.exit(1)
for name,f,a,b in CASES:
    s=open(f).read(); open(f,"w").write(s.replace(a,b))
    if "at all" in name:
        t=open(f).read(); assert t.count("    let chosen = choices(")==1; open(f,"w").write(t.replace("    let chosen = choices(","    values = raw;\n    let chosen = choices(",1))
    r=subprocess.run(["cargo","test","-p","ardia-sync","--lib","--","idle_pages","told_pages"],capture_output=True,text=True)
    open(f,"w").write(s)
    out=r.stdout+r.stderr
    failed=sorted({l.split()[1] for l in out.splitlines() if l.startswith("test ") and l.endswith("FAILED")})
    built="running " in r.stdout
    ok=built and bool(failed)
    print(("CAUGHT  " if ok else "MISSED  " if built else "NOBUILD ")+name,failed,flush=True)
    if not built: print("\n".join(l for l in out.splitlines() if l.startswith("error"))[:600])
    if not ok: bad.append(name)
sys.exit(bool(bad))
