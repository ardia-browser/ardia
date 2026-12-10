import type { HistoryFeed } from "./historyFeed.ts";
import { historyWords, type HistoryEntry } from "./historyTimeline.ts";

const FIRST_ROWS = 120;

const MORE_ROWS = 400;

type HistorySource = {
  feed: HistoryFeed;
  deleteEntry(entry: HistoryEntry): void;
};

type HistoryView = HistorySource & { query: string; entries: readonly HistoryEntry[] };

type HistoryFailure = { kind: "load"; query: string } | { kind: "page"; target: number };

type PublishedHistory = {
  history: readonly HistoryEntry[];
  historyLoaded: true;
  historyQuery: string;
  historyComplete: boolean;
  historyFailed: boolean;
};

type HistoryLoaderSource = {
  open(words: readonly string[]): HistorySource;
  publish(state: Partial<PublishedHistory>): void;
  onFailure(): () => void;
};

export function createHistoryLoader(source: HistoryLoaderSource) {
  let shown: HistoryView | null = null;
  let pending: { query: string } | null = null;
  let paging: HistoryFeed | null = null;
  let failure: HistoryFailure | null = null;
  let generation = 0;

  const publish = (view: HistoryView) => {
    view.entries = view.feed.entries();
    source.publish({
      history: view.entries,
      historyLoaded: true,
      historyQuery: view.query,
      historyComplete: view.feed.exhausted(),
      historyFailed: failure !== null,
    });
  };

  const fail = (operation: HistoryFailure, onFailure: () => void) => {
    failure = operation;
    source.publish({ historyFailed: true });
    onFailure();
  };

  const currentQuery = () => pending?.query ?? (failure?.kind === "load" ? failure.query : shown?.query) ?? "";

  const load = async (query = currentQuery()) => {
    const request = { query };
    generation += 1;
    pending = request;
    const current = () => pending === request;
    const words = historyWords(query);
    const onFailure = source.onFailure();
    try {
      const next: HistoryView = { ...source.open(words), query, entries: [] };
      const keep = shown?.query === query ? shown.entries.length : 0;
      await next.feed.fill(words.length ? Infinity : Math.max(FIRST_ROWS, keep), current);
      if (!current()) return;
      shown = next;
      failure = null;
      publish(next);
    } catch {
      if (current()) fail({ kind: "load", query }, onFailure);
    } finally {
      if (current()) pending = null;
    }
  };

  const page = async (view: HistoryView, target: number) => {
    if (pending || paging === view.feed || view.feed.exhausted()) return;
    const started = generation;
    const current = () => shown === view && generation === started;
    const onFailure = source.onFailure();
    paging = view.feed;
    try {
      await view.feed.fill(target, current);
      if (!current()) return;
      failure = null;
      publish(view);
    } catch {
      if (current()) fail({ kind: "page", target }, onFailure);
    } finally {
      if (paging === view.feed) paging = null;
    }
  };

  return {
    load,
    invalidate() {
      const query = currentQuery();
      generation += 1;
      shown = null;
      pending = null;
      paging = null;
      failure = null;
      return query;
    },
    more() {
      if (shown && !failure) return page(shown, shown.feed.entries().length + MORE_ROWS);
    },
    retry() {
      if (!failure || pending) return;
      if (failure.kind === "load") return load(failure.query);
      if (shown) return page(shown, failure.target);
    },
    remove(entries: readonly HistoryEntry[]) {
      const view = shown;
      if (!view || !entries.length) return;
      const removed = new Set<string>();
      let loading: Promise<void>;
      try {
        for (const entry of entries) {
          view.deleteEntry(entry);
          removed.add(entry.url);
        }
      } finally {
        const query = currentQuery();
        view.entries = view.entries.filter((entry) => !removed.has(entry.url));
        failure = null;
        loading = load(query);
        source.publish({ history: view.entries, historyFailed: failure !== null });
      }
      return loading;
    },
  };
}
