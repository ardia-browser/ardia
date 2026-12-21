import assert from "node:assert/strict";
import { test } from "node:test";
import { signatureFrames, topOwnFrames } from "./freeze-frames.ts";
import { frameKey, frameLabel, imageUuids, nativeFrame, unnamed } from "./native-frames.ts";

const APP = "6c57f7df-5c37-325c-8c92-a15c7007c150";
const ENGINE = "4c4c4449-5555-3144-a17c-2ebff056d510";

test("a signature's place is its top frames from Ardia's own images, top first", () => {
  const frames = JSON.stringify([
    { function: "system + 0x10", in_app: false },
    { function: "Ardia + 0x4400", in_app: true },
    { function: "hermes + 0x1ae528", in_app: true },
    { function: "hermes + 0x1ae2a0", in_app: true },
    { function: "other + 0x0", in_app: false },
  ]);
  assert.deepEqual(topOwnFrames(frames).map((f) => f.raw), ["hermes + 0x1ae2a0", "hermes + 0x1ae528", "Ardia + 0x4400"]);
  assert.deepEqual(topOwnFrames("not json"), []);
  assert.deepEqual(topOwnFrames("{}"), []);
});

test("own frames carry their image's UUID and offset, so they can be named", () => {
  const frames = JSON.stringify([
    { function: "Chromium Framework + 0x318e860", module: "Chromium Framework", image_offset: "0x318e860" },
    { function: "Ardia + 0x327180", module: "Ardia", image_offset: "0x327180" },
    { function: "system + 0x10", module: "system", image_offset: "0x10" },
  ]);
  const images = JSON.stringify([{ name: "Ardia", uuid: APP.toUpperCase() }, { name: "Chromium Framework", uuid: ENGINE }]);
  const top = topOwnFrames(frames, images);
  assert.deepEqual(top, [
    { raw: "Ardia + 0x327180", image: "Ardia", uuid: APP, offset: 0x327180 },
    { raw: "Chromium Framework + 0x318e860", image: "Chromium Framework", uuid: ENGINE, offset: 0x318e860 },
  ]);
  const names = new Map([[frameKey(APP, 0x327180), { symbol: "MenuTarget.undoOrReopenClosedTab(_:)", delta: 400 }]]);
  assert.deepEqual(top.map((f) => frameLabel(f, names)), ["MenuTarget.undoOrReopenClosedTab(_:) + 400", "Chromium Framework + 0x318e860"]);
  assert.deepEqual(unnamed([...top, ...top]).length, 2);
});

test("frames without a known image, or with a malformed offset, stay raw and aren't looked up", () => {
  const images = imageUuids(JSON.stringify([{ name: "Ardia", uuid: "not-a-uuid" }, { name: "Chromium Framework", uuid: ENGINE }]));
  assert.equal(images.size, 1);
  assert.deepEqual(nativeFrame({ function: "Ardia + 0x10", module: "Ardia", image_offset: "0x10" }, images), { raw: "Ardia + 0x10", image: "Ardia", uuid: null, offset: null });
  assert.equal(nativeFrame({ function: "x", module: "Chromium Framework", image_offset: "0x" }, images).offset, null);
  assert.equal(nativeFrame({ function: "x", module: "Chromium Framework", image_offset: "0x" + "f".repeat(14) }, images).offset, null);
  assert.equal(imageUuids("[{").size, 0);
  assert.equal(imageUuids(JSON.stringify([{ name: "Ardia", uuid: APP }, { name: "Ardia", uuid: ENGINE }])).size, 0);
});

const stored = (leafFirst: [string, number][]) =>
  JSON.stringify(
    leafFirst
      .slice()
      .reverse()
      .map(([module, offset]) => ({ function: `${module} + 0x${offset.toString(16)}`, module, image_offset: `0x${offset.toString(16)}` })),
  );

test("a stall inside macOS code is placed by the eight system frames nearest it, whatever the stack's depth", () => {
  const system = (n: number): [string, number][] => Array.from({ length: n }, (_, i) => ["system", 0x100 + i]);
  const loop: [string, number][] = [["Chromium Framework", 0x4720778], ["Chromium Framework", 0x2cc368], ["Chromium Framework", 0x3df25c4]];
  const leaf = Array.from({ length: 8 }, (_, i) => `system + 0x${(0x100 + i).toString(16)}`);
  const images = JSON.stringify([{ name: "Chromium Framework", uuid: ENGINE }]);
  assert.deepEqual(signatureFrames(stored([...system(21), ...loop]), images).map((f) => f.raw), leaf);
  assert.deepEqual(signatureFrames(stored([...system(22), ...loop.slice(0, 2)])).map((f) => f.raw), leaf);
  assert.deepEqual(signatureFrames(stored([...system(24)])).map((f) => f.raw), leaf);
});

test("a stall with an own frame among the eight nearest frames, or too few frames, keeps its top own frames", () => {
  const own: [string, number][] = [["Ardia", 0x10], ["Chromium Framework", 0x20], ["Ardia", 0x30], ["Ardia", 0x40]];
  const calling = stored([["system", 1], ["system", 2], ...own, ...Array.from({ length: 12 }, (_, i): [string, number] => ["system", 0x100 + i])]);
  assert.deepEqual(signatureFrames(calling), topOwnFrames(calling));
  assert.deepEqual(signatureFrames(calling).map((f) => f.raw), ["Ardia + 0x10", "Chromium Framework + 0x20", "Ardia + 0x30"]);
  assert.deepEqual(signatureFrames(stored(Array.from({ length: 7 }, (_, i): [string, number] => ["system", i]))), []);
  assert.deepEqual(signatureFrames("not json"), []);
});
