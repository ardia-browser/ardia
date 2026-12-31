import { expect, test } from "bun:test";
import { PREPARE_ACTION, targetPoint, VISIBLE_CONTENT } from "../src/browse/act/pointer.ts";
import { Element } from "../src/browse/state/page.ts";
import { FakeRenderer } from "./m3/act-fakes.ts";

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
  return new Function("document", "NodeFilter", "getComputedStyle", `return (${VISIBLE_CONTENT})`)(document, { SHOW_ELEMENT: 1 }, (node: object) => ({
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

test("the traversal limit preserves a checked child but never an unchecked wrapper", () => {
  const content = probe();
  const heading = { ...wrapper([]), getBoundingClientRect: () => box };
  const filler = Array.from({ length: 400 }, () => wrapper([]));
  const card = (children: unknown[]) => wrapper([{ ...wrapper(children), getBoundingClientRect: () => box }]);
  for (const withText of [false, true]) {
    expect(content(card([heading, ...filler]), withText)).toBe(heading);
    expect(content(card([...filler, heading]), withText)).toBeNull();
  }
});

test("a label stands in for a link only without an associated control", () => {
  const content = probe();
  const label = { ...wrapper([]), tagName: "LABEL", control: null, getBoundingClientRect: () => box };
  for (const withText of [false, true]) {
    expect(content(wrapper([label]), withText)).toBe(label);
    expect(content(wrapper([{ ...label, control: {} }]), withText)).toBeNull();
  }
});

test("only the first recognized role decides whether a card child is independent", () => {
  const content = probe();
  for (const [role, independent] of [["heading button", false], ["unknown HEADING link", false], ["button heading", true], ["unknown LINK heading", true]] as const) {
    const child = { ...wrapper([]), getAttribute: () => role, getBoundingClientRect: () => box };
    for (const withText of [false, true]) expect(content(wrapper([child]), withText)).toBe(independent ? null : child);
  }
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

test("a text-only card can gain a layout box while settling", async () => {
  class CardRenderer extends FakeRenderer {
    override async call(fn: string, args: unknown[] = []): Promise<unknown> {
      if (fn === PREPARE_ACTION && args[3]) {
        return { connected: true, width: 1000, height: 800, box: true, moved: true, textBox: [20, 20, 50, 40], top: [35, 30] };
      }
      return super.call(fn, args);
    }
  }
  const renderer = new CardRenderer();
  const [x, y] = await targetPoint(renderer.page, new Element("F", "O", 1, "@e1"), false);
  expect([x, y]).toEqual([60, 25]);
  expect(renderer.sent.some(([method]) => method === "DOM.getContentQuads")).toBe(true);
});

test("embedded frames and independent controls cannot stand in for a card", () => {
  const content = probe();
  const heading = { ...wrapper([]), tagName: "H2", getBoundingClientRect: () => box };
  expect(content(wrapper([{ ...heading, getAttribute: () => "button" }]), true)).toBeNull();
  expect(content(wrapper([{ ...heading, getAttribute: () => "heading" }]), true)?.tagName).toBe("H2");
  for (const tagName of ["IFRAME", "FRAME", "OBJECT", "EMBED", "FENCEDFRAME", "PORTAL", "BUTTON", "SELECT"]) {
    const child = { ...wrapper([heading]), tagName, getBoundingClientRect: () => box };
    const slot = { ...wrapper([]), tagName: "SLOT", assignedNodes: () => [child] };
    for (const withText of [false, true]) {
      for (const tagName of ["A", "BUTTON"]) {
        const card = { ...wrapper([child]), tagName };
        expect(content(card, withText)).toBeNull();
        expect(content({ ...card, shadowRoot: { childNodes: [child] } }, withText)).toBeNull();
        expect(content({ ...card, shadowRoot: { childNodes: [slot] } }, withText)).toBeNull();
        expect(content(wrapper([{ ...heading, childNodes: [child] }]), withText)).toBeNull();
        expect(content(wrapper([child, heading]), withText)).toBe(heading);
      }
    }
  }
});
