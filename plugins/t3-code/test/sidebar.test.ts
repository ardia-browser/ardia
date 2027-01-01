import assert from "node:assert/strict";
import { test } from "node:test";

import { Sidebar } from "../src/sidebar.ts";
import type { Port, Saved, Tab, Wanted } from "../src/sidebar.ts";
import { SECTIONS, nextWake, sectionOf, shown, threadOf, verbFor } from "../src/threads.ts";
import type { Section, Thread, Verb } from "../src/threads.ts";

const HOUR = 3600000;
const NOW = Date.parse("2026-12-25T12:00:00Z");
const thread = (change: Partial<Thread> = {}): Thread => ({
  id: "a", title: "A", status: "idle", needs: false, needsAt: 0, question: false, grouped: false, pinned: false,
  settled: false, settledAt: 0, snoozedUntil: 0, snoozedAt: 0, updatedAt: 0, ...change,
});
const tick = () => new Promise((resolve) => setImmediate(resolve));

function ardia(saved: Saved | null = null) {
  const names = new Map<string, string>();
  const parents = new Map<string, string>();
  const loose = new Set<string>();
  const folded = new Set<string>();
  const peeking = new Set<string>();
  let next = 0;
  const world = {
    tabs: [{ id: "page", url: "https://example.com/", title: "", groupId: null, windowId: "w", active: true, order: 0, lastActiveAt: NOW }] as Tab[],
    acts: [] as string[],
    problems: [] as string[],
    timers: [] as Array<() => void>,
    saved,
    cleaned: false,
    refuse: "",
    onAct: (_key: string, _verb: Verb): void => {},
    beforeApply: () => {},
    buttons: [] as string[],
    presses: 0,
  };
  const group = (name: string) => {
    const id = `g${next++}`;
    names.set(id, name);
    return id;
  };
  const place = (ids: string[], groupId: string, before?: string, after?: string) => {
    const moving = ids.map((id) => world.tabs.find((tab) => tab.id === id)!);
    for (const tab of moving) tab.groupId = groupId;
    world.tabs = world.tabs.filter((tab) => !ids.includes(tab.id));
    const at = before ? world.tabs.findIndex((tab) => tab.id === before) : after ? world.tabs.findIndex((tab) => tab.id === after) + 1 : world.tabs.length;
    world.tabs.splice(at, 0, ...moving);
    number();
  };
  const number = () => world.tabs.forEach((tab, at) => (tab.order = at));
  const port: Port = {
    tabs: () => world.tabs.map((tab) => ({ ...tab })),
    window: () => "w",
    hasWindow: () => true,
    restore: async (layout) => {
      assert.ok(layout.groups.every((one) => one.pinned));
      const made = new Map(layout.groups.map((one) => [one.id, group(one.title)]));
      for (const one of layout.groups) if (one.collapsed) folded.add(made.get(one.id)!);
      const tabIds = layout.tabs.map((tab) => {
        const id = `t${next++}`;
        world.tabs.push({ id, url: tab.url, title: tab.customTitle, groupId: made.get(tab.groupId ?? "") ?? null, windowId: "w", active: false, order: 0, lastActiveAt: NOW });
        return id;
      });
      number();
      for (const id of tabIds) sidebar.tabOpened(world.tabs.find((tab) => tab.id === id)!);
      return { tabIds, groupIds: [...made.values()] };
    },
    apply: async (ops) => {
      world.beforeApply();
      await tick();
      for (const op of ops as any[]) {
        if (op.op === "tab.move") {
          const to = world.tabs.find((tab) => tab.id === (op.before ?? op.after))!.groupId!;
          if (folded.has(to)) op.tabs.forEach((id: string) => peeking.add(id));
          place(op.tabs, to, op.before, op.after);
        } else if (op.op === "group.update") {
          if (op.collapsed) folded.add(op.group);
          else folded.delete(op.group);
        }
        else if (op.op === "group.create") {
          const id = group(op.name);
          if (!op.pinned) loose.add(id);
          if (op.collapsed) folded.add(id);
          place(op.tabs, id);
        }
        else if (op.op === "tab.rename") world.tabs.find((tab) => tab.id === op.tab)!.title = op.title;
        else if (op.op === "group.move" && op.parent === null) {
          parents.delete(op.group);
          if (op.pinned) loose.delete(op.group);
        }
        else if (op.op === "group.move") {
          const own = world.tabs.filter((tab) => tab.groupId === op.group);
          world.tabs = world.tabs.filter((tab) => tab.groupId !== op.group);
          world.tabs.splice(world.tabs.findLastIndex((tab) => tab.groupId === op.after) + 1, 0, ...own);
          number();
        }
      }
    },
    folders: async () => [...names].filter(([id]) => world.tabs.some((tab) => tab.groupId === id)).map(([id, title]) => ({ id, title, parentId: parents.get(id) ?? null, pinned: !loose.has(id), collapsed: folded.has(id) })),
    remove: async (ids) => {
      world.tabs = world.tabs.filter((tab) => !ids.includes(tab.id));
      for (const id of ids) sidebar.tabClosed(id);
    },
    buttons: (ids) => (world.buttons = ids),
    press: () => world.presses++,
    activate: async (id) => world.tabs.forEach((tab) => (tab.active = tab.id === id)),
    navigate: async (id, url) => void (world.tabs.find((tab) => tab.id === id)!.url = url),
    act: async (key, verb) => {
      world.acts.push(`${verb} ${key}`);
      if (world.refuse) throw new Error(world.refuse);
      world.onAct(key, verb);
    },
    save: (value) => (world.saved = structuredClone(value)),
    problem: (text) => world.problems.push(text),
    cleaned: () => world.cleaned,
    later: (work) => world.timers.push(work),
  };
  const sidebar = new Sidebar(port, saved);
  sidebar.on = true;
  sidebar.space = "default";
  const settle = async () => {
    for (let at = 0; at < 40; at++) await tick();
  };
  const show = async (sections: Record<string, Section>) => {
    const rows: Wanted[] = Object.entries(sections).map(([key, section]) => ({ key, title: key.toUpperCase(), url: `http://127.0.0.1:1/m/${key}?ardia=1`, section, needs: false }));
    sidebar.want(rows);
    await settle();
  };
  const layout = () => {
    const out: Record<string, string> = {};
    for (const tab of world.tabs) if (tab.groupId) out[names.get(tab.groupId)!] = `${out[names.get(tab.groupId)!] ?? ""}${tab.title}`;
    return out;
  };
  const drag = async (title: string, to: string | null) => {
    const tab = world.tabs.find((one) => one.title === title)!;
    tab.groupId = to === null ? null : [...names].find(([id, name]) => name === to && world.tabs.some((one) => one.groupId === id))![0];
    sidebar.tabMoved(tab);
    await settle();
  };
  const fire = async () => {
    for (const work of world.timers.splice(0)) work();
    await settle();
  };
  const shut = async (...titles: string[]) => {
    for (const title of titles) {
      const tab = world.tabs.find((one) => one.title === title)!;
      world.tabs = world.tabs.filter((one) => one !== tab);
      sidebar.tabClosed(tab.id);
    }
    sidebar.tabMoved(null);
    void sidebar.sync();
    await settle();
    await fire();
  };
  return { world, parents, names, loose, folded, peeking, sidebar, show, layout, drag, fire, shut, settle };
}

test("threads land in T3 Code's own sections", () => {
  assert.equal(sectionOf(thread({ status: "running" }), NOW), "working");
  assert.equal(sectionOf(thread({ status: "running", needs: true }), NOW), "active");
  assert.equal(sectionOf(thread({ status: "running", pinned: true }), NOW), "pinned");
  assert.equal(sectionOf(thread({ status: "running", grouped: true }), NOW), "active");
  assert.equal(sectionOf(thread({ settled: true, pinned: true }), NOW), "settled");
  assert.equal(sectionOf(thread({ snoozedUntil: NOW + HOUR }), NOW), "snoozed");
  assert.equal(sectionOf(thread({ snoozedUntil: NOW - 1 }), NOW), "active");
  assert.equal(sectionOf(thread({ snoozedUntil: NOW + HOUR, needs: true }), NOW), "active");
});

test("drops use T3 Code's own verbs, and nothing can be dropped into Working or Snoozed", () => {
  const verbs = SECTIONS.flatMap((from) => SECTIONS.map((to) => `${from}>${to}:${verbFor(from, to)}`)).filter((row) => !row.endsWith("null"));
  assert.deepEqual(verbs, [
    "pinned>active:unpin", "pinned>settled:settle", "active>pinned:pin", "active>settled:settle", "working>pinned:pin", "working>settled:settle",
    "snoozed>pinned:pin", "snoozed>active:unsnooze", "snoozed>settled:settle", "settled>pinned:pin", "settled>active:unsettle",
  ]);
});

test("archived, deleted, subagent and malformed threads never reach the sidebar", () => {
  const raw = { id: "t-1", title: "Hi\u202e\n there", status: "idle" };
  assert.equal(threadOf(raw)?.title, "Hi there");
  for (const change of [{ archivedAt: "x" }, { deletedAt: "x" }, { lineage: { relationshipToParent: "subagent" } }, { delegatedFrom: {} }, { id: "../x y" }, { id: 4 }]) assert.equal(threadOf({ ...raw, ...change }), null);
});

test("Settled is capped and hidden sections stay out", () => {
  const all = Array.from({ length: 40 }, (_, at) => ({ thread: thread({ id: `s${at}`, settledAt: at }), section: "settled" as Section }));
  const list = shown([...all, { thread: thread(), section: "active" }], []);
  assert.equal(list.length, 26);
  assert.equal(list[1].thread.id, "s39");
  assert.equal(shown(all, ["settled"]).length, 0);
  assert.equal(shown(all, [], 50).length, 40);
  assert.equal(nextWake([thread({ snoozedUntil: NOW + 5 }), thread({ snoozedUntil: NOW + 2 }), thread()], NOW), NOW + 2);
});

test("threads become groups in T3 Code's order and follow live changes", async () => {
  const { show, layout, world } = ardia();
  await show({ a: "settled", b: "working", c: "active" });
  assert.deepEqual(layout(), { Settled: "A", Working: "B", Active: "C" });
  assert.deepEqual([...new Set(world.tabs.filter((tab) => tab.groupId).map((tab) => tab.title))], ["C", "B", "A"]);
  await show({ a: "settled", b: "active", c: "active" });
  assert.deepEqual(layout(), { Active: "BC", Settled: "A" });
  await show({ a: "working", b: "active" });
  assert.deepEqual(layout(), { Active: "B", Working: "A" });
  assert.deepEqual(world.acts, []);
});

test("a drag between groups does T3 Code's action once", async () => {
  const { show, drag, world, layout, fire } = ardia();
  await show({ a: "active", b: "active", c: "settled", d: "pinned" });
  await drag("A", "Settled");
  await drag("B", "Pinned");
  assert.deepEqual(world.acts, ["settle a", "pin b"]);
  await show({ a: "settled", b: "pinned", c: "settled", d: "pinned" });
  await fire();
  assert.deepEqual(layout(), { Settled: "AC", Pinned: "DB" });
  assert.equal(world.acts.length, 2);
});

test("a running thread dragged to Settled goes back to Working when T3 Code keeps it running", async () => {
  const { show, drag, world, layout, fire } = ardia();
  await show({ a: "working", b: "settled", c: "working" });
  await drag("A", "Settled");
  assert.deepEqual(world.acts, ["settle a"]);
  await fire();
  assert.deepEqual(layout(), { Working: "AC", Settled: "B" });
  await drag("A", "Settled");
  await show({ a: "settled", b: "settled", c: "working" });
  await show({ a: "working", b: "settled", c: "working" });
  assert.deepEqual(layout(), { Working: "AC", Settled: "B" });
  assert.equal(world.acts.length, 2);
});

test("a refused action puts the thread back and says why", async () => {
  const { show, drag, world, layout } = ardia();
  await show({ a: "working", b: "settled" });
  world.refuse = "The thread is running.";
  await drag("A", "Settled");
  assert.deepEqual(layout(), { Working: "A", Settled: "B" });
  assert.ok(world.problems.includes("The thread is running."));
});

test("drops that mean nothing in T3 Code slide back without an action", async () => {
  const { show, drag, world, layout } = ardia();
  await show({ a: "active", b: "working", c: "active" });
  await drag("A", "Working");
  await drag("C", null);
  assert.deepEqual(world.acts, []);
  assert.deepEqual(layout(), { Active: "AC", Working: "B" });
});

test("a drag made while the sidebar is syncing still counts", async () => {
  const { show, world, sidebar } = ardia();
  await show({ a: "active", b: "active", c: "settled" });
  world.beforeApply = () => {
    world.beforeApply = () => {};
    const tab = world.tabs.find((one) => one.title === "A")!;
    tab.groupId = world.tabs.find((one) => one.title === "C")!.groupId;
    sidebar.tabMoved(tab);
  };
  await show({ a: "active", b: "working", c: "settled" });
  assert.deepEqual(world.acts, ["settle a"]);
});

test("closing one thread archives it, and reopening the tab brings it back", async () => {
  const { show, shut, world, sidebar } = ardia();
  await show({ a: "active", b: "active", c: "active" });
  const url = world.tabs.find((tab) => tab.title === "A")!.url;
  await shut("A");
  assert.deepEqual(world.acts, ["archive a"]);
  assert.ok(!world.tabs.some((tab) => tab.title === "A"));
  sidebar.tabOpened({ id: "back", url, title: "A", groupId: null, windowId: "w", active: true, order: 9, lastActiveAt: NOW });
  assert.deepEqual(world.acts, ["archive a", "unarchive a"]);
});

test("bulk closes, tab clean-up, sync turned off and its own closes never archive", async () => {
  const bulk = ardia();
  await bulk.show({ a: "active", b: "active", c: "active" });
  await bulk.shut("A", "B");
  assert.deepEqual(bulk.world.acts, []);
  assert.deepEqual(bulk.layout(), { Active: "ABC" });
  bulk.world.cleaned = true;
  await bulk.shut("A");
  bulk.world.cleaned = false;
  bulk.sidebar.closeArchives = false;
  await bulk.shut("B");
  bulk.sidebar.closeArchives = true;
  bulk.sidebar.on = false;
  await bulk.show({});
  await bulk.fire();
  assert.deepEqual(bulk.world.acts, []);
  assert.deepEqual(bulk.layout(), {});
  assert.deepEqual(bulk.world.tabs.map((tab) => tab.id), ["page"]);
});

test("a restart adopts the tabs already there instead of adding copies or acting on them", async () => {
  const first = ardia();
  await first.show({ a: "active", b: "working" });
  const again = ardia(first.world.saved);
  again.world.tabs = structuredClone(first.world.tabs);
  await again.show({ a: "active", b: "active" });
  assert.equal(again.world.tabs.length, 3);
  assert.deepEqual(again.world.acts, []);
  assert.equal(new Set(again.world.tabs.filter((tab) => tab.url.includes("/m/")).map((tab) => tab.groupId)).size, 1);
});

test("following a link to another thread selects that thread's own tab", async () => {
  const { show, world, sidebar } = ardia();
  await show({ a: "active", b: "active" });
  const [a, b] = ["A", "B"].map((title) => world.tabs.find((tab) => tab.title === title)!);
  const home = a.url;
  Object.assign(a, { active: true, url: b.url });
  sidebar.tabMoved(a);
  await tick();
  assert.equal(world.tabs.find((tab) => tab.active)?.id, b.id);
  assert.equal(a.url, home);
});

test("three-step histories of T3 Code changes and drags always end where T3 Code says", async () => {
  const steps: Array<["live" | "drag", Section]> = SECTIONS.flatMap((section) => [["live", section], ["drag", section]] as Array<["live" | "drag", Section]>);
  for (const one of steps) for (const two of steps) for (const three of steps) {
    const run = ardia();
    const anchors: Record<string, Section> = { p: "pinned", q: "active", r: "working", s: "snoozed", t: "settled" };
    let truth: Section = "active";
    const live = () => run.show({ ...anchors, x: truth });
    run.world.onAct = (_, verb) => {
      truth = verb === "pin" ? "pinned" : verb === "settle" ? "settled" : "active";
    };
    await live();
    for (const [kind, section] of [one, two, three]) {
      if (kind === "live") truth = section;
      else {
        const tab = run.world.tabs.find((row) => row.title === "X")!;
        const other = run.world.tabs.find((row) => row.title === "PQRST"[SECTIONS.indexOf(section)])!;
        tab.groupId = other.groupId;
        run.sidebar.tabMoved(tab);
      }
      await live();
    }
    await run.fire();
    const x = run.world.tabs.find((row) => row.title === "X")!;
    const home = run.world.tabs.find((row) => row.title === "PQRST"[SECTIONS.indexOf(truth)])!;
    assert.equal(x.groupId, home.groupId, JSON.stringify([one, two, three, truth]));
  }
});

test("a whole group dragged into another or out of order goes back", async () => {
  const { show, fire, world, parents, names, sidebar } = ardia();
  await show({ a: "active", b: "snoozed", c: "settled" });
  const id = (name: string) => [...names].find(([, one]) => one === name)![0];
  parents.set(id("Snoozed"), id("Settled"));
  world.tabs.reverse().forEach((tab, at) => (tab.order = at));
  sidebar.tabMoved(world.tabs.find((tab) => tab.title === "B")!);
  await fire();
  assert.equal(parents.size, 0);
  assert.deepEqual(world.tabs.filter((tab) => tab.groupId).map((tab) => tab.title), ["A", "B", "C"]);
  assert.deepEqual(world.acts, []);
});

const more = (left: number): Wanted => ({ key: "more", title: `Show more · ${left} left`, url: "http://127.0.0.1:1/__ardia/more", section: "settled", needs: true, action: true });
const settledRows = (count: number): Wanted[] => Array.from({ length: count }, (_, at) => ({ key: `s${at}`, title: `S${at}`, url: `http://127.0.0.1:1/m/s${at}?ardia=1`, section: "settled" as Section, needs: false }));

test("Show more stays the last row of Settled while 25 more slide in above it, in order", async () => {
  const { sidebar, settle, world, names } = ardia();
  for (const count of [25, 50, 75]) {
    sidebar.want([...settledRows(count), more(100 - count)]);
    await settle();
    const inside = world.tabs.filter((tab) => names.get(tab.groupId ?? "") === "Settled");
    assert.deepEqual(inside.map((tab) => tab.title), [...settledRows(count).map((row) => row.title), `Show more · ${100 - count} left`]);
    assert.deepEqual(world.buttons, [inside.at(-1)!.id]);
    assert.equal(new Set(inside.map((tab) => tab.groupId)).size, 1);
  }
  sidebar.want(settledRows(100));
  await settle();
  assert.equal(world.tabs.filter((tab) => tab.groupId).length, 100);
  assert.deepEqual([world.buttons, world.acts], [[], []]);
});

test("choosing the Show more tab loads once and goes back, and it can't be archived or settled", async () => {
  const { sidebar, settle, world, drag, shut } = ardia();
  sidebar.want([...settledRows(2), { ...settledRows(1)[0], key: "a", title: "A", url: "http://127.0.0.1:1/m/a", section: "active" }, more(9)]);
  await settle();
  const row = () => world.tabs.find((tab) => tab.title.startsWith("Show more"))!;
  world.tabs.forEach((tab) => (tab.active = tab === row()));
  sidebar.tabMoved(row());
  sidebar.tabMoved(row());
  await settle();
  assert.deepEqual([world.presses, world.tabs.find((tab) => tab.active)?.id], [1, "page"]);
  await drag(row().title, "Active");
  await shut(row().title);
  await settle();
  assert.ok(row());
  assert.deepEqual(world.acts, []);
});

test("folders live in the pinned section, and ones from before or dragged out move back", async () => {
  const { show, fire, loose, names, world, sidebar } = ardia();
  await show({ a: "active", b: "settled" });
  assert.equal(loose.size, 0);
  for (const id of names.keys()) loose.add(id);
  sidebar.tabMoved(world.tabs.find((tab) => tab.title === "A")!);
  await fire();
  assert.equal(loose.size, 0);
  assert.deepEqual(world.acts, []);
});

test("a folder keeps its open or closed state when it empties and comes back", async () => {
  const { show, folded, names, world } = ardia();
  await show({ a: "active", b: "settled" });
  const id = (name: string) => world.tabs.map((tab) => tab.groupId).find((one) => names.get(one ?? "") === name)!;
  assert.deepEqual([folded.has(id("Settled")), folded.has(id("Active"))], [true, false]);
  folded.delete(id("Settled"));
  folded.add(id("Active"));
  await show({ a: "active", b: "settled", c: "pinned" });
  await show({ c: "pinned" });
  await show({ a: "active", b: "settled", c: "pinned" });
  assert.deepEqual([folded.has(id("Settled")), folded.has(id("Active"))], [false, true]);
});

test("rows that join a closed folder stay hidden and leave it closed", async () => {
  const { sidebar, settle, folded, peeking, names, world } = ardia();
  sidebar.want([...settledRows(25), more(50)]);
  await settle();
  sidebar.want([...settledRows(50), more(25)]);
  await settle();
  assert.equal(peeking.size, 0);
  assert.equal(world.tabs.filter((tab) => names.get(tab.groupId ?? "") === "Settled").length, 51);
  assert.ok(folded.has(world.tabs.at(-1)!.groupId!));
});

test("a second copy of a thread inside the folders goes away without archiving, and one opened by hand stays", async () => {
  const { show, world } = ardia();
  await show({ a: "active", b: "active" });
  const a = world.tabs.find((tab) => tab.title === "A")!;
  world.tabs.push({ ...a, id: "copy" }, { ...a, id: "mine", groupId: null }, { ...a, id: "other", windowId: "w2" });
  await show({ a: "active", b: "active" });
  assert.deepEqual(world.tabs.filter((tab) => tab.url === a.url).map((tab) => tab.id), [a.id, "mine", "other"]);
  assert.deepEqual(world.acts, []);
});
