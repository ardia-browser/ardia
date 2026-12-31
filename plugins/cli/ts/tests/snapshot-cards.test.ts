import { expect, test } from "bun:test";
import { ACTIONS_VISIBLE_CONTENT } from "../src/browse/js/index.ts";

const box = { width: 80, height: 20 };
const empty = { width: 0, height: 0 };

function wrapper(children: unknown[]) {
  return { nodeType: 1, childNodes: children, getBoundingClientRect: () => empty };
}

function probe(rects: unknown[] = [box]) {
  const document = {
    createTreeWalker: () => ({ nextNode: () => null }),
    createRange: () => ({ selectNodeContents() {}, getClientRects: () => rects }),
  };
  return new Function("document", "NodeFilter", "getComputedStyle", `return (${ACTIONS_VISIBLE_CONTENT})`)(document, { SHOW_ELEMENT: 1 }, (node: object) => ({
    display: "contents", visibility: "visible", opacity: "1", ...node,
  }));
}

test("a boxless card reaches content through shadow roots and assigned slots", () => {
  const heading = { ...wrapper([]), getBoundingClientRect: () => box };
  const slot = { ...wrapper([]), tagName: "SLOT", assignedNodes: () => [heading] };
  const card = { ...wrapper([]), shadowRoot: { childNodes: [slot] } };
  expect(probe()(card)).toBe(heading);
  expect(probe()({ ...card, shadowRoot: { childNodes: [] } })).toBeNull();
});

test("a card with only display:contents descendants needs rendered, nonblank text", () => {
  const styles = ["contents", "block"].flatMap((display) =>
    ["visible", "hidden"].flatMap((visibility) => ["1", "0"].map((opacity) => ({ display, visibility, opacity }))),
  );
  for (const style of styles) {
    for (const data of ["Option 1", "  "]) {
      for (const rects of [[box], [empty], []]) {
        const text = { nodeType: 3, data };
        const card = wrapper([{ ...wrapper([text]), ...style }]);
        const visible = style.display === "contents" && style.visibility === "visible" && style.opacity === "1" && data.trim() && rects[0] === box;
        const content = probe(rects);
        expect(content(card, true)).toBe(visible ? box : null);
        expect(content(card)).toBeNull();
        expect(content({ ...card, display: "block" }, true)).toBeNull();
        expect(content(wrapper([text]), true)).toBeNull();
      }
    }
  }
});

test("text geometry respects opacity across composed ancestors", () => {
  const content = probe();
  const card = wrapper([wrapper([{ nodeType: 3, data: "Option 1" }])]);
  for (const opacity of ["0", "0.5", "1"]) {
    const host = { opacity };
    const slot = { parentNode: { host } };
    const expected = opacity === "0" ? null : box;
    expect(content({ ...card, parentElement: host }, true)).toBe(expected);
    expect(content({ ...card, assignedSlot: slot }, true)).toBe(expected);
  }
});
