import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { CLAIMED, Claims, claimsFor, commandOf, hostKeys } from "../src/claims.ts";
import { COMMANDS } from "../src/shortcuts.ts";

test("the keys the browser would keep are claimed as the browser spells them", () => {
  assert.equal(hostKeys("shift+mod+s"), "mod+shift+s");
  assert.equal(hostKeys("mod+-"), "mod+-");
  assert.equal(hostKeys("mod+="), "mod+=");
  assert.equal(hostKeys("right"), null, "a bare key already gets here");
  const claimed = new Map(claimsFor({}, false).map(([command, keys]) => [keys, commandOf(command)]));
  assert.equal(claimed.get("mod+="), "pdf-viewer.zoomIn");
  assert.equal(claimed.get("mod+shift+="), "pdf-viewer.zoomIn");
  assert.equal(claimed.get("mod+0"), "pdf-viewer.actualSize");
  assert.equal(claimed.get("mod+f"), "pdf-viewer.find");
  assert.equal(claimed.has("mod+d"), false, "the browser's own key until a mark is selected");
  assert.ok(claimsFor({}, true).some(([, keys]) => keys === "mod+d"));
  assert.ok(CLAIMED.every((id) => COMMANDS.some((command) => command.id === id)));
  assert.deepEqual(claimsFor({ zoomIn: ["alt+mod+u"] }, false)[0], ["pdf-viewer.zoomIn:key", "mod+alt+u"], "a custom key too");
  const own = JSON.parse(readFileSync(new URL("../plugin.json", import.meta.url), "utf8")).contributes.shortcuts.map((entry: { command: string }) => entry.command);
  assert.ok(claimsFor({}, true).every(([command]) => !own.includes(command)), "giving a key back never drops one from the manifest");
});

test("keys are given back when the PDF isn't in front, in order, however fast tabs change", async () => {
  const held = new Map<string, Set<string>>();
  let calls = 0;
  const claims = new Claims({
    register: async (command, keys) => {
      calls++;
      await new Promise((done) => setImmediate(done));
      held.set(command, (held.get(command) ?? new Set()).add(keys));
    },
    unregister: async (command) => void held.delete(command),
  });
  const wanted = claimsFor({}, false);
  await claims.sync(wanted);
  assert.equal(calls, wanted.length);
  await claims.sync(claimsFor({}, false));
  assert.equal(calls, wanted.length, "asked for once");
  void claims.sync([]);
  void claims.sync(wanted);
  await claims.sync([]);
  assert.equal(held.size, 0);
  void claims.sync([]);
  await claims.sync(wanted);
  assert.equal(held.size, new Set(wanted.map(([command]) => command)).size);
});
