import re
def edit(p,rs):
    s=open(p).read()
    for a,b in rs:
        assert s.count(a)==1,(p,a,s.count(a)); s=s.replace(a,b)
    open(p,'w').write(s)
W='struct Slow(&\'static str,Instant); impl Drop for Slow { fn drop(&mut self) { let t=self.1.elapsed(); if t.as_millis()>700 { eprintln!("SLOW {} {} ms on {:?} {}", self.0, t.as_millis(), std::thread::current().name(), if self.0=="stop" { format!("{}", std::backtrace::Backtrace::force_capture()).lines().filter(|l| l.contains("ardia_app::")).take(9).map(|l| l.trim().to_owned()).collect::<Vec<_>>().join(" < ") } else { String::new() }); } } }\n'
edit('crates/ardia-app/src/folder_watch/backend.rs',[
("fn let_go_by(shared: &Shared, deadline: Instant) -> bool {\n",W+"fn let_go_by(shared: &Shared, deadline: Instant) -> bool {\n    let _s = Slow(\"let_go\", Instant::now());\n"),
("                        on_change(reported_paths(hits));","                        { let _s = Slow(\"callback\", Instant::now()); on_change(reported_paths(hits)); }"),
("        let deadline = Instant::now() + FLUSH_WAIT;\n        loop {\n","        let _s = Slow(\"stop\", Instant::now());\n        let deadline = Instant::now() + FLUSH_WAIT;\n        let mut turns = 0;\n        loop {\n            turns += 1; if turns > 1 { eprintln!(\"AGAIN {turns}\"); }\n"),
("                    log::warn!(\"[watch] a stopped watch still holds its folders\");","                    eprintln!(\"STILL HELD {:?}\", shared.state.lock().letting_go.len());"),
("                for appeared in FolderWatcher::refresh(&shared, reopen, rescan) {" if False else "                    for appeared in FolderWatcher::refresh(&shared, reopen, rescan) {","                    let _s = Slow(\"refresh\", Instant::now());\n                    for appeared in FolderWatcher::refresh(&shared, reopen, rescan) {"),
])
p='crates/ardia-app/src/plugins/v3/manager_ops.rs'; s=open(p).read(); a=s.index("    pub fn shutdown(&self) -> usize {"); b=s.index("    pub fn route_cdp"); body=s[a:b]; n=0
out=[]
for l in body.splitlines(True):
    out.append(l)
    if re.match(r"        \S.*;\n$",l) and not l.strip().startswith(("let left","break")): n+=1; out.append(f"        at({n}, &mut clock);\n")
body="".join(out).replace("    pub fn shutdown(&self) -> usize {\n","    pub fn shutdown(&self) -> usize {\n        let mut clock = Instant::now();\n        let at = |n: usize, clock: &mut Instant| { let t = clock.elapsed(); if t.as_millis() > 700 { eprintln!(\"SLOW shutdown step {n} {} ms\", t.as_millis()); } *clock = Instant::now(); };\n",1)
print(body); open(p,'w').write(s[:a]+body+s[b:])
p='crates/ardia-app/src/plugins/v3/command_line_stays_on_tests.rs'
edit(p,[("        run.app.begin_shutdown();\n        assert!(run.app.store().save_and_close_by","        let began = Instant::now(); run.app.begin_shutdown(); if began.elapsed().as_millis() > 700 { eprintln!(\"SLOW begin_shutdown {} ms\", began.elapsed().as_millis()); }\n        assert!(run.app.store().save_and_close_by"),
("        std::fs::rename(&self.bench.data, self.bench.scratch.root.join(aside)).unwrap();","        let moved = std::fs::rename(&self.bench.data, self.bench.scratch.root.join(aside)); if moved.is_err() { eprintln!(\"REFUSED RENAME\"); } moved.unwrap();")])
