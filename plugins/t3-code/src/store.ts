import { accepted, pageCode, redeem } from "./client.ts";
import type { Http, State } from "./client.ts";
import { CodeError, discover, helperPort, identify, localOrigins, locate, pairingCode, savedMachines } from "./machines.ts";
import type { Machine, Runner } from "./machines.ts";
import { Sidebar } from "./sidebar.ts";
import type { Port, Saved, Tab, Wanted } from "./sidebar.ts";
import { SETTLED_PAGE, nextWake, sectionOf, shown } from "./threads.ts";
import type { Section, Thread, Verb } from "./threads.ts";
import type { ProfileLook } from "./backdrop.ts";
import { opaque } from "./theme.ts";
import type { Theme } from "./theme.ts";

export type Helper = { port: number; paint: (theme: Theme) => void; pages: () => Promise<string[]>; stop: () => void };
export type Feed = { act: (threadId: string, verb: Verb) => Promise<void>; showSettled: (count: number) => Promise<void>; stop: () => void };
export type Space = { id: string; name: string; color: string; active: boolean; look?: ProfileLook | null };
export type Look = { glass?: boolean; cleanUp?: number | null; spaces: Space[] };
export type Linked = Machine & { sync: boolean; state: State; problem: string; threads: Thread[]; unloaded: number; helper: Helper | null; feed: Feed | null };
type Settings = { machines: unknown; on: boolean; space: string; hidden: Section[]; closeArchives: boolean; panel: boolean };
export type Outcome = "connected" | "code" | "failed";
export type Host = {
  http: Http;
  run: Runner;
  home: string;
  runtime: () => Promise<string | null>;
  panel: { open: () => Promise<number>; close: (handle: number) => Promise<unknown> };
  startHelper: (options: { port: number; server: string; colors: Theme }, pair: () => Promise<string | null>) => Promise<Helper>;
  startFeed: (machine: Machine, token: string, events: { state: (state: State, problem: string) => void; threads: (threads: Thread[], unloaded: number) => void }) => Feed;
  secrets: { get: (key: string) => Promise<string | null>; set: (key: string, value: string) => Promise<void>; remove: (key: string) => Promise<void> };
  sidebar: Omit<Port, "act" | "save" | "problem" | "cleaned" | "later" | "press">;
  open: (url: string) => Promise<unknown>;
  reload: (id: string) => Promise<unknown>;
  notify: (title: string, body: string) => void;
  theme: () => Theme;
  look: () => Promise<Look>;
  read: (name: string) => Promise<any>;
  write: (name: string, value: unknown) => Promise<void>;
  now: () => number;
};

const SETTINGS = "settings.json";
const PLACED = "sidebar.json";
const RECONNECT_MS = 1500;
const MORE = "more";
const MORE_PATH = "/__ardia/more";
const key = (machine: string, thread: string): string => `${machine}/${thread}`;

export class Store {
  machines: Linked[] = [];
  found: Machine[] = [];
  searching = false;
  ready = false;
  panel = false;
  readonly busy = new Set<string>();
  readonly failed = new Map<string, string>();
  sidebarProblem = "";
  on = true;
  space = "";
  spaces: Space[] = [];
  hidden: Section[] = [];
  closeArchives = true;
  glass = false;
  settled = SETTLED_PAGE;
  remaining = 0;
  loading = false;
  theme: Theme;
  private readonly host: Host;
  private sidebar: Sidebar | null = null;
  private seen = "";
  private cleanUp: number | null = null;
  private wake: ReturnType<typeof setTimeout> | null = null;
  private saving: Promise<unknown> = Promise.resolve();
  private moving: Promise<unknown> = Promise.resolve();
  private handle: number | null = null;
  private readonly watchers = new Set<() => void>();

  constructor(host: Host) {
    this.host = host;
    this.theme = opaque(host.theme(), "");
  }

  watch(watcher: () => void): void {
    this.watchers.add(watcher);
  }

  private changed(): void {
    for (const watcher of [...this.watchers]) {
      try {
        watcher();
      } catch {
        this.watchers.delete(watcher);
      }
    }
  }

  async start(): Promise<void> {
    await this.repaint();
    const saved: Partial<Settings> = (await this.host.read(SETTINGS).catch(() => null)) ?? {};
    const placed: Saved | null = await this.host.read(PLACED).catch(() => null);
    this.on = saved.on !== false;
    this.closeArchives = saved.closeArchives !== false;
    this.hidden = Array.isArray(saved.hidden) ? saved.hidden : [];
    this.space = this.spaces.some((space) => space.id === saved.space) ? saved.space! : (this.spaces.find((space) => space.active)?.id ?? "");
    this.sidebar = new Sidebar(
      {
        ...this.host.sidebar,
        act: (row, verb) => this.act(row, verb),
        press: () => void this.more(),
        save: (value) => this.keep(PLACED, value),
        problem: (text) => {
          if (text === this.sidebarProblem) return;
          this.sidebarProblem = text;
          this.changed();
        },
        cleaned: (at) => this.cleanUp !== null && this.host.now() - at > this.cleanUp * 60000,
        later: (work, ms) => {
          setTimeout(work, ms);
        },
      },
      placed,
    );
    this.configure();
    if (saved.panel !== false) this.setPanel(true);
    this.ready = true;
    await Promise.all(savedMachines(saved.machines).map(async (machine) => this.link({ ...machine, origin: (await this.find(machine)) ?? machine.origin })));
    this.changed();
    if (!this.machines.length) await this.search();
  }

  private keep(name: string, value: unknown): void {
    this.saving = this.saving.then(() => this.host.write(name, value)).catch(() => {});
  }

  private save(): void {
    const machines = this.machines.map(({ id, label, origin, kind, sync }) => ({ id, label, origin, kind, sync }));
    this.keep(SETTINGS, { machines, on: this.on, space: this.space, hidden: this.hidden, closeArchives: this.closeArchives, panel: this.panel } satisfies Settings);
    this.configure();
    this.publish();
    this.changed();
  }

  private configure(): void {
    if (!this.sidebar) return;
    this.sidebar.on = this.on;
    this.sidebar.space = this.space;
    this.sidebar.closeArchives = this.closeArchives;
  }

  closePanel(): void {
    this.setPanel(false);
    this.host.notify("Settings closed", "To reopen, type “T3 Code: Show or Hide Settings” in the command bar.");
  }

  setPanel(open: boolean): void {
    if (open === this.panel) return;
    this.panel = open;
    this.moving = this.moving
      .then(async () => {
        if (this.panel && this.handle === null) this.handle = await this.host.panel.open();
        else if (!this.panel && this.handle !== null) {
          const handle = this.handle;
          this.handle = null;
          await this.host.panel.close(handle);
        }
      })
      .catch((error) => this.host.notify("Couldn't change the side panel", String(error?.message ?? error)));
    if (this.ready) this.save();
  }

  private async local(): Promise<string[]> {
    return localOrigins(await this.host.runtime().catch(() => null));
  }

  private async find(machine: Machine): Promise<string | null> {
    return locate(this.host.http, machine, machine.kind === "local" ? await this.local() : []);
  }

  private base(machine: Linked): string {
    return `http://127.0.0.1:${machine.helper?.port ?? helperPort(machine.id)}`;
  }

  private async link(machine: Machine & { sync: boolean }): Promise<void> {
    const linked: Linked = { ...machine, state: "connecting", problem: "", threads: [], unloaded: 0, helper: null, feed: null };
    this.machines = [...this.machines.filter((one) => one.id !== machine.id), linked];
    const token = await this.host.secrets.get(machine.id).catch(() => null);
    if (!token) {
      Object.assign(linked, { state: "expired", problem: "Connect this machine again." });
      return this.changed();
    }
    try {
      const colors = this.theme;
      const pair = () => pageCode(this.host.http, machine.origin, token);
      linked.helper = await this.host.startHelper({ port: helperPort(machine.id), server: machine.origin, colors }, pair);
      if (this.theme !== colors) linked.helper.paint(this.theme);
    } catch (error) {
      Object.assign(linked, { state: "expired", problem: error instanceof Error ? error.message : "T3 Code couldn't start." });
      return this.changed();
    }
    if (!this.machines.includes(linked)) return linked.helper.stop();
    setTimeout(() => void this.revive(linked).catch(() => {}), RECONNECT_MS);
    linked.feed = this.host.startFeed(machine, token, {
      state: (state, problem) => {
        linked.state = state;
        linked.problem = problem;
        this.changed();
      },
      threads: (threads, unloaded) => {
        linked.threads = threads;
        linked.unloaded = unloaded;
        this.publish();
      },
    });
  }

  private async revive(machine: Linked): Promise<void> {
    const pages = new Set(await machine.helper!.pages());
    const base = this.base(machine);
    for (const tab of this.host.sidebar.tabs()) {
      if (tab.asleep || !tab.url.startsWith(`${base}/`) || pages.has(tab.url.slice(base.length).split(/[?#]/)[0])) continue;
      await this.host.reload(tab.id);
    }
  }

  private publish(): void {
    if (!this.sidebar) return;
    const synced = this.machines.filter((machine) => machine.sync);
    if (this.on && synced.some((machine) => machine.state !== "online" && !machine.threads.length)) return;
    const now = this.host.now();
    const all = synced.flatMap((machine) => machine.threads.map((thread) => ({ machine, thread, section: sectionOf(thread, now) })));
    const rows: Wanted[] = shown(all, this.hidden, this.settled).map(({ machine, thread, section }) => ({
      key: key(machine.id, thread.id),
      title: thread.title,
      url: `${this.base(machine)}/${machine.id}/${thread.id}?ardia=1`,
      section,
      needs: thread.needs,
    }));
    const settled = all.filter((row) => row.section === "settled").length;
    const unloaded = synced.reduce((sum, machine) => sum + machine.unloaded, 0);
    this.remaining = this.hidden.includes("settled") ? 0 : Math.max(0, settled + unloaded - this.settled);
    if (this.remaining) rows.push({ key: MORE, title: `Show more (${this.remaining})`, url: `${this.base(synced[0])}${MORE_PATH}`, section: "settled", needs: true, action: true });
    this.sidebar.want(rows);
    this.changed();
    if (this.wake !== null) clearTimeout(this.wake);
    const at = nextWake(all.map((row) => row.thread), now);
    this.wake = at === null ? null : setTimeout(() => this.publish(), Math.min(at - now + 500, 3600000));
  }

  async more(): Promise<void> {
    if (this.loading || !this.remaining) return;
    this.loading = true;
    this.changed();
    const before = this.settled;
    try {
      this.settled += SETTLED_PAGE;
      await Promise.all(this.machines.filter((machine) => machine.sync && machine.feed).map((machine) => machine.feed!.showSettled(this.settled)));
    } catch (error) {
      this.settled = before;
      this.host.notify("Couldn't show more threads", error instanceof Error ? error.message : String(error));
    } finally {
      this.loading = false;
      this.publish();
      this.changed();
    }
  }

  private async act(row: string, verb: Verb): Promise<void> {
    const at = row.indexOf("/");
    const machine = this.machines.find((one) => one.id === row.slice(0, at));
    if (!machine?.feed) throw new Error("T3 Code isn't connected, so nothing changed.");
    const title = machine.threads.find((thread) => thread.id === row.slice(at + 1))?.title ?? "That thread";
    try {
      await machine.feed.act(row.slice(at + 1), verb);
    } catch (error) {
      this.host.notify(`Couldn't ${verb} “${title}”`, error instanceof Error ? error.message : String(error));
      throw error;
    }
    if (verb === "archive") this.host.notify(`Archived “${title}”`, "Reopen the closed tab to bring it back.");
  }

  tabMoved(tab: Tab | null): void {
    this.sidebar?.tabMoved(tab);
  }

  tabOpened(tab: Tab): void {
    this.sidebar?.tabOpened(tab);
    this.sidebar?.tabMoved(tab);
  }

  tabClosed(id: string): void {
    this.sidebar?.tabClosed(id);
  }

  async repaint(): Promise<void> {
    const look = await this.host.look().catch(() => null);
    const spaces = look?.spaces ?? this.spaces;
    const seen = JSON.stringify([look, this.host.theme(), this.space]);
    if (seen === this.seen) return;
    this.seen = seen;
    this.spaces = spaces;
    this.cleanUp = look?.cleanUp ?? null;
    this.glass = look?.glass === true;
    const own = spaces.find((space) => space.id === this.space) ?? spaces.find((space) => space.active);
    const theme = { ...opaque(this.host.theme(), own?.color ?? "", own?.look), glass: this.glass };
    if (JSON.stringify(theme) !== JSON.stringify(this.theme)) {
      this.theme = theme;
      for (const machine of this.machines) machine.helper?.paint(theme);
    }
    this.changed();
  }

  async search(): Promise<void> {
    if (this.searching) return;
    this.searching = true;
    this.changed();
    try {
      this.found = await discover(this.host.http, this.host.run, await this.local(), (found) => {
        this.found = found;
        this.changed();
      });
      for (const machine of this.machines) {
        const moved = this.found.find((one) => one.id === machine.id && one.origin !== machine.origin);
        if (machine.state !== "offline" || !moved) continue;
        this.unlink(machine.id);
        await this.link({ ...moved, sync: machine.sync });
        this.save();
      }
    } finally {
      this.searching = false;
      this.changed();
    }
  }

  choices(): Machine[] {
    return this.found.filter((machine) => !this.machines.some((linked) => linked.id === machine.id));
  }

  async connect(machine: Machine, typed = ""): Promise<Outcome> {
    if (this.busy.has(machine.id)) return "failed";
    this.busy.add(machine.id);
    this.failed.delete(machine.id);
    this.changed();
    try {
      const origin = await this.find(machine);
      if (!origin) throw new Error(await this.unreachable(machine));
      const saved = typed ? null : await this.host.secrets.get(machine.id).catch(() => null);
      if (!saved || !(await accepted(this.host.http, origin, saved))) {
        const code = typed.trim().replace(/^.*[#?&]token=/, "") || (machine.kind === "local" ? await pairingCode(this.host.run, this.host.home) : "");
        if (!code) throw new CodeError("Run t3 pair on that machine and type its code here.");
        const token = await redeem(this.host.http, origin, code).catch((error) => {
          throw new CodeError(error instanceof Error ? error.message : String(error));
        });
        await this.host.secrets.set(machine.id, token);
      }
      this.unlink(machine.id);
      await this.link({ id: machine.id, label: machine.label, kind: machine.kind, origin, sync: true });
      this.save();
      const linked = this.machines.find((one) => one.id === machine.id);
      if (linked?.state === "expired") throw new Error(linked.problem);
      return "connected";
    } catch (error) {
      this.failed.set(machine.id, (error instanceof Error && error.message) || "Ardia couldn't connect to T3 Code. Try again.");
      return error instanceof CodeError ? "code" : "failed";
    } finally {
      this.busy.delete(machine.id);
      this.changed();
    }
  }

  private async unreachable(machine: Machine): Promise<string> {
    if (await identify(this.host.http, machine.origin)) return "A different T3 Code answers there now. Choose Look again.";
    if (machine.kind === "local") return "T3 Code isn't running on this computer. Open it, then choose Connect.";
    return `${machine.label} isn't answering at ${machine.origin.replace(/^https?:\/\//, "")}. Open T3 Code there, then choose Connect.`;
  }

  note(machine: Machine & { state?: State; problem?: string }): string {
    if (this.busy.has(machine.id)) return "Connecting…";
    return this.failed.get(machine.id) || machine.problem || "";
  }

  private unlink(id: string): void {
    const machine = this.machines.find((one) => one.id === id);
    machine?.feed?.stop();
    machine?.helper?.stop();
    this.machines = this.machines.filter((one) => one.id !== id);
  }

  async remove(id: string): Promise<void> {
    this.unlink(id);
    this.failed.delete(id);
    await this.host.secrets.remove(id).catch(() => {});
    this.save();
  }

  setSync(id: string, sync: boolean): void {
    this.machines = this.machines.map((machine) => (machine.id === id ? Object.assign(machine, { sync }) : machine));
    this.save();
  }

  setOn(on: boolean): void {
    this.on = on;
    this.save();
  }

  setSpace(space: string): void {
    this.space = space;
    this.save();
  }

  setShown(section: Section, show: boolean): void {
    this.hidden = show ? this.hidden.filter((one) => one !== section) : [...this.hidden, section];
    this.save();
  }

  setCloseArchives(closeArchives: boolean): void {
    this.closeArchives = closeArchives;
    this.save();
  }

  syncNow(): void {
    void this.repaint();
    this.publish();
  }

  async newThread(): Promise<void> {
    const machine = this.machines.find((one) => one.kind === "local" && one.helper) ?? this.machines.find((one) => one.helper);
    if (!machine) {
      this.setPanel(true);
      return this.host.notify("Connect T3 Code first", "Choose a machine in the side panel.");
    }
    await this.host.open(`${this.base(machine)}/?ardia=1`);
  }
}
