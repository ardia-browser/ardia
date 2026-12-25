import assert from "node:assert/strict";
import { test } from "node:test";
import { MOST_ORDER, hostOrder, leavesOf, orderPage, ownOrder } from "../src/anchor.ts";
import { CODE_PAD, LIST_GAP, REACH_SIDE, readReach } from "../src/read-text.ts";
import { READ_GAP, blockLook } from "../src/read.ts";
import type { FlowBlock, ReadSelection } from "../src/types.ts";

process.env.STAGE_SELECTS = "1";
const { openStage } = await import("./stage/open.ts");
type Stage = Awaited<ReturnType<typeof openStage>>;

const PAGES = 5364;
const HIGH = 420;
const wordsOf = (page: number) => ({ heading: `Heading ${page + 1}`, text: `Page ${page + 1} explains its rules.`, list: `- first ${page + 1}\n- second ${page + 1}`, code: `mov eax, ${page + 1}` });

const flow = (params: Record<string, unknown>) => ({
  bodySize: 10,
  blocks: ((params.pages as number[] | undefined) ?? Array.from({ length: 24 }, (_, at) => at)).flatMap((page) => {
    const { heading, text, list, code } = wordsOf(page);
    return [{ kind: "heading", level: 1, page, text: heading }, { kind: "paragraph", page, text }, { kind: "list", page, text: list }, { kind: "code", page, text: code }];
  }),
});

async function reading(page: number): Promise<Stage> {
  const stage = await openStage({ answers: { flow, open: () => ({ docId: "d1", pages: Array.from({ length: PAGES }, () => [612, 792]), title: "Manual" }) } });
  stage.doc.goToPage(page);
  await stage.doc.setMode("read");
  await stage.sync();
  await measured(stage);
  return stage;
}

async function measured(stage: Stage): Promise<void> {
  for (let round = 0; round < 40 && stage.doc.readMeasures().length; round++) {
    for (const wanted of stage.doc.readMeasures()) stage.doc.noteReadHeight(wanted, HIGH, stage.doc.beside, stage.doc.readSize);
    await stage.sync();
  }
}

type Words = { text: string; group: string; order: number; onSelection?: (selection: ReadSelection) => void };
const live = (stage: Stage): Words[] => stage.nodes().filter(({ node }) => node.type === "SelectableText" && node.props.onSelection).map(({ node }) => node.props as Words);

function hostGroup(words: Words[]): Map<number, Words> {
  assert.equal(new Set(words.map((word) => word.group)).size, 1, "all the words select as one text");
  return new Map(words.map((word) => [Math.min(MOST_ORDER, Math.max(0, word.order)), word]));
}

function pick(stage: Stage, texts: string[]): void {
  const group = hostGroup(live(stage));
  const parts = [...group].filter(([, word]) => texts.includes(word.text)).sort(([a], [b]) => a - b).map(([order, word]) => ({ order, start: 0, end: word.text.length, text: word.text }));
  const lead = group.get(parts[0]?.order);
  assert.ok(lead?.onSelection, `a press finds ${texts[0]}`);
  lead.onSelection({ text: parts.map((part) => part.text).join("\n\n"), parts, x: 0, y: 0, width: 200, height: 80, pressed: false });
}

for (const page of [0, 121, 122, 123, 306, 2700, PAGES - 1]) {
  test(`words on page ${page + 1} of a long PDF can be selected and copied, and lead back to that page`, async () => {
    const stage = await reading(page);
    const words = live(stage);
    assert.ok(words.length >= 5);
    assert.equal(hostGroup(words).size, words.length, "the host keeps every line apart");
    const { heading, text, list, code } = wordsOf(page);
    const wanted = [heading, text, ...list.split("\n").map((line) => line.slice(2)), code];
    pick(stage, wanted);
    assert.equal(stage.doc.readSelection?.text, wanted.join("\n\n"));
    const pageOf = new Map(stage.doc.readLeaves().map((leaf) => [leaf.order, leaf.page]));
    assert.deepEqual(stage.doc.readSelection?.parts.map((part) => pageOf.get(part.order)), wanted.map(() => page));
    assert.equal(await stage.doc.copySelection(false), true);
    assert.ok(stage.calls.includes("copy"));
  });
}

test("nothing lies over the words in Read, even while pages are being measured", async () => {
  const stage = await openStage({ answers: { flow, open: () => ({ docId: "d1", pages: Array.from({ length: PAGES }, () => [612, 792]) }) } });
  stage.doc.goToPage(306);
  await stage.doc.setMode("read");
  await stage.sync();
  assert.ok(stage.doc.readMeasures().length, "pages are still being measured");
  const keys = stage.nodes().map(({ node }) => node.key ?? "");
  const over = keys.lastIndexOf(keys.filter((key) => key.startsWith("read-measure-")).at(-1) ?? "");
  assert.ok(over >= 0 && over < keys.indexOf("read-live"), "the hidden copies are drawn beneath");
  for (const { node, path } of stage.nodes().filter((entry) => entry.node.props.onSelection)) {
    assert.ok([...path, node].every((entry) => !/select-none|pointer-events-none|opacity-0/.test(String(entry.props.class ?? ""))));
    assert.ok(!path.some((entry) => entry.type === "Canvas"));
  }
  assert.ok(!keys.includes("read-picker"));
});

test("reading on for hundreds of pages never runs out of numbers, and keeps a selection until they start again", async () => {
  const stage = await reading(100);
  pick(stage, [wordsOf(100).text]);
  const before = stage.doc.readFirstOrder;
  let moved = 0;
  for (let step = 0; step < 900; step++) {
    const from = stage.doc.readFirstOrder;
    stage.doc.noteReadScroll({ scrollTop: stage.doc.readTop + HIGH, viewportWidth: 1100, viewportHeight: 700 });
    if (stage.doc.readMeasures().length) await measured(stage);
    else if (step % 10 === 0) await stage.sync();
    if (stage.doc.readFirstOrder !== from) moved++;
    if (stage.doc.readFirstOrder === before) assert.ok(stage.doc.readSelection);
    else assert.equal(stage.doc.readSelection, null);
  }
  assert.ok(stage.doc.page > 400, `${stage.doc.page}`);
  assert.ok(moved > 1 && moved < 12, `${moved}`);
  await stage.sync();
  assert.equal(hostGroup(live(stage)).size, live(stage).length);
});

test("every line number the host gets is within its limit and leads back to its own line", () => {
  let from = 0;
  for (const first of [0, 50, 119, 120, 121, 400, 399, 340, 5000, 12, 99_999]) {
    const run = { first, end: first + 3 };
    from = orderPage(from, run);
    assert.equal(orderPage(from, run), from);
    const leaves = leavesOf("T", [0, 1, 2].flatMap((at) => [{ kind: "paragraph", level: 0, page: first + at, text: "x", number: null, rect: null }] as never));
    for (const leaf of leaves.slice(1)) {
      const order = hostOrder(leaf.order, from);
      assert.ok(order > 0 && order <= MOST_ORDER, `${first} ${order}`);
      assert.equal(ownOrder(order, from), leaf.order);
    }
  }
});

const side = (words: string, name: string) => Number(new RegExp(`(?:^| )${name}-\\[(-?[\\d.]+)px\\]`).exec(words)?.[1] ?? Number.NaN);

test("a press in the gap around a line still starts there, and moves no text", async () => {
  const stage = await reading(306);
  const classes = stage.nodes().filter(({ node }) => node.type === "SelectableText").map(({ node }) => String(node.props.class));
  assert.ok(classes.length >= 5);
  for (const words of classes) {
    for (const edge of ["t", "b", "l", "r"]) {
      assert.ok(side(words, `p${edge}`) > 0, words);
      assert.equal(side(words, `p${edge}`), side(words, `-m${edge}`), "what the padding adds the margin takes back");
    }
  }
});

test("the lines share every gap between them, and none lies over the next", () => {
  const block = (kind: string, level = 0) => ({ kind, level, page: 1, text: "x", number: null, rect: null }) as unknown as FlowBlock;
  const kinds = [block("paragraph"), block("heading", 1), block("heading", 3), block("code"), block("quote"), block("list")];
  for (const above of kinds) {
    for (const below of kinds) {
      const inside = (entry: FlowBlock) => (entry.kind === "code" ? CODE_PAD.y : 0);
      assert.equal(readReach(above, 0, 1).bottom + readReach(below, 0, 1).top, READ_GAP + inside(above) + inside(below) + blockLook(below, 1).before);
    }
  }
  assert.equal(readReach(block("list"), 0, 3).bottom + readReach(block("list"), 1, 3).top, LIST_GAP);
  assert.equal(readReach(block("list"), 2, 3).bottom, READ_GAP / 2);
});

test("the selection's box is measured from the words, not from the room around them", async () => {
  const stage = await reading(306);
  const { doc } = stage;
  const at = (x: number, y: number) => {
    doc.setReadSelection({ text: "x", parts: [], x, y, width: 10, height: 10, pressed: true });
    return doc.readSelection;
  };
  const [first] = doc.readLines(doc.readRun.first);
  const top = readReach(first[0], 0, first[1].length).top;
  assert.equal(at(REACH_SIDE, top)?.x, 0);
  assert.equal((at(REACH_SIDE, top + 40)?.y ?? 0) - (at(REACH_SIDE, top)?.y ?? 0), 40);
  const start = at(REACH_SIDE, top)?.y ?? 0;
  assert.ok(start > doc.readRun.y && start < doc.readRun.y + 120, `${start - doc.readRun.y}`);
});
