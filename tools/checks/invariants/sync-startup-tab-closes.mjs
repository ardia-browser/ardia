import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const coordinator = production(read("crates/app/src/coordinator.rs"));
const bridge = production(read("crates/app/src/sync_engine/ui_bridge.rs")) +
  production(read("crates/app/src/sync_engine/ui_bridge/watch_store.rs"));
const choices = production(read("crates/sync/src/choices.rs"));

function coversStartup(app, sync, save) {
  const install = functionBody(sync, "install") ?? "";
  const beforeLoop = install.split("engine.start_loop(");
  return (
    /watch_store\(&coordinator\)/.test(functionBody(app.slice(app.indexOf("impl AppCoordinator {")), "new")) &&
    /hold_closes\(/.test(functionBody(sync, "watch_store")) &&
    beforeLoop.length === 2 &&
    /apply_choice\(&engine,/.test(beforeLoop[0]) &&
    /ClosedTabs\(closes\)\s*=>\s*engine\.record_startup_closes/.test(functionBody(sync, "apply_choice")) &&
    ["write_choices_each", "write_unmigrated"].every((name) =>
      /ClosedTabs\(closes\)\s*=>\s*\{\s*if !record_closes\(/.test(functionBody(save, name)),
    )
  );
}

test("manual closes are observed from launch and survive either sync startup or quit (#21008)", () => {
  assert.ok(coversStartup(coordinator, bridge, choices));
});

test("starting the watcher late or dropping a startup or quit path is caught", () => {
  const inputs = [coordinator, bridge, choices];
  for (const [file, call] of [
    [0, "watch_store(&coordinator)"],
    [1, "hold_closes(&prev"],
    [1, "apply_choice(&engine, choice)"],
    [1, "engine.record_startup_closes"],
  ]) {
    assert.ok(!coversStartup(...inputs.with(file, inputs[file].replace(call, ""))), call);
  }
  for (const name of ["write_choices_each", "write_unmigrated"]) {
    const body = functionBody(choices, name);
    assert.ok(!coversStartup(coordinator, bridge, choices.replace(body, body.replace("record_closes(", ""))), name);
  }
});
