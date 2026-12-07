import { create } from "zustand";
import { downloads } from "../../platform/downloads";
import { openTab } from "../browse/store";
import { history } from "../history/store";
import { settled } from "../pages/store";
import { dismissSearch } from "../search/store";
import { openRemote } from "../sync/actions";
import { readPreferences, writePreference } from "../store/browserDatabase";
import { browserDatabase } from "../store/database";
import { selectedProfile, syncData } from "../sync/store";
import { belongsToSpace } from "../tabs/spaces";
import { openNewTab, useTabs } from "../tabs/store";
import { countUsage } from "../telemetry/telemetry";
import { markFailuresSeen } from "../downloads/outcomes";
import { forgettingHidden, hidingEntry, historyWords, keepingHidden, matchesWords, type HiddenHistory, type HistoryEntry, type HistoryVisitInput } from "./historyTimeline";
import { createHistoryFeed, type HistoryFeed } from "./historyFeed";
import { destinationWords } from "../../lib/sharedWords";

export type DownloadedFile = Awaited<ReturnType<typeof downloads.files>>[number];

export type LibrarySection = "history" | "bookmarks" | "downloads";

export const LIBRARY_SECTIONS: readonly LibrarySection[] = ["history", "bookmarks", "downloads"];

export const LIBRARY_NAMES: Record<LibrarySection, string> = { history: destinationWords.history, bookmarks: destinationWords.bookmarks, downloads: destinationWords.downloads };

export const LIBRARY_SYMBOLS: Record<LibrarySection, string> = { history: "clock", bookmarks: "book", downloads: "arrow.down.circle" };

export const LIBRARY_SEARCH_PROMPTS: Record<LibrarySection, string | null> = { history: "Search History", bookmarks: "Search Bookmarks", downloads: null };
export const LIBRARY_CLEAR_DATA = "clearData";

export const HIDDEN_HISTORY_KEY = "library.hiddenHistory";

export const HISTORY_FIRST_ROWS = 120;

export const HISTORY_MORE_ROWS = 400;

type LibraryState = {
  open: boolean;
  section: LibrarySection;
  alone: boolean;
  path: string[];
  history: readonly HistoryEntry[];
  historyLoaded: boolean;
  historyQuery: string;
  historyComplete: boolean;
  files: DownloadedFile[];
  filesLoaded: boolean;
};

export const useLibrary = create<LibraryState>()(() => ({ open: false, section: "history", alone: false, path: [], history: [], historyLoaded: false, historyQuery: "", historyComplete: false, files: [], filesLoaded: false }));

export function openLibrary(section: LibrarySection, { alone = false }: { alone?: boolean } = {}) {
  useLibrary.setState({ open: true, section, alone, path: [] });
  if (section === "downloads") markFailuresSeen();
  if (!useTabs.getState().incognito) countUsage("library_opened");
}

const DECK_MENU_COUNTS = { history: "deck_menu_history_opened", bookmarks: "deck_menu_bookmarks_opened", downloads: "deck_menu_downloads_opened" } as const;

export function openLibraryFromDeck(section: keyof typeof DECK_MENU_COUNTS) {
  if (!useTabs.getState().incognito) countUsage(DECK_MENU_COUNTS[section]);
  openLibrary(section);
}

export const closeLibrary = () => useLibrary.setState({ open: false });

export function libraryBack(): boolean {
  const { open, path } = useLibrary.getState();
  if (!open) return false;
  if (path.length) popLibraryPage();
  else closeLibrary();
  return true;
}

export function openFromLibrary(url: string, title: string) {
  const incognito = useTabs.getState().incognito;
  closeLibrary();
  dismissSearch();
  if (!incognito) openRemote(url, title, null);
  else if (/^https?:\/\//i.test(url)) openTab(openNewTab({ url, title, origin: "link", isPrivate: true }).id);
}

export function showLibrarySection(section: LibrarySection) {
  const { section: shown, alone } = useLibrary.getState();
  if (shown === section || alone) return;
  useLibrary.setState({ section, path: [] });
  if (section === "downloads") markFailuresSeen();
}

export const pushLibraryPage = (page: string) => useLibrary.setState((state) => ({ path: [...state.path, page] }));

export const followLibraryPath = (path: string[]) => useLibrary.setState({ path });

export const popLibraryPage = () => useLibrary.setState((state) => ({ path: state.path.slice(0, -1) }));

export function reloadLibrary() {
  const section = useLibrary.getState().section;
  if (section === "history") loadHistory();
  if (section === "downloads") void loadDownloads();
}

type StoredHidden = Record<string, Record<string, number>>;

function storedHidden(): StoredHidden {
  const raw = readPreferences(browserDatabase())[HIDDEN_HISTORY_KEY];
  if (!raw) return {};
  try {
    const parsed: unknown = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as StoredHidden) : {};
  } catch {
    return {};
  }
}

function writeHidden(spaces: StoredHidden) {
  const kept = Object.fromEntries(Object.entries(spaces).filter(([, hidden]) => Object.keys(hidden).length > 0));
  writePreference(browserDatabase(), HIDDEN_HISTORY_KEY, Object.keys(kept).length ? JSON.stringify(kept) : null);
}

const loadHidden = (space: string | null): HiddenHistory => (space ? (storedHidden()[space] ?? {}) : {});

function saveHidden(hidden: HiddenHistory, space: string | null) {
  if (!space) return;
  writeHidden({ ...storedHidden(), [space]: { ...hidden } });
}

export function forgetHiddenHistory(since: number | null) {
  const spaces = storedHidden();
  writeHidden(Object.fromEntries(Object.entries(spaces).map(([space, hidden]) => [space, forgettingHidden(hidden, since)])));
  if (useLibrary.getState().open) reloadLibrary();
}

const syncedSpace = () => (syncData().status.isEnabled ? selectedProfile() : null);

const syncedVisits = (): HistoryVisitInput[] => (syncedSpace()?.history ?? []).map((item) => ({ url: item.url, title: item.title, visitedAt: item.lastVisit }));

const settledHidden = (hidden: HiddenHistory, synced: readonly HistoryVisitInput[]) => (syncData().status.isSyncing ? hidden : keepingHidden(hidden, synced));

type HistoryInputs = { space: string | null; synced: readonly HistoryVisitInput[]; hidden: HiddenHistory };

function historyInputs(): HistoryInputs {
  const space = syncedSpace()?.syncId ?? null;
  const synced = syncedVisits();
  const stored = loadHidden(space);
  const hidden = settledHidden(stored, synced);
  if (JSON.stringify(hidden) !== JSON.stringify(stored)) saveHidden(hidden, space);
  return { space, synced, hidden };
}

let feed: HistoryFeed | null = null;
let feedRun = 0;

let feedQuery = "";

function publishFeed(run: number, shown: HistoryFeed) {
  if (run !== feedRun || feed !== shown) return;
  useLibrary.setState({ history: shown.entries(), historyLoaded: true, historyQuery: feedQuery, historyComplete: shown.exhausted() });
}

export async function loadHistory(query: string = useLibrary.getState().historyQuery) {
  const run = ++feedRun;
  const words = historyWords(query);
  const shown = useLibrary.getState();
  const keep = shown.historyQuery === query && shown.historyLoaded ? shown.history.length : 0;
  const { synced, hidden } = historyInputs();
  const spaces = useTabs.getState().spaces;
  const next = createHistoryFeed({
    read: (before, limit) => history().readBefore(before, limit, words),
    synced: words.length ? synced.filter((visit) => matchesWords(visit, words)) : synced,
    hidden,
    belongs: (profileSyncId) => belongsToSpace(spaces, profileSyncId),
  });
  try {
    await next.fill(Math.max(HISTORY_FIRST_ROWS, keep));
  } catch {
    if (run === feedRun) useLibrary.setState({ historyLoaded: true, historyQuery: query, historyComplete: true });
    return;
  }
  if (run !== feedRun) return;
  feed = next;
  feedQuery = query;
  publishFeed(run, next);
}

export async function loadMoreHistory() {
  const shown = feed;
  if (!shown || shown.exhausted()) return;
  const run = feedRun;
  try {
    await shown.fill(shown.entries().length + HISTORY_MORE_ROWS);
  } catch {
    return;
  }
  publishFeed(run, shown);
}

export function deleteHistoryEntry(entry: HistoryEntry) {
  const space = syncedSpace()?.syncId ?? null;
  const hidden = settledHidden(hidingEntry(entry, loadHidden(space)), syncedVisits());
  saveHidden(hidden, space);
  useLibrary.setState((state) => ({ history: state.history.filter((shown) => shown.url !== entry.url) }));
  const profiles = feed?.remove(entry.url) ?? new Set<string | null>();
  for (const profileSyncId of profiles) history().removeVisits([entry.url], profileSyncId);
}

export async function loadDownloads() {
  const files = await settled(() => downloads.files(), [] as DownloadedFile[]);
  useLibrary.setState({ files, filesLoaded: true });
}

export function deleteDownload(file: DownloadedFile) {
  useLibrary.setState((state) => ({ files: state.files.filter((shown) => shown.uri !== file.uri) }));
  void settled(() => downloads.delete(file.uri), false);
}

export function deleteAllDownloads() {
  useLibrary.setState({ files: [] });
  void settled(() => downloads.deleteAll(), 0);
}

export const previewDownload = (file: DownloadedFile) => void settled(() => downloads.preview(file.uri), false);

export const shareDownload = (file: DownloadedFile) => void settled(() => downloads.share(file.uri), false);
