import "./load.ts";
import { asked, held } from "./host.ts";
import { begin, cx, isNode, reset } from "./shell.ts";
import type { Node } from "./shell.ts";
import type { DocumentStore } from "../../src/store.ts";

const { Registry } = await import("../../src/store.ts");
const { freeDraws, pressIsClaimed } = await import("../../src/press.ts");
const { settleMotion } = await import("../../src/ui/motion.tsx");
const { default: Viewer } = await import("../../src/viewer.tsx");

export type Placed = { node: Node; path: Node[] };
export type Options = { width?: number; height?: number; bars?: "one" | "two"; dark?: boolean; dirty?: boolean; answers?: Record<string, (params: Record<string, unknown>) => unknown> };
export type Stage = Awaited<ReturnType<typeof openStage>>;

const settle = async () => {
  for (let turn = 0; turn < 6; turn++) await new Promise((done) => setImmediate(done));
};

const LINES = Array.from({ length: 6 }, (_, line) => ({ y: 120 + line * 20, text: "Tiles are drawn in parallel so a page appears" }));

function answer(method: string): unknown {
  if (method === "open") return { docId: "d1", pages: Array.from({ length: 24 }, () => [612, 792]), title: "Pages", author: "Sam", hasOutline: true, hasLayers: true, attachments: 1 };
  if (method === "ping") return { accepts: null };
  if (method === "annots") return { annots: [{ id: "0:0", index: 0, page: 0, kind: "highlight", rects: [[72, 130, 200, 14]], color: "#ffd400", contents: "Check" }] };
  if (method === "outline") return { items: [{ title: "One", page: 0, children: [{ title: "Two", page: 3, children: [] }] }] };
  if (method === "layers") return { layers: [{ id: 1, name: "Marks", visible: true }] };
  if (method === "attachments") return { attachments: [{ index: 0, name: "raw.csv", size: 4000 }] };
  if (method === "flow") return { blocks: [{ kind: "heading", level: 1, page: 0, text: "Rendering" }, { kind: "paragraph", page: 0, text: LINES.map((line) => line.text).join(" ") }] };
  if (method === "textPage") {
    const chars: unknown[] = [];
    const lines = LINES.map(({ y, text }) => {
      const start = chars.length;
      [...text].forEach((ch, at) => chars.push({ ch, rect: { x: 72 + at * 6, y, w: 6, h: 13 } }));
      return { rect: { x: 72, y, w: text.length * 6, h: 13 }, start, end: chars.length };
    });
    return { chars, lines };
  }
  if (method === "links") return { links: [] };
  if (method === "forms") return { fields: [] };
  if (method === "renderThumbnail") return { path: "/thumb.png", w: 612, h: 792 };
  if (method === "selectText") return { text: LINES[0].text, markdown: LINES[0].text, page: 0, rects: [[72, 120, 270, 13]] };
  return { changed: [0], dirty: true, canUndo: true, canRedo: true };
}

export function placedNodes(tree: unknown): Placed[] {
  const out: Placed[] = [];
  const walk = (value: unknown, path: Node[]) => {
    if (Array.isArray(value)) for (const child of value) walk(child, path);
    else if (isNode(value)) {
      out.push({ node: value, path });
      walk(value.props.children, [...path, value]);
    }
  };
  walk(tree, []);
  return out;
}

export async function openStage(options: Options = {}) {
  reset();
  pressIsClaimed();
  freeDraws();
  asked.length = 0;
  const calls: string[] = [];
  const later = new Map<number, () => void>();
  let ticket = 1;
  let clock = 1000;
  const log = <T,>(name: string, value: T) => async () => {
    calls.push(name);
    return value;
  };
  const engine = {
    onTile: () => () => {},
    onFind: () => () => {},
    onRestart: () => () => {},
    request: async (method: string, params: unknown) => {
      calls.push(`${method} ${JSON.stringify(params)}`);
      return options.answers?.[method]?.(params as Record<string, unknown>) ?? answer(method);
    },
  };
  const registry = new Registry({
    engine,
    download: log("download", undefined),
    stagingPath: async (name: string) => `/staging/${name}`,
    remove: async () => {},
    readPref: async () => null,
    writePref: async () => {},
    copy: log("copy", undefined),
    searchBeside: log("search", undefined),
    chooseSavePath: log("chooseSavePath", null),
    print: log("print", undefined),
    openUrl: log("openUrl", undefined),
    defer: (run: () => void) => {
      later.set(ticket, run);
      return ticket++;
    },
    cancel: (handle: unknown) => later.delete(handle as number),
    now: () => (clock += 20),
    stillness: () => true,
    isDark: () => options.dark === true,
  } as never);
  registry.prefs = { ...registry.prefs, bars: options.bars ?? "one" };
  held.registry = registry;
  const doc: DocumentStore = registry.open("tab", "file:///Users/sam/pages.pdf");
  const flush = async () => {
    for (let round = 0; round < 4 && later.size; round++) {
      const due = [...later.values()];
      later.clear();
      for (const run of due) run();
      await settle();
    }
  };
  let tree: unknown = null;
  const draw = () => {
    begin();
    tree = Viewer({ tabId: "tab" }, cx as never);
    return tree;
  };
  const sync = async () => {
    draw();
    await settle();
    await flush();
    settleMotion(cx);
    draw();
  };
  await settle();
  doc.setViewport({ scrollTop: 0, scrollLeft: 0, viewportWidth: options.width ?? 1100, viewportHeight: options.height ?? 760, scaleFactor: 2 });
  await sync();
  if (options.dirty) {
    Object.assign(doc, { canUndo: true, canRedo: true, dirty: true });
    await sync();
  }
  const find = (key: string) => placedNodes(tree).find(({ node }) => node.key === key && typeof node.props.onClick === "function");
  return {
    doc,
    calls,
    sync,
    draw,
    tree: () => tree,
    nodes: () => placedNodes(tree),
    has: (key: string) => placedNodes(tree).some(({ node }) => node.key === key),
    async press(key: string, between: () => void = () => {}) {
      const target = find(key);
      if (!target) throw new Error(`${key} isn't on screen`);
      const chain = [target.node, ...[...target.path].reverse()];
      for (const node of chain) (node.props.onMouseDown as ((event: unknown) => void) | undefined)?.({ x: 1, y: 1, clickCount: 1, modifiers: {} });
      between();
      for (const node of chain) (node.props.onClick as ((event: unknown) => void) | undefined)?.({ x: 1, y: 1, modifiers: {} });
      await sync();
    },
  };
}
