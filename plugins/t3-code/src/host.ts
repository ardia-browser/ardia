import { call } from "ardia/browser";
import { notify, registerDock, registerSlot, unregister } from "ardia/chrome";
import { exists, paths, readText } from "ardia/fs";
import { close, closed as socketClosed, fetch, message, send, websocket } from "ardia/net";
import { closeStdin, exit, kill, output, spawn, write } from "ardia/process";
import * as secrets from "ardia/secrets";
import { path, readFile, writeFile } from "ardia/storage";
import { activate, activeChanged, closed, list, navigate, open, opened, restoreLayout, updated } from "ardia/tabs";
import { changed as themeChanged, current } from "ardia/theme";
import { profileLook } from "./backdrop.ts";
import { Client } from "./client.ts";
import { Commands, lastLine } from "./command.ts";
import type { Choice } from "./command.ts";
import { commandPath, nodeChoices } from "./machines.ts";
import { SocketHub } from "./rpc.ts";
import { Store } from "./store.ts";
import type { Helper, Look } from "./store.ts";
import type { Folder, Tab } from "./sidebar.ts";
import type { Theme } from "./theme.ts";

const OPS = "operations.json";
const LOOK_EVERY_MS = 1500;
const PANEL = { id: "t3-code.panel", title: "T3 Code", edge: "right", view: "src/panel.tsx" } as const;
const CONTROL_OFF = "To move threads between groups, turn on Command Line in Settings › Plugins.";

const home = (): string => paths().homeDir ?? "";
const start = (command: string, args: string[], env: Record<string, string>) => spawn(command, args, { env: command.includes("/") ? { PATH: commandPath(home()), ...env } : env });

async function startFirst(choices: Choice[]): Promise<{ id: number }> {
  for (const [command, args, env = {}] of choices) {
    const child = await start(command, args, env).catch(() => null);
    if (child) return child;
  }
  throw new Error("Ardia can't find Node.js, which shows T3 Code's pages. Install it from nodejs.org, then choose Connect.");
}

async function startHelper(options: { port: number; server: string; colors: Theme }, pair: () => Promise<string | null>): Promise<Helper> {
  const folder = paths().pluginDir;
  const web = `${folder}/target/web`;
  const dev = (await exists(`${folder}/dev.json`)) ? JSON.parse(await readText(`${folder}/dev.json`)).url : "";
  if (!dev && !(await exists(`${web}/index.html`))) throw new Error("The web app isn't built yet. Run build.sh in the plugin's folder.");
  const child = await startFirst(nodeChoices(home(), [`${folder}/serve.mjs`]));
  const send = (value: unknown) => void write(child.id, `${JSON.stringify(value)}\n`).catch(() => {});
  return new Promise<Helper>((resolve, reject) => {
    let text = "";
    let error = "";
    let tell = (_pages: string[]): void => {};
    const stopExit = exit.on((event) => {
      if (event.id === child.id) stop(`The page helper stopped${lastLine(error) ? `: ${lastLine(error)}` : " without saying why"}. Choose Connect to try again.`);
    });
    const stopOutput = output.on((event) => {
      if (event.id !== child.id) return;
      if (event.stream === "stderr") return void (error = (error + event.data).slice(-4096));
      const lines = (text + event.data).split("\n");
      text = lines.pop() ?? "";
      for (const one of lines) hear(JSON.parse(one));
    });
    const timer = setTimeout(() => stop("The page helper took too long to start. Choose Connect to try again."), 12000);
    const stop = (why = "") => {
      clearTimeout(timer);
      stopOutput();
      stopExit();
      void kill(child.id, "term").catch(() => {});
      reject(new Error(why));
    };
    const hear = (heard: { port?: number; error?: string; pair?: boolean; pages?: string[] }) => {
      if (heard.pages) tell(heard.pages);
      else if (heard.pair) void pair().catch(() => null).then((code) => send({ code }));
      else if (typeof heard.port === "number") {
        clearTimeout(timer);
        const pages = () =>
          new Promise<string[]>((done) => {
            tell = done;
            send({ pages: true });
          });
        resolve({ port: heard.port, paint: (theme) => send({ theme }), pages, stop: () => stop() });
      } else stop(heard.error === "EADDRINUSE" ? `Another app or Ardia window is using port ${options.port}. Close it, then choose Connect.` : `The page helper couldn't start (${heard.error}). Choose Connect to try again.`);
    };
    send({ ...options, web, dev });
  });
}

async function look(): Promise<Look> {
  const [settings, spaces, profiles] = (await Promise.all([call("settings.get", {}), call("spaces.list", {}), Promise.resolve(call("profiles.list", {})).catch(() => null)])) as [any, any, any];
  const looks = new Map((profiles?.items ?? profiles?.profiles ?? (Array.isArray(profiles) ? profiles : [])).map((profile: any) => [profile.id, profileLook(profile.theme)]));
  return { glass: settings.interfaceStyle === "glass", cleanUp: settings.cleanUpInactiveTabsAfterMinutes, spaces: (spaces.items ?? []).map(({ id, name, color, active, profileId }: any) => ({ id, name, color, active, look: looks.get(profileId ?? id) ?? null })) };
}

function create(): Store {
  const commands = new Commands({
    spawn: start,
    closeStdin: (id) => closeStdin(id),
    kill: (id) => kill(id, "kill"),
    onOutput: (listener) => {
      output.on(listener);
    },
    onExit: (listener) => {
      exit.on(listener);
    },
  });
  const hub = new SocketHub({
    open: async (url, headers) => (await websocket(url, { headers })).id,
    send: (id, text) => send(id, text, {}),
    close: (id) => {
      close(id);
    },
    onMessage: (listener) => {
      message.on(listener);
    },
    onClosed: (listener) => {
      socketClosed.on(listener);
    },
  });
  let direct = true;
  const apply = async (ops: object[]) => {
    let reply: any = null;
    if (direct) {
      reply = await call("apply", { ops }).catch((error) => {
        if (!String(error?.message ?? error).includes("isn't a known control method")) throw error;
        direct = false;
      });
    }
    if (!direct) {
      await writeFile(OPS, JSON.stringify(ops));
      const args = ["apply", "--json", ...(paths().dataDir ? ["--data-dir", paths().dataDir!] : []), `${path()}/files/${OPS}`];
      reply = JSON.parse((await commands.first([["ardia", args], [`${home()}/.local/bin/ardia`, args], ["/usr/local/bin/ardia", args]])).out ?? "null");
      if (!reply) throw new Error(CONTROL_OFF);
    }
    if (reply?.ok === false) throw new Error(reply.error?.message ?? "Ardia couldn't move the threads.");
  };
  const tabs = (): Tab[] => list().map((tab: any) => ({ ...tab, asleep: tab.asleep || tab.discarded || tab.unloaded }));
  const buttons = new Map<string, Promise<number>>();
  const store = new Store({
    http: (url, init) => fetch(url, init),
    run: (choices, timeoutMs) => commands.first(choices, timeoutMs),
    home: home(),
    runtime: () => readText(`${home()}/.t3/userdata/server-runtime.json`),
    panel: { open: () => registerDock(PANEL), close: (handle) => unregister(handle) },
    startHelper,
    startFeed: (machine, token, events) => {
      const client = new Client({ http: (url, init) => fetch(url, init), hub, origin: machine.origin, id: machine.id, token, events });
      return { act: (thread, verb) => client.act(thread, verb), showSettled: (count) => client.showSettled(count), stop: () => client.stop() };
    },
    secrets: { get: (name) => secrets.get(name), set: (name, value) => secrets.set(name, value), remove: (name) => secrets.remove(name) },
    sidebar: {
      tabs,
      window: (space, last) => {
        const windows = (list() as Array<{ windowId: string; profile: string; active: boolean }>).filter((tab) => tab.profile === space);
        return windows.find((tab) => tab.windowId === last)?.windowId ?? windows.find((tab) => tab.active)?.windowId ?? windows[0]?.windowId ?? null;
      },
      hasWindow: (id) => tabs().some((tab) => tab.windowId === id),
      restore: (layout) => restoreLayout(layout),
      apply,
      folders: async () => ((await call("tabGroups.list", { limit: 1000 })) as { items: Folder[] }).items,
      remove: (ids) => apply([{ op: "tab.unpin", tabs: ids }, { op: "tab.close", tabs: ids }]),
      buttons: (ids) => {
        for (const [id, handle] of buttons) {
          if (ids.includes(id)) continue;
          buttons.delete(id);
          void handle.then((one) => unregister(one)).catch(() => {});
        }
        for (const id of ids) if (!buttons.has(id)) buttons.set(id, registerSlot({ slot: "sidebar.tabRow", key: id, mode: "replace", view: "src/more.tsx" }));
      },
      activate: (id) => activate(id),
      navigate: (id, url) => navigate(id, url),
    },
    open: (url) => open(url, {}),
    reload: (id) => call("tabs.reload", { tab: id }),
    notify: (title, body) => void notify(title, body).catch(() => {}),
    theme: () => current(),
    look,
    read: async (name) => JSON.parse((await readFile(name)) ?? "null"),
    write: (name, value) => writeFile(name, JSON.stringify(value)),
    now: () => Date.now(),
  });
  activeChanged.on((tab) => store.tabMoved(tab));
  updated.on((tab) => store.tabMoved(tab));
  opened.on((tab) => store.tabOpened(tab));
  closed.on((tab) => store.tabClosed(tab.id));
  themeChanged.on(() => void store.repaint());
  setInterval(() => void store.repaint(), LOOK_EVERY_MS);
  void store.start();
  void registerSlot({ slot: "toolbar.trailing", view: "src/button.tsx" }).catch(() => {});
  return store;
}

export function appStore(): Store {
  const holder = globalThis as unknown as { __ardiaT3Code?: Store };
  holder.__ardiaT3Code ??= create();
  return holder.__ardiaT3Code;
}
