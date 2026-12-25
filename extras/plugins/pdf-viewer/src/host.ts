import { exit, kill, output, spawn, write } from "ardia/process";
import { exists, mkdir, paths, pickFile, printFile, readDir, readText as readFile, remove, rename, saveFile, stat } from "ardia/fs";
import { fetchToFile } from "ardia/net";
import * as tabs from "ardia/tabs";
import { activate, contentType, list, navigate, open } from "ardia/tabs";
import { call } from "ardia/browser";
import * as widgets from "ardia/widgets";
import { notify, registerSlot, unregister } from "ardia/chrome";
import { readText, writeText } from "ardia/clipboard";
import { get, set } from "ardia/storage";
import { register, unregister as release } from "ardia/shortcuts";
import { changed as themeChanged, current as currentTheme, isDark as themeIsDark } from "ardia/theme";
import { BlankPdfs } from "./blank.ts";
import { DarklineClient, isWindowsPath, joinPath, resolveLaunch } from "./client.ts";
import { fileUrlOf } from "./detect.ts";
import { GlassWatch } from "./glass.ts";
import { StillWatch } from "./still.ts";
import { Claims, claimsFor } from "./claims.ts";
import { Commands, download, removeLeftovers } from "./download.ts";
import type { DownloadPorts } from "./download.ts";
import type { Exited, Output, ProcessPort } from "./client.ts";
import { SplitSearch } from "./split.ts";
import type { SplitPorts, TabRow } from "./split.ts";
import { Registry, sharedRegistry } from "./store.ts";
import type { Services } from "./store.ts";
import { Watcher } from "./watcher.ts";
import type { SlotSpec, WatchHost } from "./watcher.ts";

const port: ProcessPort = {
  spawn: (command: string, args: string[]) => spawn(command, args, {}),
  write: (id: number, data: string) => write(id, data),
  kill: (id: number) => kill(id, "term"),
  onOutput: (listener: (event: Output) => void) => {
    output.on(listener);
  },
  onExit: (listener: (event: Exited) => void) => {
    exit.on(listener);
  },
};

const downloads: DownloadPorts = {
  fetchToFile: (url, path, options) => fetchToFile(url, path, options),
  mkdir: (path) => mkdir(path, { recursive: true }),
  rename: (from, to) => rename(from, to),
  removeAll: (path) => remove(path, { recursive: true }),
  sizes: async (dir) => {
    const files = (await readDir(dir)) as Array<{ name: string; kind: string }>;
    return Promise.all(files.filter((file) => file.kind === "file").map(async (file) => ((await stat(joinPath(dir, file.name))) as { size: number }).size));
  },
  commands: new Commands(port),
  defer: (run, ms) => setTimeout(run, ms),
  cancel: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
};

export function clearLeftovers(): Promise<void> {
  const holder = globalThis as unknown as { __darklinePdfCleared?: Promise<void> };
  holder.__darklinePdfCleared ??= removeLeftovers(paths().storageDir, downloads.removeAll);
  return holder.__darklinePdfCleared;
}

const blanks = new BlankPdfs({
  storageDir: () => paths().storageDir,
  exists: async (path) => (await exists(path)) === true,
  mkdir: (path) => mkdir(path, { recursive: true }),
  create: (path, pageSize) => registry().services.engine.request("newPdf", { destPath: path, pageSize }),
  westOfGreenwich: (month) => new Date(new Date().getFullYear(), month, 1).getTimezoneOffset(),
});

export async function openBlank(): Promise<void> {
  try {
    await clearLeftovers();
    await open(fileUrlOf(await blanks.start(Date.now().toString(36))), {});
  } catch {
    await Promise.resolve(notify("Darkline PDF", "Couldn't create a PDF.")).catch(() => {});
  }
}

let staging: Promise<string> | null = null;

function stagingDir(): Promise<string> {
  if (!staging) {
    staging = (async () => {
      await clearLeftovers();
      const dir = joinPath(paths().storageDir, "documents");
      await mkdir(dir, { recursive: true }).catch(() => {});
      return dir;
    })();
  }
  return staging;
}

const splits = new SplitSearch({
  ...(tabs as unknown as Pick<SplitPorts, "openInSplit" | "searchUrl">),
  tabs: () => list() as TabRow[],
  open: (url, options) => open(url, options),
  activate: (tabId) => activate(tabId),
  call: (method, params) => call(method, params),
});

const glass = new GlassWatch({
  style: async () => ((await call("settings.get", { keys: ["interfaceStyle"] })) as { interfaceStyle?: unknown } | null)?.interfaceStyle,
  system: async () => readFile("/System/Library/CoreServices/SystemVersion.plist"),
  now: () => Date.now(),
  changed: () => {
    for (const doc of registry().docs.values()) doc.changed();
  },
});

let stills: StillWatch | null = null;

const stillWatch = (): StillWatch =>
  (stills ??= new StillWatch({
    platform: isMac() ? "macos" : isWindowsPath(paths().storageDir) ? "windows" : "linux",
    run: async (command, args) => (await downloads.commands.run(command, args, () => {})).stdout,
    now: () => Date.now(),
  }));

const claims = new Claims({ register: (command, keys) => register(command, keys, {}), unregister: (command) => release(command) });

export function claimKeys(): void {
  const docs = registry();
  const doc = docs.activeTabId ? docs.get(docs.activeTabId) : null;
  void claims.sync(doc?.status === "ready" ? claimsFor(docs.bindings, doc.canDuplicate()) : []);
}

export function followGlass(atOnce = false): void {
  if ((widgets as { LiquidGlass?: { acceptsChildren?: unknown } }).LiquidGlass?.acceptsChildren !== true) void glass.look(atOnce);
}

function services(engine: DarklineClient): Services {
  return {
    engine,
    download: (url, path, watch) => download(downloads, url, path, watch),
    stagingPath: async (name: string) => joinPath(await stagingDir(), name),
    remove: (path: string) => remove(path, {}),
    readPref: (key: string) => get(key),
    writePref: (key: string, value: unknown) => set(key, value),
    copy: (text: string) => writeText(text),
    chooseSavePath: (name: string, extensions: string[]) => saveFile({ title: "Save", defaultName: name, extensions }),
    print: async (path: string) => {
      const printed = (await printFile(path)) as { ok?: boolean } | null;
      if (!printed || printed.ok !== true) throw new Error("The system couldn't print this PDF.");
    },
    openUrl: (url: string) => open(url, {}),
    searchBeside: (tabId: string, query: string) => splits.search(tabId, query),
    drawsText: typeof (widgets as { SelectableText?: unknown }).SelectableText !== "function",
    defer: (run: () => void, ms: number) => setTimeout(run, ms),
    cancel: (handle: unknown) => clearTimeout(handle as ReturnType<typeof setTimeout>),
    now: () => Date.now(),
    isDark: () => {
      try {
        return !!themeIsDark();
      } catch {
        return false;
      }
    },
    isMac: () => isMac(),
    stillness: () => stillWatch().look(),
    blank: {
      owns: (path) => blanks.owns(path),
      prepare: async (path) => {
        await clearLeftovers();
        await blanks.prepare(path);
      },
    },
    moveTab: (tabId, url) => navigate(tabId, url),
    themePane: () => {
      try {
        const pane = (currentTheme() as { tokens?: Record<string, unknown> } | null)?.tokens?.pane;
        return typeof pane === "string" ? pane : null;
      } catch {
        return null;
      }
    },
    themeInk: () => {
      try {
        const ink = (currentTheme() as { tokens?: Record<string, unknown> } | null)?.tokens?.foreground;
        return typeof ink === "string" ? ink : null;
      } catch {
        return null;
      }
    },
    onThemeChange: (listener: (dark: boolean) => void) => {
      try {
        themeChanged.on((info: { dark?: boolean } | null) => {
          listener(!!info?.dark);
          followGlass(true);
        });
      } catch {
        return;
      }
    },
  };
}

export function registry(): Registry {
  return sharedRegistry(() => {
    const engine = new DarklineClient({
      port,
      launch: async () => {
        await clearLeftovers();
        const where = paths();
        const launch = await resolveLaunch(where, (path: string) => exists(path));
        await mkdir(launch.args[1], { recursive: true }).catch(() => {});
        return launch;
      },
    });
    const created = new Registry(services(engine));
    void created.loadPrefs();
    return created;
  });
}

export const watchHost: WatchHost = {
  list: () => listTabs(),
  contentType: (tabId: string) => contentType(tabId),
  registerSlot: (spec: SlotSpec) => registerSlot(spec),
  unregister: (handle: unknown) => unregister(handle as number),
};

function listTabs() {
  return list().map((tab: { id: string; url?: string | null; loading?: boolean }) => ({ id: tab.id, url: tab.url ?? null, loading: !!tab.loading }));
}

export function watcher(): Watcher {
  const holder = globalThis as unknown as { __darklinePdfWatcher?: Watcher };
  if (!holder.__darklinePdfWatcher) {
    const docs = registry();
    holder.__darklinePdfWatcher = new Watcher(watchHost, {
      open: (tabId: string, url: string) => docs.open(tabId, url),
      close: (tabId: string) => docs.close(tabId),
    });
  }
  return holder.__darklinePdfWatcher;
}

export async function pickPdfs(): Promise<string[]> {
  const picked = await pickFile({ title: "Open PDF", extensions: ["pdf"], multiple: true }).catch(() => []);
  return Array.isArray(picked) ? picked : [];
}

export async function pickSinglePdf(title = "Choose PDF"): Promise<string | null> {
  const picked = await pickFile({ title, extensions: ["pdf"], multiple: false }).catch(() => []);
  return Array.isArray(picked) && picked[0] ? picked[0] : null;
}

export async function pickImages(multiple = true): Promise<string[]> {
  const picked = await pickFile({
    title: multiple ? "Choose Images" : "Choose Image",
    extensions: ["jpg", "jpeg", "png", "webp", "gif", "tif", "tiff", "heic"],
    multiple,
  }).catch(() => []);
  return Array.isArray(picked) ? picked : [];
}

export async function chooseSaveFile(defaultName: string, extensions: string[] = ["pdf"]): Promise<string | null> {
  return saveFile({ title: "Save", defaultName, extensions }).catch(() => null);
}

export async function chooseOutputDir(defaultPrefix = "split"): Promise<string | null> {
  const picked = await saveFile({ title: "Choose output folder", defaultName: `${defaultPrefix}-part-1.pdf`, extensions: ["pdf"] }).catch(() => null);
  if (!picked) return null;
  const normalized = picked.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  const root = idx === 0 || (idx === 2 && normalized[1] === ":");
  return idx < 0 ? picked : picked.slice(0, root ? idx + 1 : idx);
}

export async function openFile(path: string): Promise<void> {
  await open(fileUrlOf(path), {}).catch(() => {});
}

export async function openPicked(replaceTabId: string | null): Promise<number> {
  const files = await pickPdfs();
  let opened = 0;
  for (const file of files) {
    const url = fileUrlOf(file);
    try {
      if (opened === 0 && replaceTabId) await navigate(replaceTabId, url);
      else await open(url, {});
      opened++;
    } catch {
      continue;
    }
  }
  return opened;
}

let macCache: boolean | null = null;

function detectMac(): boolean {
  try {
    const where = paths();
    const home = where.homeDir ?? "";
    return !isWindowsPath(where.pluginDir) && (home.startsWith("/Users/") || (where.dataDir ?? "").includes("/Library/"));
  } catch {
    return true;
  }
}

export function isMac(): boolean {
  macCache ??= detectMac();
  return macCache;
}

export async function pastedText(): Promise<string> {
  const text = (await readText()) as unknown;
  return typeof text === "string" ? text : "";
}

export function wheelImage(): string {
  return joinPath(joinPath(paths().pluginDir, "assets"), "wheel.png");
}
