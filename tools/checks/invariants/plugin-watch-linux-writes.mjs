import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read } from "../../../scripts/lib/gpui-source.mjs";
import { closingBrace } from "../../../scripts/lib/rust-structure.mjs";

const PATHS = {
  fsHost: "crates/app/src/plugins/v3/host/fs.rs",
  watched: "crates/app/src/plugins/v3/host/fs/watched.rs",
  backend: "crates/app/src/folder_watch/backend.rs",
  macos: "crates/app/src/folder_watch/macos.rs",
  apple: "crates/app/src/folder_watch/apple.rs",
  mod: "crates/app/src/folder_watch/mod.rs",
};

function pluginWatchWriteProblems(sources) {
  const problems = [];
  const fsHost = maskLiterals(production(sources.fsHost));
  const watched = maskLiterals(production(sources.watched));
  const backend = maskLiterals(production(sources.backend));
  const macos = maskLiterals(production(sources.macos));
  const apple = maskLiterals(production(sources.apple));
  const mod = maskLiterals(production(sources.mod));
  if (/FolderWatcher::with_latency\s*\(/.test(fsHost)) {
    problems.push("fs.rs must use FolderWatcher::with_writes instead of with_latency");
  }
  const watchInto = functionBody(fsHost, "watch_into") ?? "";
  if (!/FolderWatcher::with_writes\s*\([\s\S]*\.note\s*\(/.test(watchInto)) {
    problems.push("watch_into must pass a write callback calling .note( to FolderWatcher::with_writes");
  }
  const rescan = functionBody(fsHost, "rescan") ?? "";
  const takenAt = rescan.indexOf("before.written = std::mem::take(");
  const updateAt = rescan.indexOf("before.update(");
  if (takenAt < 0 || updateAt < 0 || takenAt >= updateAt) {
    problems.push("rescan must drain before.written with std::mem::take before calling before.update");
  }
  const implAt = watched.indexOf("impl Written {");
  const implOpen = implAt >= 0 ? watched.indexOf("{", implAt) : -1;
  const implWritten = implOpen >= 0 ? watched.slice(implOpen, closingBrace(watched, implOpen) + 1) : "";
  const note = functionBody(implWritten, "note") ?? "";
  if (!/self\.paths\.contains\s*\(/.test(note) || !/\bMAX_TRIED_ENTRIES\b/.test(note) || !/self\.overflowed\s*=\s*true\b/.test(note)) {
    problems.push("Written::note must deduplicate paths, cap at MAX_TRIED_ENTRIES, and set self.overflowed = true");
  }
  const update = functionBody(watched, "update") ?? "";
  if (!/std::mem::take\s*\(\s*&mut self\.written\s*\)/.test(update) || !/if\s+written\.overflowed\s*\{[\s\S]*self\.entries\.keys\s*\(/.test(update) || !/for\s*\(\s*path\s*,\s*_\s*\)\s*in\s*&changed\s*\{\s*rewritten\.remove\s*\(\s*path\s*\)/.test(update) || !/rewritten\.chain\s*\(\s*changed\s*\)/.test(update)) {
    problems.push("Watched::update must drain written, fall back to self.entries.keys() on overflow, remove changed paths, and chain with changed");
  }
  const noticed = functionBody(backend, "noticed") ?? "";
  const onWriteAt = noticed.indexOf("on_write(");
  const deliverAt = noticed.indexOf("deliver(");
  if (!/EventKind::Modify\s*\(\s*ModifyKind::Data\s*\(\s*_\s*\)\s*\)/.test(noticed) || !/\broot_matches\s*\(/.test(noticed) || !/\.as_watched\s*\(/.test(noticed) || onWriteAt < 0 || deliverAt < 0 || onWriteAt >= deliverAt) {
    problems.push("backend::noticed must match ModifyKind::Data, filter with root_matches, map via as_watched, and call on_write before deliver");
  }
  if (!/\bpub fn with_writes\s*\(/.test(macos)) {
    problems.push("macos.rs must expose pub fn with_writes");
  }
  for (const [name, code] of [["apple.rs", apple], ["mod.rs", mod]]) {
    if (!/\bpub use paths::\{[^}]*\bOnWrite\b[^}]*\};/.test(code)) {
      problems.push(`${name} must re-export OnWrite from paths`);
    }
  }
  return problems;
}

const GOOD_FIXTURES = {
  fsHost: `
fn rescan() {
    before.written = std::mem::take(&mut *written.lock());
    let changed = before.update(seen, stamp);
}
fn watch_into() {
    let watcher = FolderWatcher::with_writes(d, Box::new(move |p| written.lock().note(p)), Box::new(move |p| on_change(p)));
}
`,
  watched: `
impl Written {
    pub(super) fn note(&mut self, path: PathBuf) {
        if self.overflowed || self.paths.contains(&path) { return; }
        if self.paths.len() < MAX_TRIED_ENTRIES { self.paths.insert(path); } else { self.paths.clear(); self.overflowed = true; }
    }
}
impl Watched {
    pub(super) fn update(&mut self) {
        let written = std::mem::take(&mut self.written);
        let mut rewritten = if written.overflowed { self.entries.keys().cloned().collect() } else { written.paths };
        for (path, _) in &changed { rewritten.remove(path); }
        let rewritten = rewritten.into_iter().map(|path| (path, "modified"));
        rewritten.chain(changed).collect()
    }
}
`,
  backend: `
fn noticed() {
    let written = match (&shared.on_write, event.kind) {
        (Some(_), EventKind::Modify(ModifyKind::Data(_))) => changed.iter().filter(|(p, f)| root_matches(r, p, *f)).filter_map(|(p, _)| r.as_watched(p)).collect(),
        _ => Vec::new(),
    };
    if let Some(on_write) = &shared.on_write { for path in written { on_write(path); } }
    deliver(shared, msg);
}
`,
  macos: `impl FolderWatcher { pub fn with_writes(l: Duration, _w: OnWrite, c: OnChange) -> FolderWatcher { Self::with_latency(l, c) } }`,
  apple: `pub use paths::{OnChange, OnWrite, resolved, touches};`,
  mod: `pub use paths::{OnChange, OnWrite, resolved, touches};`,
};

test("plugin folder watching forwards Linux writes without dropping writes on overflow (#20202)", () => {
  const live = Object.fromEntries(Object.entries(PATHS).map(([k, p]) => [k, read(p)]));
  assert.deepEqual(pluginWatchWriteProblems(live), []);
});

test("the plugin watch write invariant rejects each missing step", () => {
  assert.deepEqual(pluginWatchWriteProblems(GOOD_FIXTURES), []);
  const mutations = [
    ["fsHost", (s) => s.replace("FolderWatcher::with_writes(", "FolderWatcher::with_latency(")],
    ["fsHost", (s) => s.replace("before.written = std::mem::take(&mut *written.lock());\n    let changed = before.update(seen, stamp);", "let changed = before.update(seen, stamp);\n    before.written = std::mem::take(&mut *written.lock());")],
    ["watched", (s) => s.replace("self.overflowed = true;", "let _ = path;")],
    ["watched", (s) => s.replace("if written.overflowed { self.entries.keys().cloned().collect() } else { written.paths }", "written.paths")],
    ["backend", (s) => s.replace("if let Some(on_write) = &shared.on_write { for path in written { on_write(path); } }\n    deliver(shared, msg);", "deliver(shared, msg);\n    if let Some(on_write) = &shared.on_write { for path in written { on_write(path); } }")],
    ["backend", (s) => s.replace("EventKind::Modify(ModifyKind::Data(_))", "EventKind::Modify(ModifyKind::Any)")],
    ["apple", (s) => s.replace("OnWrite, ", "")],
    ["macos", (s) => s.replace("with_writes", "with_other")],
  ];
  for (const [key, mutate] of mutations) {
    assert.ok(pluginWatchWriteProblems({ ...GOOD_FIXTURES, [key]: mutate(GOOD_FIXTURES[key]) }).length > 0, key);
  }
});
