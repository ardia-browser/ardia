import { SECTIONS, TITLES, verbFor } from "./threads.ts";
import type { Section, Verb } from "./threads.ts";

export type Tab = { id: string; url: string; title: string; groupId: string | null; windowId: string; active: boolean; order: number | null; lastActiveAt: number; asleep?: boolean };
export type Wanted = { key: string; title: string; url: string; section: Section; needs: boolean; action?: true };
export type Folder = { id: string; title: string; parentId: string | null; pinned: boolean; collapsed: boolean };
export type Restore = {
  windowId: string;
  profile: string;
  tabs: Array<{ url: string; title: string; customTitle: string; homeUrl: string; groupId: string }>;
  groups: Array<{ id: string; title: string; collapsed: boolean; pinned: boolean }>;
};
export type Port = {
  tabs: () => Tab[];
  window: (space: string, last: string | null) => string | null;
  hasWindow: (id: string) => boolean;
  restore: (layout: Restore) => Promise<{ tabIds: string[]; groupIds: Array<string | null> }>;
  apply: (ops: object[]) => Promise<unknown>;
  folders: () => Promise<Folder[]>;
  remove: (ids: string[]) => Promise<unknown>;
  buttons: (ids: string[]) => void;
  press: () => void;
  act: (key: string, verb: Verb) => Promise<unknown>;
  save: (placed: Saved) => void;
  problem: (text: string) => void;
  activate: (id: string) => Promise<unknown>;
  navigate: (id: string, url: string) => Promise<unknown>;
  cleaned: (lastActiveAt: number) => boolean;
  later: (work: () => void, ms: number) => void;
};
type Placed = { key: string; section: Section | null; title: string; needs: boolean; windowId: string; lastActiveAt: number };
export type Saved = { window: string | null; groups: Array<[Section, string]>; tabs: Array<[string, Placed]>; folded?: Array<[Section, boolean]> };

const FOLDED: Section[] = ["snoozed", "settled"];
const NEEDS_ICON = "symbol:exclamationmark.bubble.fill";
const ACTION_ICON = "symbol:ellipsis";
const ECHO_MS = 1500;
const BURST_MS = 400;
const SETTLE_MS = 400;
const samePage = (a: string, b: string): boolean => a.split(/[?#]/)[0] === b.split(/[?#]/)[0];

export class Sidebar {
  on = false;
  space = "";
  closeArchives = true;
  private readonly port: Port;
  private wanted = new Map<string, Wanted>();
  private readonly placed = new Map<string, Placed>();
  private readonly groups = new Map<Section, string>();
  private readonly folded = new Map<Section, boolean>(FOLDED.map((section) => [section, true]));
  private readonly pending = new Map<string, Section>();
  private readonly closing = new Set<string>();
  private readonly archived = new Map<string, string>();
  private burst: Placed[] = [];
  private window: string | null = null;
  private running = false;
  private again = false;
  private ready = false;
  private checking = false;
  private pressed = false;

  constructor(port: Port, saved: Saved | null) {
    this.port = port;
    this.window = saved?.window ?? null;
    for (const [section, id] of saved?.groups ?? []) this.groups.set(section, id);
    for (const [section, folded] of saved?.folded ?? []) this.folded.set(section, folded);
    for (const [id, tab] of saved?.tabs ?? []) this.placed.set(id, { ...tab, section: null });
  }

  want(wanted: Wanted[]): void {
    this.wanted = new Map(wanted.map((row) => [row.key, row]));
    this.ready = true;
    for (const [key, from] of [...this.pending]) if (this.wanted.get(key)?.section !== from) this.pending.delete(key);
    void this.sync();
  }

  pause(): void {
    this.ready = false;
  }

  tabMoved(tab: Tab | null = null): void {
    if (tab?.active) this.follow(tab);
    if (!this.running) this.inspect();
    else this.again = true;
    if (this.checking || (tab && !this.placed.has(tab.id))) return;
    this.checking = true;
    this.port.later(() => {
      this.checking = false;
      void this.sync();
    }, SETTLE_MS);
  }

  private follow(tab: Tab): void {
    const own = this.wanted.get(this.placed.get(tab.id)?.key ?? "");
    if (own?.action) return this.press(tab);
    this.pressed = false;
    if (!own || samePage(tab.url, own.url)) return;
    const other = [...this.wanted.values()].find((row) => samePage(row.url, tab.url));
    const to = other && [...this.placed].find(([, placed]) => placed.key === other.key)?.[0];
    if (!to) return;
    void this.port.activate(to);
    void this.port.navigate(tab.id, own.url);
  }

  private press(tab: Tab): void {
    if (this.pressed) return;
    this.pressed = true;
    const last = this.port
      .tabs()
      .filter((one) => one.windowId === tab.windowId && one.id !== tab.id)
      .sort((a, b) => b.lastActiveAt - a.lastActiveAt)[0];
    if (last) void this.port.activate(last.id);
    this.port.press();
  }

  tabOpened(tab: Tab): void {
    for (const [key, url] of this.archived) {
      if (!samePage(tab.url, url)) continue;
      this.archived.delete(key);
      void this.act(key, "unarchive");
    }
  }

  tabClosed(id: string): void {
    const tab = this.placed.get(id);
    this.placed.delete(id);
    if (this.closing.delete(id) || !tab) return;
    if (this.wanted.get(tab.key)?.action) return void this.sync();
    const from = this.wanted.get(tab.key)?.section;
    if (from) this.hold(tab.key, from);
    this.burst.push(tab);
    if (this.burst.length > 1) return;
    this.port.later(() => {
      const [only, ...more] = this.burst;
      for (const tab of this.burst) this.pending.delete(tab.key);
      this.burst = [];
      const row = this.wanted.get(only.key);
      if (this.on && this.closeArchives && !more.length && row && this.port.hasWindow(only.windowId) && !this.port.cleaned(only.lastActiveAt)) {
        this.archived.set(only.key, row.url);
        this.hold(only.key, row.section);
        void this.act(only.key, "archive").then((done) => {
          if (!done) this.archived.delete(only.key);
        });
      } else void this.sync();
    }, BURST_MS);
  }

  private hold(key: string, from: Section): void {
    this.pending.set(key, from);
  }

  private async act(key: string, verb: Verb): Promise<boolean> {
    let done = true;
    try {
      await this.port.act(key, verb);
    } catch (error) {
      done = false;
      this.pending.delete(key);
      this.port.problem(error instanceof Error ? error.message : String(error));
    }
    if (done) {
      this.port.later(() => {
        this.pending.delete(key);
        void this.sync();
      }, ECHO_MS);
    } else void this.sync();
    return done;
  }

  private inspect(): void {
    if (this.drags()) void this.sync();
  }

  private drags(): boolean {
    let stray = false;
    for (const tab of this.port.tabs()) {
      const placed = this.placed.get(tab.id);
      if (!placed?.section || !this.on) continue;
      placed.windowId = tab.windowId;
      placed.lastActiveAt = tab.lastActiveAt;
      if (tab.groupId === this.groups.get(placed.section)) continue;
      const to = tab.groupId === null ? undefined : SECTIONS.find((section) => this.groups.get(section) === tab.groupId);
      const verb = to && !this.wanted.get(placed.key)?.action && verbFor(placed.section, to);
      if (to && verb) {
        this.hold(placed.key, placed.section);
        placed.section = to;
        void this.act(placed.key, verb);
      } else stray = true;
    }
    return stray;
  }

  async sync(): Promise<void> {
    if (!this.ready) return;
    if (this.running) {
      this.again = true;
      return;
    }
    this.running = true;
    try {
      let rounds = 0;
      do {
        this.again = false;
        await this.round();
      } while (this.again && ++rounds < 5);
      this.port.problem("");
    } catch (error) {
      this.port.problem(error instanceof Error ? error.message : String(error));
    } finally {
      this.running = false;
      this.remember();
    }
    this.inspect();
  }

  private remember(): void {
    this.port.save({ window: this.window, groups: [...this.groups], tabs: [...this.placed], folded: [...this.folded] });
  }

  private alive(tabs: Tab[], section: Section): string | null {
    const id = this.groups.get(section);
    return id && tabs.some((tab) => tab.groupId === id) ? id : null;
  }

  private async round(): Promise<void> {
    this.drags();
    const rowsWanted = this.on ? [...this.wanted.values()] : [];
    let tabs = this.port.tabs();
    const known = new Set(tabs.map((tab) => tab.id));
    for (const id of [...this.placed.keys()]) if (!known.has(id)) this.placed.delete(id);

    const taken = new Map<string, string>();
    for (const [id, tab] of this.placed) {
      if (this.on && this.wanted.has(tab.key) && !taken.has(tab.key)) taken.set(tab.key, id);
    }
    const gone: string[] = [];
    for (const [id, tab] of [...this.placed]) {
      if (taken.get(tab.key) === id || this.pending.has(tab.key) || tabs.find((one) => one.id === id)?.active) continue;
      this.closing.add(id);
      this.placed.delete(id);
      gone.push(id);
    }
    if (gone.length) await this.port.remove(gone);
    if (!this.on) return;
    this.window = this.port.window(this.space, this.window);
    if (!this.window) return;

    const adopted = new Set<string | null>();
    for (const row of rowsWanted) {
      if (taken.has(row.key)) continue;
      const own = tabs.find((tab) => !this.placed.has(tab.id) && tab.windowId === this.window && samePage(tab.url, row.url));
      if (!own) continue;
      taken.set(row.key, own.id);
      this.placed.set(own.id, { key: row.key, section: null, title: "", needs: false, windowId: own.windowId, lastActiveAt: own.lastActiveAt });
      adopted.add(own.groupId);
    }
    if (adopted.size) {
      const folders = (await this.port.folders()).filter((folder) => adopted.has(folder.id));
      for (const section of SECTIONS) {
        const folder = !this.alive(tabs, section) && folders.find((one) => one.title === TITLES[section]);
        if (folder) this.groups.set(section, folder.id);
      }
    }

    const ours = new Set(this.groups.values());
    const copies = tabs.filter((tab) => tab.windowId === this.window && !this.placed.has(tab.id) && !tab.active && ours.has(tab.groupId ?? "") && rowsWanted.some((row) => samePage(row.url, tab.url)));
    if (copies.length) await this.port.remove(copies.map((tab) => tab.id));

    for (const section of SECTIONS) {
      const missing = rowsWanted.filter((row) => row.section === section && !taken.has(row.key) && !this.pending.has(row.key));
      if (!missing.length) continue;
      const group = this.alive(this.port.tabs(), section);
      const result = await this.port.restore({
        windowId: this.window,
        profile: this.space,
        tabs: missing.map((row) => ({ url: row.url, title: row.title, customTitle: row.title, homeUrl: row.url, groupId: section })),
        groups: [{ id: section, title: TITLES[section], collapsed: !!group || this.folded.get(section) === true, pinned: true }],
      });
      missing.forEach((row, at) => {
        const id = result.tabIds[at];
        if (!id) return;
        taken.set(row.key, id);
        this.placed.set(id, { key: row.key, section: group ? null : section, title: row.title, needs: false, windowId: this.window!, lastActiveAt: Infinity });
      });
      if (!group && result.groupIds[0]) this.groups.set(section, result.groupIds[0]);
    }

    tabs = this.port.tabs();
    const byId = new Map(tabs.map((tab) => [tab.id, tab]));
    const ops: object[] = [];
    const moved: Array<[string, Section]> = [];
    let folders: Folder[] | null = null;
    for (const section of SECTIONS) {
      const group = this.alive(tabs, section);
      const ids = rowsWanted
        .filter((row) => row.section === section && !this.pending.has(row.key))
        .map((row) => taken.get(row.key))
        .filter((id): id is string => !!id && byId.has(id) && (!group || byId.get(id)!.groupId !== group));
      if (!ids.length) continue;
      for (const id of ids) moved.push([id, section]);
      if (group) {
        const order = rowsWanted.filter((row) => row.section === section).map((row) => taken.get(row.key)!);
        const moves = this.inserts(ids, order, tabs.filter((tab) => tab.groupId === group));
        folders ??= await this.port.folders();
        const closed = folders.find((folder) => folder.id === group)?.collapsed;
        const fold = (collapsed: boolean) => (closed ? [{ op: "group.update", group, collapsed }] : []);
        ops.push(...fold(false), ...moves, ...fold(true));
      }
      else ops.push({ op: "group.create", tabs: ids, name: TITLES[section], pinned: true, collapsed: this.folded.get(section) === true });
    }
    for (const row of rowsWanted) {
      const id = taken.get(row.key);
      const placed = id && this.placed.get(id);
      if (!id || !placed || !byId.has(id)) continue;
      if (placed.title !== row.title) ops.push({ op: "tab.rename", tab: id, title: row.title });
      if (placed.needs !== row.needs) ops.push({ op: "tab.icon", tab: id, icon: row.needs ? (row.action ? ACTION_ICON : NEEDS_ICON) : null });
    }
    if (ops.length) {
      await this.port.apply(ops);
      tabs = this.port.tabs();
      for (const [id, section] of moved) {
        const group = tabs.find((tab) => tab.id === id)?.groupId;
        const placed = this.placed.get(id);
        if (!group || !placed) continue;
        this.groups.set(section, group);
        placed.section = section;
      }
      for (const row of rowsWanted) {
        const placed = this.placed.get(taken.get(row.key) ?? "");
        if (placed) Object.assign(placed, { title: row.title, needs: row.needs });
      }
    }
    for (const row of rowsWanted) {
      const placed = this.placed.get(taken.get(row.key) ?? "");
      if (placed && !placed.section && !this.pending.has(row.key)) placed.section = row.section;
    }
    const action = rowsWanted.find((row) => row.action);
    this.port.buttons(action ? this.port.tabs().filter((tab) => samePage(tab.url, action.url)).map((tab) => tab.id) : []);
    await this.arrange();
  }

  private inserts(ids: string[], order: string[], members: Tab[]): object[] {
    const there = new Set(members.map((tab) => tab.id));
    const moving = new Set(ids);
    const last = members.reduce((a, b) => ((a.order ?? 0) > (b.order ?? 0) ? a : b)).id;
    const ops: Array<{ op: string; tabs: string[]; before?: string; after?: string }> = [];
    order.forEach((id, at) => {
      if (!moving.has(id)) return;
      const before = order.slice(at + 1).find((other) => there.has(other));
      const run = ops.at(-1);
      if (run && run.before === before) run.tabs.push(id);
      else ops.push({ op: "tab.move", tabs: [id], ...(before ? { before } : { after: last }) });
    });
    return ops;
  }

  private async arrange(): Promise<void> {
    const own = new Map([...this.groups].map(([section, id]) => [id, section]));
    const folders = (await this.port.folders()).filter((folder) => own.has(folder.id));
    for (const folder of folders) this.folded.set(own.get(folder.id)!, folder.collapsed);
    const loose = folders.filter((folder) => folder.parentId || !folder.pinned);
    if (loose.length) await this.port.apply(loose.map(({ id }) => ({ op: "group.move", group: id, parent: null, pinned: true })));
    const tabs = this.port.tabs();
    const top = (id: string) => Math.min(...tabs.filter((tab) => tab.groupId === id).map((tab) => tab.order ?? 0));
    const ids = SECTIONS.map((section) => this.alive(tabs, section)).filter((id): id is string => id !== null);
    const sorted = ids.every((id, at) => at === 0 || top(ids[at - 1]) < top(id));
    if (!sorted) await this.port.apply(ids.slice(1).map((id, at) => ({ op: "group.move", group: id, after: ids[at] })));
  }
}
