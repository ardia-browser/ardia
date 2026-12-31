import assert from "node:assert/strict";
import { test } from "node:test";
import { files, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("a file promise dragged out of Ardia still answers after its page closes (#20224)", () => {
  const source = production(read("crates/app/src/drag_sessions/macos.rs"));
  const hooks = functionBody(source, "end_each_drag_once");
  for (const [name, input, kept] of [["begin", "event", "BEGIN"], ["begin_by_gesture", "gesture", "BEGIN_BY_GESTURE"]]) {
    assert.match(hooks, new RegExp(`beginDraggingSessionWithItems:${input}:source:[^]*?&${kept},\\s*unsafe\\s*\\{\\s*std::mem::transmute::<Begin, Imp>\\(${name}\\)`), `${name} is hooked`);
    assert.match(functionBody(source, name), /file_promises::outlive_their_source\(items\);[^]*\boriginal\(/,
      "macOS asks for every open promise as Ardia quits, and raises when nobody is left to name the file");
  }
  const makers = ["crates/app/src", "crates/app/swift", "crates/webkit/src", "third_party/gpui/gpui_macos/src"]
    .flatMap((dir) => files(dir, (path) => /\.(?:rs|swift)$/.test(path)))
    .filter((path) => /\bNSFilePromiseProvider\b/.test(production(read(path))));
  assert.deepEqual(makers, ["crates/app/src/drag_sessions/file_promises.rs"],
    "a promise made anywhere else needs a delegate that lives as long as it does");
});
