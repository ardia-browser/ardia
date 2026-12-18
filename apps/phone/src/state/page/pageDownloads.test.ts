import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import type { FailedDownload } from "../downloads/runningRules.ts";

const PAGE_DIR = dirname(fileURLToPath(import.meta.url));
const PAGE_DOWNLOADS_PATH = resolve(PAGE_DIR, "pageDownloads.ts");

function loadPageDownloads(options: { tabs?: { id: string }[]; downloadResolves?: boolean } = {}) {
  const dismissedNotices: string[][] = [];
  const counts: string[] = [];
  const downloadCalls: { pageId: string; url: string; fileName: string | null }[] = [];
  const openedLibraries: string[] = [];
  let tabs = options.tabs ?? [{ id: "tab-1" }];
  let failed: FailedDownload[] = [];
  let forgottenListener: ((ids: readonly string[]) => void) | null = null;
  const startedRows: { id: string; fileName: string; isPrivate: boolean; total: number | null }[] = [];

  const setFailed = (next: FailedDownload[]) => {
    const previous = failed;
    failed = next;
    const retained = new Set(next.map((entry) => entry.id));
    const gone = previous.filter((entry) => !retained.has(entry.id)).map((entry) => entry.id);
    if (gone.length > 0) forgottenListener?.(gone);
  };

  const mocks: Record<string, unknown> = {
    "react-native": {
      AccessibilityInfo: { announceForAccessibility: () => undefined },
      AppState: { currentState: "active" },
      Platform: { OS: "ios" },
    },
    "../../platform/downloads": {
      downloads: {
        active: async () => [],
        askForDownloadNotifications: async () => false,
        cancel: async () => undefined,
        dismissNotices: async (ids: string[]) => {
          dismissedNotices.push([...ids]);
        },
      },
    },
    "../../platform/pages": {
      pages: {
        download: async (pageId: string, url: string, fileName: string | null) => {
          downloadCalls.push({ pageId, url, fileName });
          if (options.downloadResolves === false) throw new Error("download refused");
        },
      },
    },
    "../library/store": {
      loadDownloads: async () => undefined,
      openLibrary: (section: string) => void openedLibraries.push(section),
      useLibrary: { getState: () => ({ open: false, section: "downloads" }) },
    },
    "../pages/store": {
      settled: <T,>(fn: () => Promise<T>, fallback: T) => Promise.resolve().then(fn).catch(() => fallback),
    },
    "../downloads/running": {
      noteDownloadEnded: () => undefined,
      noteDownloadsReported: () => undefined,
      noteDownloadStarted: (id: string, fileName: string, isPrivate: boolean, total: number | null) => {
        startedRows.push({ id, fileName, isPrivate, total });
      },
      useRunningDownloads: { getState: () => ({ indicatorShown: false, running: [] }), subscribe: () => () => undefined },
    },
    "../downloads/outcomes": {
      forgetDownloadOutcomes: () => setFailed([]),
      forgetFailedDownload: (id: string) => setFailed(failed.filter((entry) => entry.id !== id)),
      forgetFailuresOfLink: (link: { url: string; fileName: string; isPrivate: boolean }) =>
        setFailed(failed.filter((entry) => !(entry.url === link.url && entry.fileName === link.fileName && entry.isPrivate === link.isPrivate))),
      noteDownloadFailed: (entry: FailedDownload) => {
        setFailed([entry, ...failed.filter((earlier) => earlier.id !== entry.id && !(earlier.url === entry.url && earlier.fileName === entry.fileName && earlier.isPrivate === entry.isPrivate))]);
      },
      noteDownloadStopped: () => undefined,
      noteDownloadSucceeded: () => undefined,
      onFailuresForgotten: (listener: (ids: readonly string[]) => void) => {
        forgottenListener = listener;
      },
      useDownloadOutcomes: { getState: () => ({ done: null, failed }), subscribe: () => () => undefined },
    },
    "../downloads/runningRules": {
      anyPrivate: () => false,
      downloadSlot: () => ({ kind: "none" }),
      slotAnnouncement: () => null,
    },
    "../tabs/store": {
      currentTabs: () => tabs,
      useTabs: Object.assign((sel: (t: { id: string }[]) => unknown) => sel(tabs), { getState: () => ({ incognito: false }) }),
    },
    "../tabs/tabsState": {
      findTab: (list: { id: string }[], id: string) => list.find((tab) => tab.id === id),
    },
    "../telemetry/telemetry": {
      countUsage: (name: string) => void counts.push(name),
    },
    "./pagePrompts": {
      downloadFailureWhy: (failure: string | null) => (failure ? `why:${failure}` : "why:unknown"),
      downloadRetries: (failure: string | null, url: string, isPrivate: boolean) => !isPrivate && failure === "network" && /^https?:\/\//i.test(url),
    },
    "../downloads/notificationAsk": {
      notificationAsk: () => ({ started: () => undefined, ended: () => undefined, forget: () => undefined }),
    },
  };

  const source = readFileSync(PAGE_DOWNLOADS_PATH, "utf8");
  const { outputText } = ts.transpileModule(source, {
    fileName: PAGE_DOWNLOADS_PATH,
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true },
  });
  const baseRequire = createRequire(PAGE_DOWNLOADS_PATH);
  const exportsObj: Record<string, unknown> = {};
  const moduleObj = { exports: exportsObj };
  const customRequire = (specifier: string) => (specifier in mocks ? mocks[specifier] : baseRequire(specifier));
  new Function("require", "module", "exports", outputText)(customRequire, moduleObj, exportsObj);

  return {
    mod: moduleObj.exports as {
      downloadStarted: (event: Record<string, unknown>) => void;
      downloadFinished: (event: Record<string, unknown>) => void;
      retryDownload: (id: string) => Promise<boolean>;
      downloadRetryRequested: (id: string) => Promise<void>;
    },
    setTabs: (next: { id: string }[]) => void (tabs = next),
    failed: () => failed,
    dismissedNotices,
    counts,
    downloadCalls,
    openedLibraries,
    startedRows,
  };
}

test("retryDownload keeps the failed row and notice until the engine confirms a matching start", async () => {
  const world = loadPageDownloads();
  world.mod.downloadStarted({ name: "page.download", pageId: "tab-1", downloadId: "old-1", url: "https://files.example/report.pdf", fileName: "report.pdf", mimeType: "application/pdf", contentLength: 100, isPrivate: false });
  world.mod.downloadFinished({ name: "downloads.finished", id: "old-1", fileName: "report.pdf", uri: null, failure: "network", isPrivate: false });
  assert.equal(world.failed().length, 1);
  assert.equal(world.failed()[0]!.id, "old-1");

  const asked = await world.mod.retryDownload("old-1");
  assert.equal(asked, true);
  assert.equal(world.downloadCalls.length, 1);
  assert.deepEqual(world.failed().map((entry) => entry.id), ["old-1"]);
  assert.deepEqual(world.dismissedNotices, []);
  assert.deepEqual(world.counts.filter((name) => name === "downloads_retried"), []);

  world.mod.downloadStarted({ name: "page.download", pageId: "tab-1", downloadId: "new-2", url: "https://files.example/report.pdf", fileName: "other.bin", mimeType: "application/pdf", contentLength: 100, isPrivate: false });
  await Promise.resolve();
  assert.deepEqual(world.failed(), []);
  assert.deepEqual(world.dismissedNotices, [["old-1"]]);
  assert.deepEqual(world.counts.filter((name) => name === "downloads_retried"), ["downloads_retried"]);
  assert.equal(world.startedRows.at(-1)?.fileName, "report.pdf");
});

test("when a retry fails before the engine reports a start, the old failure is replaced cleanly and retrying does not leak its key", async () => {
  const world = loadPageDownloads();
  world.mod.downloadStarted({ name: "page.download", pageId: "tab-1", downloadId: "old-1", url: "https://files.example/report.pdf", fileName: "report.pdf", mimeType: "application/pdf", contentLength: 100, isPrivate: false });
  world.mod.downloadFinished({ name: "downloads.finished", id: "old-1", fileName: "report.pdf", uri: null, failure: "network", isPrivate: false });

  assert.equal(await world.mod.retryDownload("old-1"), true);
  assert.deepEqual(world.failed().map((entry) => entry.id), ["old-1"]);

  world.mod.downloadFinished({ name: "downloads.finished", id: "early-2", fileName: "report.pdf", uri: null, failure: "network" });
  await Promise.resolve();
  assert.deepEqual(world.dismissedNotices, [["old-1"]]);
  assert.equal(world.failed().length, 1);
  assert.equal(world.failed()[0]!.id, "early-2");
  assert.equal(world.failed()[0]!.pageId, "tab-1");
  assert.equal(world.failed()[0]!.url, "https://files.example/report.pdf");
  assert.equal(world.failed()[0]!.isPrivate, false);
  assert.equal(world.failed()[0]!.retries, true);
  assert.deepEqual(world.counts.filter((name) => name === "downloads_retried"), ["downloads_retried"]);

  assert.equal(await world.mod.retryDownload("early-2"), true);
  assert.equal(world.downloadCalls.length, 2);
});

test("retrying from a notification after its tab closed keeps the row and notice and opens Downloads", async () => {
  const world = loadPageDownloads();
  world.mod.downloadStarted({ name: "page.download", pageId: "tab-1", downloadId: "old-1", url: "https://files.example/report.pdf", fileName: "report.pdf", mimeType: "application/pdf", contentLength: 100, isPrivate: false });
  world.mod.downloadFinished({ name: "downloads.finished", id: "old-1", fileName: "report.pdf", uri: null, failure: "network", isPrivate: false });
  world.setTabs([]);

  await world.mod.downloadRetryRequested("old-1");
  assert.deepEqual(world.openedLibraries, ["downloads"]);
  assert.deepEqual(world.failed().map((entry) => entry.id), ["old-1"]);
  assert.deepEqual(world.dismissedNotices, []);
});
