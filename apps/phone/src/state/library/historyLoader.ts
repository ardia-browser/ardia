import type { HistoryFeed } from "./historyFeed.ts";
import { historyWords, matchesWords, type HistoryEntry } from "./historyTimeline.ts";

const FIRST_ROWS = 120;

const MORE_ROWS = 400;

type HistorySource = {
  feed: HistoryFeed;
  deleteEntry(entry: HistoryEntry): void;
};

type PublishedHistory = {
  history: readonly HistoryEntry[];
  historyLoaded: true;
  historyQuery: string;
  historyComplete: boolean;
  historyFailed: false;
};

type HistoryLoaderSource = {
  open(): HistorySource;
  publish(state: PublishedHistory | { historyFailed: true }): void;
  onFailure(): () => void;
};

export function createHistoryLoader(source: HistoryLoaderSource) {
  let shown: (HistorySource & { query: string; words: string[] }) | null = null;
  let pending: { query: string } | null = null;
  let paging: HistoryFeed | null = null;

  const publish = (view: NonNullable<typeof shown>) => {
    const entries = view.feed.entries();
    source.publish({
      history: view.words.length ? entries.filter((entry) => matchesWords(entry, view.words)) : entries,
      historyLoaded: true,
      historyQuery: view.query,
      historyComplete: view.feed.exhausted(),
      historyFailed: false,
    });
  };

  const load = async (query = pending?.query ?? shown?.query ?? "") => {
    const request = { query };
    pending = request;
    const current = () => pending === request;
    const words = historyWords(query);
    const onFailure = source.onFailure();
    try {
      const next = { ...source.open(), query, words };
      const keep = shown?.query === query ? shown.feed.entries().length : 0;
      await next.feed.fill(words.length ? Infinity : Math.max(FIRST_ROWS, keep), current);
      if (!current()) return;
      shown = next;
      publish(next);
    } catch {
      if (!current()) return;
      onFailure();
      source.publish({ historyFailed: true });
    } finally {
      if (current()) pending = null;
    }
  };

  const more = async () => {
    const view = shown;
    if (!view || pending || paging === view.feed || view.feed.exhausted()) return;
    const current = () => shown === view && pending === null;
    const onFailure = source.onFailure();
    paging = view.feed;
    try {
      await view.feed.fill(view.feed.entries().length + MORE_ROWS, current);
      if (current()) publish(view);
    } catch {
      if (current()) onFailure();
    } finally {
      if (paging === view.feed) paging = null;
    }
  };

  return {
    load,
    more,
    remove(entry: HistoryEntry) {
      if (!shown) return;
      shown.deleteEntry(entry);
      shown.feed.remove(entry.url);
      const query = pending?.query;
      if (query !== undefined) void load(query);
      publish(shown);
    },
  };
}
