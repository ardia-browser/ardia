import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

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
