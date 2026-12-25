export type TabRow = { id: string; windowId?: string; profile?: string; splitId?: string | null };

export type SplitPorts = {
  tabs(): TabRow[];
  open(url: string, options: Record<string, unknown>): Promise<string | null>;
  activate(tabId: string): Promise<unknown>;
  call(method: string, params: Record<string, unknown>): Promise<unknown>;
  openInSplit?: (url: string, options: { beside: string }) => Promise<{ tabId?: string } | null>;
  searchUrl?: (query: string) => string;
};

const MOST = 600;
const FALLBACK = "https://www.google.com/search?q=%s";

type Engine = { url?: unknown; default?: unknown };

export class SplitSearch {
  private readonly ports: SplitPorts;
  private readonly opened = new Map<string, string>();

  constructor(ports: SplitPorts) {
    this.ports = ports;
  }

  async search(tabId: string, query: string): Promise<void> {
    const url = await this.address([...query].slice(0, MOST).join(""));
    const rows = this.ports.tabs();
    const page = rows.find((row) => row.id === tabId);
    const last = rows.find((row) => row.id === this.opened.get(tabId));
    if (last && page?.splitId && last.splitId === page.splitId) {
      await this.ports.call("tabs.navigate", { tab: last.id, url });
      return;
    }
    if (this.ports.openInSplit) {
      const made = await this.ports.openInSplit(url, { beside: tabId });
      if (made?.tabId) this.opened.set(tabId, made.tabId);
      return;
    }
    const where = page ? { windowId: page.windowId, profile: page.profile } : {};
    const tab = await this.ports.open(url, { ...where, background: true, opensSplit: true });
    if (!tab) return;
    this.opened.set(tabId, tab);
    const joined = !page?.splitId && (await this.ports.call("splits.create", { tabs: [tabId, tab] }).then(() => true, () => false));
    if (!joined) await this.ports.activate(tab);
  }

  private async address(query: string): Promise<string> {
    if (this.ports.searchUrl) return this.ports.searchUrl(query);
    const engines = await this.ports.call("search.engines", {}).catch(() => null);
    const chosen = (Array.isArray(engines) ? (engines as Engine[]) : []).find((engine) => engine.default === true);
    const template = typeof chosen?.url === "string" && /^https?:/i.test(chosen.url) ? chosen.url : FALLBACK;
    const words = encodeURIComponent(query);
    return template.includes("%s") ? template.split("%s").join(words) : template + words;
  }
}
