import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const coordinator = production(read("crates/app/src/coordinator.rs"));
const watcher = "crates/app/src/sync_engine/ui_bridge/watch_store.rs";
const bridge = production(read("crates/app/src/sync_engine/ui_bridge.rs")) + production(read(watcher));

function problems(coordinator, bridge) {
  const launch = functionBody(coordinator.slice(coordinator.indexOf("impl AppCoordinator {")), "new") ?? "";
  const body = (name) => functionBody(bridge, name) ?? "";
  return [
    [/ui_bridge::watch_store\(&coordinator\)/.test(launch), "AppCoordinator::new watches the store"],
    [!/watch_store\(/.test(body("install")), "install doesn't start the watch, since a tab can close before it"],
    [/record_closes\(&coordinator, closes\)/.test(body("watch_store")), "watch_store hands every close to record_closes"],
    [/sync_engine\.is_none\(\)[\s\S]*hold_closes\(closes\)/.test(body("record_closes")), "record_closes holds a close until sync has loaded"],
  ].flatMap(([holds, rule]) => (holds ? [] : [rule]));
}

test("sync sees a tab close from launch on, not only once it has loaded (#21008)", () => {
  assert.deepEqual(problems(coordinator, bridge), []);
});

test("only the watch that runs from launch looks for closed tabs (#21008)", () => {
  const callers = rust("crates/app/src").filter((path) => /\bclosed_open_tabs\(/.test(production(read(path))));
  assert.deepEqual(callers, [watcher]);
});

test("a late watch or a dropped close is caught", () => {
  const late = [
    coordinator.replace("crate::sync_engine::ui_bridge::watch_store(&coordinator);", ""),
    bridge.replace("engine.start_loop();", "watch_store(coordinator);\n    engine.start_loop();"),
  ];
  assert.equal(problems(...late).length, 2);
  assert.equal(problems(coordinator, bridge.replace("bridge.sync_init.hold_closes(closes);", "")).length, 1);
  assert.equal(problems(coordinator, bridge.replace("record_closes(&coordinator, closes);", "")).length, 1);
});
