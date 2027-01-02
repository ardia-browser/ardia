import { expect, test } from "bun:test";
import { outsideItsFrame, PREPARE_ACTION, targetPoint, VISIBLE_CONTENT } from "../src/browse/act/pointer.ts";
import { Element } from "../src/browse/state/page.ts";
import { FakeRenderer } from "./m3/act-fakes.ts";

const box = { width: 80, height: 20 };
const empty = { width: 0, height: 0 };

function wrapper(children: unknown[]) {
  return { nodeType: 1, childNodes: children, getBoundingClientRect: () => empty };
}

function probe(rects: unknown[] = [box]) {
  const document = {
    createRange: () => ({ selectNodeContents() {}, getClientRects: () => rects }),
  };
  const find = new Function("document", "getComputedStyle", `return (${VISIBLE_CONTENT})`)(document, (node: object) => ({
    display: "contents", visibility: "visible", opacity: "1", ...node,
  }));
  return (node: object) => find(node)?.content ?? null;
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
  expect(content(card([heading, ...filler]))).toBe(heading);
  expect(content(card([...filler, heading]))).toBeNull();
});

test("a label stands in for a link only without an associated control", () => {
  const content = probe();
  const label = { ...wrapper([]), tagName: "LABEL", control: null, getBoundingClientRect: () => box };
  expect(content(wrapper([label]))).toBe(label);
  expect(content(wrapper([{ ...label, control: {} }]))).toBeNull();
});

test("non-rendered subtrees do not block a visible card wrapper", () => {
  const content = probe();
  const button = { ...wrapper([]), tagName: "BUTTON", display: "block" };
  for (const node of [button, wrapper([button])]) {
    const section = { ...wrapper([{ ...node, display: "none" }]), getBoundingClientRect: () => box };
    expect(content(wrapper([section]))).toBe(section);
    expect(content(wrapper([{ ...section, childNodes: [node] }]))).toBeNull();
  }
});

test("custom elements can supply visible light DOM as well as open shadow content", () => {
  const content = probe();
  for (const host of [{ tagName: "X-PANEL" }, { tagName: "DIV", hasAttribute: (name: string) => name === "is" }]) {
    const child = { ...wrapper([]), ...host, shadowRoot: null, getBoundingClientRect: () => box };
    expect(content(wrapper([child]))).toBe(child);
    const open = { ...child, shadowRoot: { childNodes: [] } };
    expect(content(wrapper([open]))).toBe(open);
  }
});

test("a hidden wrapper can have visible children, including inherited editable content", () => {
  const content = probe();
  const heading = { ...wrapper([]), getBoundingClientRect: () => box, isContentEditable: true, parentElement: { isContentEditable: true } };
  const section = { ...wrapper([heading]), display: "block", visibility: "hidden", tagName: "BUTTON", checkVisibility: () => false };
  expect(content(wrapper([section]))).toBe(heading);
  expect(content(wrapper([{ ...section, contentVisibility: "hidden" }]))).toBeNull();
  expect(content(wrapper([{ ...heading, parentElement: {} }]))).toBeNull();
});

test("only the first recognized role decides whether a card child is independent", () => {
  const content = probe();
  for (const [role, independent] of [["heading button", false], ["unknown HEADING link", false], ["button heading", true], ["unknown LINK heading", true]] as const) {
    const child = { ...wrapper([]), getAttribute: () => role, getBoundingClientRect: () => box };
    expect(content(wrapper([child]))).toBe(independent ? null : child);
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
        expect(content(card)).toBe(visible ? box : null);
        expect(content({ ...card, display: "block" })).toBeNull();
        expect(content(wrapper([text]))).toBeNull();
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
    expect(content({ ...card, parentElement: host })).toBe(expected);
    expect(content({ ...card, assignedSlot: slot })).toBe(expected);
  }
});

test("a text-only card can gain a layout box while settling", async () => {
  class CardRenderer extends FakeRenderer {
    override async call(fn: string, args: unknown[] = []): Promise<unknown> {
      if (fn === PREPARE_ACTION && args[3]) {
        return { connected: true, width: 1000, height: 800, box: true, moved: true, contentBox: [20, 20, 50, 40], top: [35, 30] };
      }
      return super.call(fn, args);
    }
  }
  const renderer = new CardRenderer();
  const [x, y] = await targetPoint(renderer.page, new Element("F", "O", 1, "@e1"), false);
  expect([x, y]).toEqual([60, 25]);
  expect(renderer.sent.some(([method]) => method === "DOM.getContentQuads")).toBe(true);
});

test("an offscreen frame scrolls the rendered child and rechecks the new point", async () => {
  const card = new Element("child", "card", 1, "@f1e1");
  const heading = new Element("child", "heading", 2, "heading");
  class Frame extends FakeRenderer {
    override async call(fn: string, args: unknown[] = []): Promise<unknown> {
      if (fn === PREPARE_ACTION) {
        const y = this.sent.some(([method]) => method === "DOM.scrollIntoViewIfNeeded") ? 30 : 1500;
        return { connected: true, box: true, contentBox: [10, 20, 60, 40], contentElement: true, top: [35, y] };
      }
      if (fn.includes("?.hit")) return { objectId: "heading" };
      if (args[1] === heading) return true;
      return super.call(fn, args);
    }
    async elementFrom() { return heading; }
    async resolveBackend() { return heading; }
    override async send(method: string, params: Record<string, unknown> | null = null) {
      if (method === "DOM.getNodeForLocation") return { backendNodeId: 2, frameId: "child" };
      return super.send(method, params);
    }
  }
  const frame = new Frame();
  expect((await targetPoint(frame.page, card, false)).slice(0, 2)).toEqual([35, 30]);
  expect(frame.params.find(([method]) => method === "DOM.scrollIntoViewIfNeeded")?.[1]).toEqual({ backendNodeId: 2 });
});

test("a content point needs a confirmed hit in its own frame outside closed roots", async () => {
  const card = new Element("child", "card", 1, "@f1e1");
  for (const kind of ["other frame", "closed", "unresolved", "unavailable", "open"]) {
    const renderer = new FakeRenderer();
    const page = renderer.page;
    page.send = async (method) => {
      if (method === "DOM.getNodeForLocation") return kind === "unavailable" ? {} : { frameId: kind === "other frame" ? "F" : "child", backendNodeId: 2 };
      return { node: { shadowRoots: [{ shadowRootType: kind }] } };
    };
    page.resolveBackend = async () => kind === "unresolved" ? null : new Element("F", "child", 2, "child");
    page.call = async (fn) => fn.includes("?.hit") ? { objectId: "heading" } : true;
    expect(await outsideItsFrame(page, card, 32, 20, true) === null).toBe(kind === "open");
  }
});

test("shared targeting checks the actual hit for both text and boxed shadow content", () => {
  class Rect {
    left = 10;
    top = 20;
    width = 80;
    height = 20;
    right = 90;
    bottom = 40;
  }
  const rect = new Rect();
  const win = { get top() { return this; } };
  const style = () => ({ display: "contents", visibility: "visible", opacity: "1" });
  const api = { hitTest: () => null, describe: (node: { tagName: string }) => node.tagName };
  const prepare = new Function("window", "document", "DOMRect", "getComputedStyle", "ardiaBrowse", "innerWidth", "innerHeight", `return (${PREPARE_ACTION})`);
  for (const boxed of [true, false]) {
    const card = {
      ...wrapper([]), isConnected: true, matches: () => false, getAttribute: () => null, getClientRects: () => [],
      shadowRoot: { childNodes: [] as object[], elementFromPoint: (): object => hit },
    };
    const child = {
      ...wrapper([{ nodeType: 3, data: "Card" }]), parentNode: { host: card },
      getBoundingClientRect: () => boxed ? rect : empty, getClientRects: () => [rect],
    };
    card.shadowRoot.childNodes.push(child);
    let hit: object = child;
    const document = {
      elementFromPoint: () => card, getAnimations: () => [],
      createRange: () => ({ selectNodeContents() {}, getClientRects: () => [rect] }),
    };
    const aim = prepare(win, document, Rect, style, api, 800, 600);
    expect(aim(card, 0.5, 0.5, false, false)).toMatchObject({ top: [50, 30], contentElement: boxed });
    for (const tagName of ["IFRAME", "FRAME", "OBJECT", "EMBED", "BUTTON"]) {
      hit = { parentElement: { tagName, parentNode: { host: card } } };
      expect(aim(card, 0.5, 0.5, false, false)).toMatchObject({ top: [50, 30], cover: tagName, box: true });
    }
  }
});

test("embedded frames and independent controls cannot stand in for a card", () => {
  const content = probe();
  const heading = { ...wrapper([]), tagName: "H2", getBoundingClientRect: () => box };
  expect(content(wrapper([{ ...heading, getAttribute: () => "button" }]))).toBeNull();
  expect(content(wrapper([{ ...heading, getAttribute: () => "heading" }]))?.tagName).toBe("H2");
  for (const tagName of ["IFRAME", "FRAME", "OBJECT", "EMBED", "FENCEDFRAME", "PORTAL", "BUTTON", "SELECT"]) {
    const child = { ...wrapper([heading]), tagName, getBoundingClientRect: () => box };
    const slot = { ...wrapper([]), tagName: "SLOT", assignedNodes: () => [child] };
    for (const tagName of ["A", "BUTTON"]) {
      const card = { ...wrapper([child]), tagName };
      expect(content(card)).toBeNull();
      expect(content({ ...card, shadowRoot: { childNodes: [child] } })).toBeNull();
      expect(content({ ...card, shadowRoot: { childNodes: [slot] } })).toBeNull();
      expect(content(wrapper([{ ...heading, childNodes: [child] }]))).toBeNull();
      expect(content(wrapper([child, heading]))).toBe(heading);
    }
  }
});
