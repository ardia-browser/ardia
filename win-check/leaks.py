def edit(p, a, b):
    t = open(p).read()
    assert t.count(a) == 1, (p, t.count(a), a)
    open(p, "w").write(t.replace(a, b))


edit("crates/ardia-telemetry/src/counts.rs", "pub fn count(field: &'static str) {",
     "pub fn anybodys() -> bool {\n    COUNTING_UNDER.with(|stack| stack.borrow().is_empty()) && crate::scope::here(crate::scope::Scope::id) == 0\n}\n\npub fn count(field: &'static str) {")
edit("crates/ardia-sync/src/setting_edits.rs", "        let edit = move |engine: &SyncEngine| {",
     "        let anybodys = ardia_telemetry::counts::anybodys();\n        let queued_by = format!(\"{:?}\", std::thread::current().name());\n        let edit = move |engine: &SyncEngine| {")
edit("crates/ardia-sync/src/setting_edits.rs", "            if !landed {\n",
     "            if !landed {\n                use std::io::Write;\n                let line = format!(\"REFUSED anybodys={anybodys} queued by {queued_by}\\n\");\n                let mut log = std::fs::File::options().append(true).create(true).open(\"/tmp/refused.log\").unwrap();\n                log.write_all(line.as_bytes()).unwrap();\n")
