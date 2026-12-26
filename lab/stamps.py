import pathlib, sys
even = sys.argv[1] == "even"
def edit(path, pairs):
    p = pathlib.Path(path); t = p.read_text()
    for old, new in pairs:
        assert t.count(old) >= 1, (path, old)
        t = t.replace(old, new, 1)
    p.write_text(t)
edit("crates/ardia-platform/src/scheduling.rs", [("pub fn background<T>", '''pub fn stamp(step: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |at| at.as_millis());
    eprintln!("STAMP {now} {step}");
}

pub fn background<T>''')])
S = "ardia_platform::scheduling::stamp"
edit("crates/ardia-app/src/coordinator/quit/saving.rs", [
 ("    app.store.flush_before_quit(left());\n    app.flush_all_deferred_visits();\n    let session = app.store.flush_before_quit(left());\n    let state_files = state_files_saved(app.config.data_dir.as_deref(), left());\n",
  f'''    {S}("first flush asked");
    let first = app.store.flush_before_quit(left());
    {S}(&format!("first flush back {{first}}"));
    app.flush_all_deferred_visits();
    {S}("visits handed over");
    let session = app.store.flush_before_quit(left());
    {S}(&format!("second flush back {{session}}"));
    let state_files = state_files_saved(app.config.data_dir.as_deref(), left());
    {S}(&format!("state files back {{state_files}}"));
'''),
 ("    app.sign_out.asked();\n", f'    {S}("sign-out asked");\n    app.sign_out.asked();\n'),
 ("            if let Some(app) = me.upgrade() {\n                let saved = save_everything_by", f'            {S}("save thread runs");\n            if let Some(app) = me.upgrade() {{\n                let saved = save_everything_by'),
 ("    *app.waited_for_session_end.lock() += asked.elapsed();\n", f'    {S}(&format!("main thread goes on {{saved}}"));\n    *app.waited_for_session_end.lock() += asked.elapsed();\n'),
])
store = [("        let (outcome, progress) = if dirty.any() {\n", f'        {S}(&format!("writer took session={{}} bookmarks={{}} ticket={{ticket}}", dirty.session, dirty.bookmarks));\n        let (outcome, progress) = if dirty.any() {{\n'),
 ("        let mut queue = shared.queue.lock();\n        queue.saving = false;\n        if dirty.downloads", f'        {S}("writer done");\n        let mut queue = shared.queue.lock();\n        queue.saving = false;\n        if dirty.downloads')]
if even:
    store.append(('.name("ardia-state-save".into())\n            .spawn(ardia_platform::scheduling::background(move || {\n                persist_loop(&worker, files, pin_guard)\n            }))?;', '.name("ardia-state-save".into())\n            .spawn(move || persist_loop(&worker, files, pin_guard))?;'))
edit("crates/ardia-state/src/store.rs", store)
edit("crates/ardia-state/src/store/save.rs", [
 ("        match prepared {\n", f'        {S}("pins prepared");\n        match prepared {{\n'),
 ("                let json = state.session_json();\n", f'                let json = state.session_json();\n                {S}(&format!("session text {{}}", json.len()));\n'),
 ("                        note(\n                            files\n                                .write_daily_backup", f'                        {S}("session written");\n                        note(\n                            files\n                                .write_daily_backup'),
])
edit("crates/ardia-state/src/persistence/mod.rs", [
 ("        let target = self.path(name)?;\n        create_private_root(&self.root)?;\n        let temp", f'        let target = self.path(name)?;\n        {S}(&format!("{{name}} starts"));\n        create_private_root(&self.root)?;\n        let temp'),
 ("        #[cfg(any(test, feature = \"test-hooks\"))]\n        pause_here(&PAUSE_BEFORE_RENAME, &self.root);\n        let written", f'        {S}(&format!("{{name}} on disk beside"));\n        #[cfg(any(test, feature = "test-hooks"))]\n        pause_here(&PAUSE_BEFORE_RENAME, &self.root);\n        let written'),
 ("        if written.is_err() {\n            let _ = fs::remove_file(&temp);\n        }\n        written\n", f'        {S}(&format!("{{name}} in place {{}}", written.is_ok()));\n        if written.is_err() {{\n            let _ = fs::remove_file(&temp);\n        }}\n        written\n'),
])
