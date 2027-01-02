import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";

const GUARD = `${app}/control_ops/shared_folders.rs`;
const LOOKUP = /\bshared_folders\(|\.shared_folders\b|\bshared_group_of\(/g;
const handler = (path) => /\/(?:ipc|control_)[^/]*(?:\.rs$|\/)/.test(path.slice(app.length)) && !/(?:^|[/_])tests?(?:\.rs$|\/)|\/regressions\.rs$/.test(path);
const lookups = (text) => production(text).match(LOOKUP) ?? [];
const TOGETHER = /\(bridge\.sync_engine, bridge\.shared_folders\) = \(Some\([^;]*\), Some\([^;]*\)\);/;

test("the ardia command asks FolderGuard about shared folders, so a list that hasn't loaded never reads as not shared (#21148)", () => {
  assert.deepEqual(lookups("fn f() { let Some(x) = ui_bridge::shared_folders(c) else { return Ok(()) }; }"), ["shared_folders("]);
  assert.deepEqual(lookups("fn f() { c.bridge.lock().shared_folders.clone(); shared_group_of(s, f, g); }"), [".shared_folders", "shared_group_of("]);
  const handlers = rust(app).filter(handler);
  for (const path of [GUARD, `${app}/ipc.rs`, `${app}/control_tabs.rs`, `${app}/control_apply/batch.rs`]) assert.ok(handlers.includes(path), path);
  const found = handlers.filter((path) => lookups(read(path)).length);
  assert.deepEqual(found, [GUARD], "use FolderGuard from control_ops/shared_folders.rs, which refuses while the list loads");
  assert.deepEqual(lookups(read(GUARD)), [".shared_folders", "shared_group_of(", "shared_folders("], "only FolderGuard and sharedFolders.list look folders up");
});

test("sync and its shared folders appear under one lock, so no reader sees sync running without them (#21148)", () => {
  const bridge = production(read(`${app}/sync_engine/ui_bridge.rs`));
  assert.match(functionBody(bridge, "install"), TOGETHER);
  const writes = rust(`${app}/sync_engine`).flatMap((path) => production(read(path)).match(/\bbridge(?:\.lock\(\))?\.(?:sync_engine|shared_folders) = /g) ?? []);
  assert.deepEqual(writes, [], "set sync_engine and shared_folders together in install");
});

const SWALLOWED = /\b(?:load_folders|read_folders)\([^;]*?\)\s*\.(?:ok|unwrap_or\w*)\(/;
const sharedFolders = (name) => production(read(`${app}/shared_folders/${name}.rs`));

test("a shared folder list that can't be read never reads as a list without folders (#21293)", () => {
  assert.match("load_folders(dir).unwrap_or_default()", SWALLOWED);
  assert.match("read_folders(dir).ok()", SWALLOWED);
  assert.doesNotMatch("read_folders(dir)?.unwrap_or_default()", SWALLOWED);
  assert.deepEqual(rust(app).filter((path) => SWALLOWED.test(production(read(path)))), []);
  const guard = production(read(GUARD));
  assert.match(functionBody(guard, "new"), /Some\(folders\) => Self::of\(folders\)/);
  assert.match(functionBody(guard, "of"), /match folders\.unusable\(\) \{\s*Some\(problem\) => Self::Unreadable\(problem\),\s*None => Self::Ready\(/);
  assert.equal(guard.match(/Self::Ready\([^)]*\.clone\(\)\)/g)?.length, 1, "only FolderGuard::of says the list is ready");
  for (const name of ["protects", "protects_key"]) assert.match(functionBody(guard, name), /Self::Loading \| Self::Unreadable\(_\) =>/, `${name} treats an unreadable list like one that hasn't loaded`);
  assert.match(functionBody(guard, "list"), /folders\.unusable\(\)[\s\S]*\.statuses\(\)/);
  const bindings = sharedFolders("bindings");
  assert.match(functionBody(bindings, "new"), /let unusable = loaded\.as_ref\(\)\.err\(\)/);
  assert.match(functionBody(bindings, "load_again_if_unusable"), /self\.saving\.lock\(\)[\s\S]*write_fenced\([\s\S]*\*self\.folders\.lock\(\) = folders;[\s\S]*\*unusable = None;/, "the folders are in place before the list counts as usable");
  assert.match(functionBody(production(read(`${app}/shared_folders/bindings/rounds.rs`)), "run_rounds"), /let polls = unusable \|\|[\s\S]*load_again_if_unusable\(\)/);
  const storage = sharedFolders("storage");
  assert.match(functionBody(storage, "read_folders"), /ErrorKind::NotFound => return Ok\(None\),\s*Err\(error\) => return Err\(error\),/, "only a missing file is a fresh profile");
  for (const name of ["folders_in", "folder_in"]) assert.doesNotMatch(functionBody(storage, name), /\bcontinue\b|\.flatten\(\)/, `${name} drops a damaged folder`);
  const display = rust(app).filter((path) => /\bload_shared_folders\(/.test(production(read(path))));
  assert.deepEqual(display, [`${app}/sync_status.rs`], "documents::load_shared_folders is empty for a damaged list, so it is only for display");
});

const DISPATCH = `${app}/coordinator/dispatch.rs`;
const LATE_WRITERS = ["downloads", "focus", "handoff", "history", "offscreen", "profiles", "windows"];
const gated = (body, write) => {
  const at = body.indexOf("self.refuse_shared_change(&action)");
  return at >= 0 && at < body.search(write);
};
const directWrites = (text) => production(text).match(/\bstore(?:\(\))?\s*\.(?:dispatch\w*|edit|replace\w*)\(|\bdispatch_(?:to_store|quietly_if)\(|\bcommit_action\(/g) ?? [];

test("every action the ardia command dispatches is checked against shared folders first (#21287)", () => {
  const dispatch = production(read(DISPATCH));
  for (const name of ["dispatch_action", "dispatch_quietly"]) assert.ok(gated(functionBody(dispatch, name), /self\.(?:note_close_request|show_held_windows_focused_by|dispatch_to_store)\(/), `${name} checks before it does anything`);
  assert.ok(!gated("self.dispatch_to_store(action); self.refuse_shared_change(&action)?;", /self\.dispatch_to_store\(/));
  const ipc = production(read(`${app}/ipc.rs`));
  const answer = functionBody(ipc, "answer_control_with_activation");
  assert.match(answer, /if crate::launch_open::opens_launch_links\(method\) \{\s*return answer\(\);\s*\}\s*crate::control_ops::shared_folders::guarding\(answer\)\s*\}?\s*$/);
  assert.equal(rust(app).flatMap((path) => production(read(path)).match(/\.answer_admitted\(/g) ?? []).length, 1, "answer_admitted runs only inside guarding");
  const batch = production(read(`${app}/control_apply/batch.rs`));
  assert.equal(batch.match(/\.run_op\(/g)?.length, batch.match(/guarding\(\|\| runner\.run_op\(/g)?.length, "each apply operation runs inside guarding");
  assert.match(functionBody(production(read(`${app}/menu_bridge.rs`)), "for_ui"), /self\.refuse_shared_change_by_window\(command, &window\)\?;[\s\S]*shared_folders::checked_again_by_window\(command\)[\s\S]*FROM_CLI[\s\S]*Action::SetPopover/);
  const guard = production(read(GUARD));
  const named = (name) => [...new Set(functionBody(guard, name).match(/\bCommand::(?!from_key)\w+/g))].sort();
  assert.deepEqual(named("checked_again_by_window"), named("run_by_window"), "a command tried before the handover is checked again when the window runs it");
  assert.match(production(read(`${ui}/window/browser_window.rs`)), /strip_prefix\(crate::window::commands::FROM_CLI\)[\s\S]{0,400}Some\(command\) => host\.guarding_shared_folders\(/);
  assert.match(functionBody(production(read(`${app}/coordinator/ui_host.rs`)), "guarding_shared_folders"), /shared_folders::guarding\(/);
});

test("no command handler writes the store past the shared folder check (#21287)", () => {
  assert.equal(directWrites("fn f() { c.store().dispatch(a); c.store.edit(f); store.replace(s); c.dispatch_to_store(a); }").length, 4);
  assert.deepEqual(directWrites("fn f() { c.dispatch_action(a)?; c.dispatch_quietly(a); }"), []);
  const handlers = rust(app).filter(handler);
  assert.deepEqual(handlers.filter((path) => directWrites(read(path)).length), [], "use dispatch_action or dispatch_quietly");
  const late = handlers.filter((path) => /\/control_ops\/\w+\.rs$/.test(path) && /\bLater\(\w+\)/.test(production(read(path))) && /\bdispatch_(?:action|quietly)\(/.test(production(read(path))));
  assert.deepEqual(late.map((path) => path.match(/(\w+)\.rs$/)[1]).sort(), LATE_WRITERS, "a handler that answers later writes outside guarding: call FolderGuard first if it can change a folder, then list it here");
  assert.match(functionBody(production(read(`${app}/control_ops/offscreen.rs`)), "take_off_screen"), /\.check_tab\([\s\S]*Action::ForgetTabs/);
  assert.match(functionBody(production(read(`${app}/control_ops/tab_fork.rs`)), "close_quietly"), /\.check_tab\([\s\S]*leave_states[\s\S]*Action::ForgetTabs/, "a refused close leaves the page's unsaved-changes question in place");
});
