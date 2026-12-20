import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";
import { closingBrace } from "../../../scripts/lib/rust-structure.mjs";

const picksOnPress = (source) => {
  const code = maskLiterals(production(source));
  const picks = /\bPickTab(?:IntoGroup)?\b/;
  const presses = [...code.matchAll(/\.on_mouse_down\s*\(/g)].map((press) => {
    let end = press.index + press[0].length;
    for (let depth = 1; depth > 0 && end < code.length; end++) depth += { "(": 1, ")": -1 }[code[end]] ?? 0;
    return ["on_mouse_down", code.slice(press.index, end)];
  });
  const handlers = [...code.matchAll(/\bfn\s+(\w+)\s*\([^{]*?->\s*impl\s+Fn\s*\(\s*&(?:gpui::)?MouseDownEvent[^{]*\{/g)].map((handler) => {
    const open = handler.index + handler[0].length - 1;
    return [handler[1], code.slice(open, closingBrace(code, open))];
  });
  return [...presses, ...handlers].filter(([, body]) => picks.test(body)).map(([name]) => name);
};

test("sidebar tabs switch on release so a drag never selects the tab it lifts (#12286)", () => {
  const found = rust(`${ui}/sidebar`).flatMap((path) => picksOnPress(read(path)).map((name) => `${path}: ${name}`));
  assert.deepEqual(found, [], "pick tabs from sidebar::tab_press::on_release, not on mouse down");
});

test("the check for picks on press sees inline and returned handlers, and allows picks on release", () => {
  assert.deepEqual(picksOnPress("fn row() { div().on_mouse_down(MouseButton::Left, move |_, _, cx| { emit.send(Msg::PickTab { tab: id.clone() }, cx); }); }"), ["on_mouse_down"]);
  assert.deepEqual(picksOnPress("fn pick(c: &Chrome) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static { move |_, _, cx| emit.send(Msg::PickTabIntoGroup(id.clone()), cx) }"), ["pick"]);
  assert.deepEqual(picksOnPress("fn row() { div().on_mouse_down(MouseButton::Left, press(c)).capture_any_mouse_up(pick(c)); emit.send(Msg::PickTab { tab }, cx); }"), []);
});
