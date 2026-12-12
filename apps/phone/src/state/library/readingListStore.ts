import { useEffect } from "react";
import { create } from "zustand";
import { clampText, LONGEST_TITLE } from "../../lib/inputLimits";
import { sync, type SyncedView } from "../../platform/sync";
import { settled } from "../pages/store";
import { adoptUnassignedReadingList, deleteReadingListRow, readReadingListRows, upsertReadingListRow, type ReadingListRow } from "../store/browserDatabase";
import { browserDatabase } from "../store/database";
import { shownSpace, syncData, useSync } from "../sync/store";
import { liveTab } from "../tabs/tabIndex";
import { isSyncableUrl } from "../tabs/tabModels";
import { useTabs } from "../tabs/store";
import { countUsage } from "../telemetry/telemetry";
import { MAX_READING_LIST_URL_CHARS, reconcileReadingList, visibleReadingList, type ReadingListItem } from "./readingList";
import { openFromLibrary } from "./store";

type ReadingListState = {
  items: readonly ReadingListItem[];
  scope: string;
  loaded: boolean;
};

export const useReadingList = create<ReadingListState>()(() => ({ items: [], scope: "", loaded: false }));

const inFlightCount = new Map<string, number>();
const opTail = new Map<string, Promise<void>>();
const awaitingView = new Map<string, SyncedView>();
const settledOps = new Set<string>();

const opKey = (scope: string, url: string) => `${scope}\0${url}`;

function inFlightUrlsFor(scope: string, currentView: SyncedView): Set<string> {
  const prefix = `${scope}\0`;
  const urls = new Set<string>();
  for (const [key, count] of inFlightCount) {
    if (count > 0 && key.startsWith(prefix)) urls.add(key.slice(prefix.length));
  }
  for (const [key, beforeView] of awaitingView) {
    if (beforeView === currentView) {
      if (key.startsWith(prefix)) urls.add(key.slice(prefix.length));
    } else {
      awaitingView.delete(key);
    }
  }
  return urls;
}

function settledUrlsFor(scope: string): Set<string> {
  const prefix = `${scope}\0`;
  const urls = new Set<string>();
  for (const key of settledOps) {
    if (key.startsWith(prefix)) urls.add(key.slice(prefix.length));
  }
  return urls;
}

function clearSettledFor(scope: string, urls: ReadonlySet<string>) {
  for (const url of urls) settledOps.delete(opKey(scope, url));
}

function enqueueSyncOp(
  scope: string,
  url: string,
  work: () => Promise<boolean>,
  matchesView: () => boolean,
) {
  const key = opKey(scope, url);
  awaitingView.delete(key);
  settledOps.delete(key);
  inFlightCount.set(key, (inFlightCount.get(key) ?? 0) + 1);
  const previous = opTail.get(key) ?? Promise.resolve();
  const next = previous
    .catch(() => undefined)
    .then(async () => {
      const beforeView = syncData().view;
      let succeeded = false;
      try {
        succeeded = await work();
      } finally {
        const left = (inFlightCount.get(key) ?? 1) - 1;
        if (left <= 0) inFlightCount.delete(key);
        else inFlightCount.set(key, left);
        if (opTail.get(key) === next) opTail.delete(key);
      }
      if (inFlightCount.has(key) || !succeeded) return;
      settledOps.add(key);
      if (syncData().view !== beforeView || matchesView()) {
        reconcileActiveProfile();
      } else {
        awaitingView.set(key, beforeView);
      }
    });
  opTail.set(key, next);
}

function currentScope(): string {
  const state = syncData();
  if (!state.status.isEnabled) return "";
  return shownSpace(state)?.syncId ?? "";
}

function readScope(scope: string): ReadingListRow[] {
  try {
    return readReadingListRows(browserDatabase(), scope);
  } catch {
    return [];
  }
}

function publishScope(scope: string) {
  const rows = readScope(scope);
  useReadingList.setState({ items: visibleReadingList(rows), scope, loaded: true });
}

export function loadReadingList() {
  reconcileActiveProfile();
}

function ensureLoaded() {
  const scope = currentScope();
  const state = useReadingList.getState();
  if (!state.loaded || state.scope !== scope) publishScope(scope);
}

function pushRowToSync(scope: string, row: ReadingListRow) {
  const url = row.url;
  const clampedTitle = clampText(row.title, LONGEST_TITLE);
  enqueueSyncOp(
    scope,
    url,
    () => settled(
      () => sync.saveReadingListItem({ url, title: clampedTitle, addedAt: row.addedAt, readAt: row.readAt, profileSyncId: scope, fromPrivateTab: false }),
      false,
    ),
    () => {
      const profile = shownSpace(syncData());
      if (profile?.syncId !== scope || !profile.readingList) return false;
      return profile.readingList.some(
        (entry) => entry.url === url && clampText(entry.title, LONGEST_TITLE) === clampedTitle && entry.addedAt === row.addedAt && entry.readAt === row.readAt,
      );
    },
  );
}

function removeRowFromSync(scope: string, url: string) {
  enqueueSyncOp(
    scope,
    url,
    () => settled(() => sync.removeReadingListItem({ url, profileSyncId: scope }), false),
    () => {
      const profile = shownSpace(syncData());
      if (profile?.syncId !== scope || !profile.readingList) return false;
      return !profile.readingList.some((entry) => entry.url === url);
    },
  );
}

export function reconcileActiveProfile() {
  const state = syncData();
  const profile = shownSpace(state);
  if (!state.status.isEnabled || !profile) {
    publishScope("");
    return;
  }
  const scope = profile.syncId;
  try {
    if (profile.isDefault) adoptUnassignedReadingList(browserDatabase(), scope);
  } catch {}
  if (!state.loaded || profile.readingList === undefined) {
    publishScope(scope);
    return;
  }
  const localRows = readScope(scope);
  const busy = inFlightUrlsFor(scope, state.view);
  const settledSet = settledUrlsFor(scope);
  const plan = reconcileReadingList(localRows, profile.readingList, scope, busy, settledSet);
  const consumed = new Set<string>();
  for (const url of settledSet) {
    if (!busy.has(url)) consumed.add(url);
  }
  try {
    const db = browserDatabase();
    for (const row of plan.upsert) upsertReadingListRow(db, row);
    for (const url of plan.remove) deleteReadingListRow(db, scope, url);
    clearSettledFor(scope, consumed);
    for (const row of plan.push) {
      const pending: ReadingListRow = { ...row, syncState: "pendingSave" };
      upsertReadingListRow(db, pending);
      pushRowToSync(scope, pending);
    }
    for (const url of plan.pushDelete) removeRowFromSync(scope, url);
  } catch {}
  publishScope(scope);
}

useSync.subscribe((state, previous) => {
  const profile = shownSpace(state);
  const before = shownSpace(previous);
  if (
    state.status.isEnabled !== previous.status.isEnabled ||
    state.loaded !== previous.loaded ||
    profile?.syncId !== before?.syncId ||
    profile?.readingList !== before?.readingList
  ) {
    reconcileActiveProfile();
  }
});

export function useReadingListItems(): readonly ReadingListItem[] {
  const items = useReadingList((s) => s.items);
  const loaded = useReadingList((s) => s.loaded);
  useEffect(() => {
    if (!loaded) loadReadingList();
  }, [loaded]);
  return items;
}

export function useIsInReadingList(tabId: string): boolean {
  const url = useTabs((s) => liveTab(s, tabId)?.url ?? null);
  const items = useReadingListItems();
  return url !== null && items.some((item) => item.url === url);
}

const isReadingListUrl = (url: string) => isSyncableUrl(url) && url.trim() === url && [...url].length <= MAX_READING_LIST_URL_CHARS;

export function isUrlInReadingList(url: string): boolean {
  if (!isReadingListUrl(url)) return false;
  ensureLoaded();
  return useReadingList.getState().items.some((item) => item.url === url);
}

export function addToReadingList(url: string, title: string, isPrivate: boolean): "added" | "alreadySaved" | "invalid" {
  if (isPrivate || !isReadingListUrl(url)) return "invalid";
  ensureLoaded();
  const scope = currentScope();
  const existing = readScope(scope).find((row) => row.url === url && row.syncState !== "pendingDelete");
  if (existing) return "alreadySaved";
  const synced = syncData().status.isEnabled && scope !== "";
  const row: ReadingListRow = {
    url,
    profileScope: scope,
    title: title.trim() || url,
    addedAt: Date.now(),
    readAt: null,
    syncState: synced ? "pendingSave" : "local",
  };
  try {
    upsertReadingListRow(browserDatabase(), row);
  } catch {
    return "invalid";
  }
  publishScope(scope);
  if (synced) pushRowToSync(scope, row);
  if (!useTabs.getState().incognito) countUsage("reading_list_added");
  return "added";
}

export function removeFromReadingList(url: string): boolean {
  if (!isReadingListUrl(url)) return false;
  ensureLoaded();
  const scope = currentScope();
  const existing = readScope(scope).find((row) => row.url === url && row.syncState !== "pendingDelete");
  if (!existing) return false;
  const synced = syncData().status.isEnabled && scope !== "" && existing.syncState !== "local";
  try {
    if (synced) {
      upsertReadingListRow(browserDatabase(), { ...existing, syncState: "pendingDelete" });
    } else {
      deleteReadingListRow(browserDatabase(), scope, url);
    }
  } catch {
    return false;
  }
  publishScope(scope);
  if (synced) removeRowFromSync(scope, url);
  if (!useTabs.getState().incognito) countUsage("reading_list_removed");
  return true;
}

export function setReadingListRead(url: string, read: boolean) {
  if (useTabs.getState().incognito || !isReadingListUrl(url)) return;
  ensureLoaded();
  const scope = currentScope();
  const existing = readScope(scope).find((row) => row.url === url && row.syncState !== "pendingDelete");
  if (!existing) return;
  const nextReadAt = read ? (existing.readAt ?? Date.now()) : null;
  if (existing.readAt === nextReadAt) return;
  const synced = syncData().status.isEnabled && scope !== "";
  const updated: ReadingListRow = {
    ...existing,
    readAt: nextReadAt,
    syncState: synced ? "pendingSave" : "local",
  };
  try {
    upsertReadingListRow(browserDatabase(), updated);
  } catch {
    return;
  }
  publishScope(scope);
  if (synced) pushRowToSync(scope, updated);
}

export const markReadingListRead = (url: string) => setReadingListRead(url, true);

export const toggleReadingListRead = (item: Pick<ReadingListItem, "url" | "readAt">) => setReadingListRead(item.url, item.readAt === null);

export function openReadingListItem(url: string, title: string) {
  if (!useTabs.getState().incognito) {
    countUsage("reading_list_opened");
    markReadingListRead(url);
  }
  openFromLibrary(url, title);
}
