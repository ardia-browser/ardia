import assert from "node:assert/strict";
import test from "node:test";
import { nodeDatabase } from "../../../test/nodeDatabase.ts";
import { insertVisit, type Visit } from "../store/browserDatabase.ts";
import { migrate } from "../store/schema.ts";
import { createHistoryLog } from "../history/historyLog.ts";
import { createHistoryFeed, type HistoryFeedSource } from "./historyFeed.ts";
import { hidingEntry, historyWords, matchesWords, SAME_VISIT_TOLERANCE_MS, type HiddenHistory, type HistoryEntry, type HistoryVisitInput } from "./historyTimeline.ts";

const at = (daysAgo: number, hour = 10) => new Date(2026, 10, 16 - daysAgo, hour, 0).getTime();

function oracle(local: readonly HistoryVisitInput[], synced: readonly HistoryVisitInput[], hidden: HiddenHistory): HistoryEntry[] {
  const shows = (visit: HistoryVisitInput) => hidden[visit.url] === undefined || visit.visitedAt > hidden[visit.url]! + SAME_VISIT_TOLERANCE_MS;
  const byUrl = new Map<string, HistoryEntry>();
  for (const visit of local) {
    if (!shows(visit)) continue;
    const existing = byUrl.get(visit.url);
    if (existing) {
      if (!existing.title && visit.title) existing.title = visit.title;
      continue;
    }
    byUrl.set(visit.url, { url: visit.url, title: visit.title, visitedAt: visit.visitedAt, source: "thisDevice" });
  }
  for (const visit of synced) {
    if (!shows(visit)) continue;
    const existing = byUrl.get(visit.url);
    if (!existing) byUrl.set(visit.url, { url: visit.url, title: visit.title, visitedAt: visit.visitedAt, source: "otherDevice" });
    else if (visit.visitedAt <= existing.visitedAt + SAME_VISIT_TOLERANCE_MS) existing.title ||= visit.title;
    else byUrl.set(visit.url, { url: visit.url, title: visit.title || existing.title, visitedAt: visit.visitedAt, source: "otherDevice" });
  }
  return [...byUrl.values()].sort((a, b) => (a.visitedAt === b.visitedAt ? (a.url < b.url ? -1 : a.url > b.url ? 1 : 0) : b.visitedAt - a.visitedAt));
}

function world(visits: readonly Omit<Visit, "id" | "transition">[]) {
  const db = nodeDatabase();
  migrate(db);
  visits.forEach((visit, index) => insertVisit(db, { ...visit, id: index + 1, transition: "link" }));
  const log = createHistoryLog(db);
  let reads = 0;
  const feed = (synced: readonly HistoryVisitInput[] = [], hidden: HiddenHistory = {}, options: { page?: number; words?: string[]; belongs?: HistoryFeedSource["belongs"] } = {}) =>
    createHistoryFeed(
      {
        read: (before, limit) => {
          reads += 1;
          return log.readBefore(before, limit, options.words ?? []);
        },
        synced,
        hidden,
        belongs: options.belongs ?? (() => true),
      },
      options.page,
    );
  const newestFirst = () => [...visits].sort((a, b) => b.visitedAt - a.visitedAt || visits.indexOf(b) - visits.indexOf(a));
  return { feed, newestFirst, reads: () => reads, log };
}

const visit = (url: string, title: string, visitedAt: number, profileSyncId: string | null = null) => ({ url, title, visitedAt, profileSyncId });

test("history merges this phone's and the Mac's visits by address, the newest wins, and the same visit within 2 s stays this phone's", async () => {
  const { feed } = world([visit("https://a.example/", "A", at(0, 8)), visit("https://a.example/", "", at(0, 9)), visit("https://b.example/", "B", at(0, 11))]);
  const entries = await feed(
    [
      { url: "https://b.example/", title: "B Mac", visitedAt: at(0, 11) + 1500 },
      { url: "https://c.example/", title: "C", visitedAt: at(1) },
      { url: "https://a.example/", title: "A Mac", visitedAt: at(0, 12) },
    ],
    {},
    { page: 1 },
  ).fill(Infinity);
  assert.deepEqual(
    entries.map((entry) => [entry.url, entry.title, entry.source]),
    [
      ["https://a.example/", "A Mac", "otherDevice"],
      ["https://b.example/", "B", "thisDevice"],
      ["https://c.example/", "C", "otherDevice"],
    ],
  );
});

test("a hidden address stays hidden until a newer visit", async () => {
  const seen = { url: "https://a.example/", title: "A", visitedAt: at(0, 9) };
  const hidden = hidingEntry({ ...seen, source: "otherDevice" }, {});
  const { feed } = world([visit(seen.url, "A", at(0, 9)), visit(seen.url, "A", at(1))]);
  assert.deepEqual(await feed([seen], hidden).fill(Infinity), []);
  assert.equal((await feed([{ ...seen, visitedAt: at(0, 10) }], hidden).fill(Infinity)).length, 1);
});

function seeded(seed: number) {
  let state = seed >>> 0;
  return (n: number) => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state % n;
  };
}

test("read page by page, the history is a growing prefix of the whole merged history and ends equal to it, at any page size", async () => {
  for (let seed = 1; seed <= 40; seed++) {
    const random = seeded(seed);
    const base = at(5);
    const urls = Array.from({ length: 12 }, (_, index) => `https://site${index}.example/`);
    const spaces = [null, "work", "home"];
    const local = Array.from({ length: 60 }, () => visit(urls[random(urls.length)]!, random(3) ? `T${random(5)}` : "", base + random(40) * 1000, spaces[random(3)]!));
    const synced = urls.filter(() => random(2)).map((url) => ({ url, title: random(3) ? `M${random(5)}` : "", visitedAt: base + random(44) * 1000 }));
    const hidden: Record<string, number> = random(2) ? { [urls[random(urls.length)]!]: base + random(40) * 1000 } : {};
    const belongs = (profileSyncId: string | null) => profileSyncId !== "home";
    const { feed, newestFirst } = world(local);
    const expected = oracle(newestFirst().filter((v) => belongs(v.profileSyncId)), synced, hidden);
    const shape = (entries: readonly HistoryEntry[]) => entries.map((entry) => `${entry.url} ${entry.visitedAt} ${entry.source}`);
    for (const page of [1, 3, 7, 500]) {
      const paged = feed(synced, hidden, { page, belongs });
      for (let want = 1; !paged.exhausted(); want += 2) {
        const partial = await paged.fill(want);
        assert.deepEqual(shape(partial), shape(expected).slice(0, partial.length), `seed ${seed} page ${page} want ${want}`);
      }
      assert.deepEqual(await paged.fill(Infinity), expected, `seed ${seed} page ${page}`);
    }
  }
});

test("opening history reads only the newest page, not every visit", async () => {
  const many = Array.from({ length: 5000 }, (_, index) => visit(`https://p${index}.example/`, `Page ${index}`, at(0) - index * 1000));
  const { feed, reads } = world(many);
  const shown = await feed([], {}, { page: 200 }).fill(120);
  assert.ok(shown.length >= 120);
  assert.equal(shown[0]!.url, "https://p0.example/");
  assert.equal(reads(), 1);
});

test("search finds visits with every word in the title or address, in SQLite and in the Mac's history alike", async () => {
  const { feed } = world([visit("https://news.example/today", "Morning News", at(0)), visit("https://docs.example/", "Docs", at(3)), visit("https://morning.example/", "Coffee", at(4)), visit("https://50%.example/", "Half_off", at(5))]);
  const words = historyWords("NEWS  morning");
  const synced = [{ url: "https://mac.example/", title: "Morning news on the Mac", visitedAt: at(1) }, { url: "https://other.example/", title: "Morning", visitedAt: at(2) }];
  const found = await feed(synced.filter((item) => matchesWords(item, words)), {}, { words }).fill(Infinity);
  assert.deepEqual(found.map((entry) => entry.url), ["https://news.example/today", "https://mac.example/"]);
  assert.deepEqual((await feed([], {}, { words: historyWords("50%") }).fill(Infinity)).map((entry) => entry.url), ["https://50%.example/"]);
  assert.deepEqual((await feed([], {}, { words: historyWords("h_lf") }).fill(Infinity)).map((entry) => entry.url), []);
});

test("a deleted address leaves the list and never comes back from older pages, and the spaces it was visited in are returned to delete", async () => {
  const { feed } = world([visit("https://a.example/", "A", at(3), "home"), visit("https://b.example/", "B", at(1)), visit("https://a.example/", "A", at(0), "work")]);
  const paged = feed([], {}, { page: 1 });
  await paged.fill(1);
  assert.deepEqual([...paged.remove("https://a.example/")], ["work"]);
  assert.deepEqual((await paged.fill(Infinity)).map((entry) => entry.url), ["https://b.example/"]);
});
