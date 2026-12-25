import { active, activeChanged, closed, list, opened, updated } from "ardia/tabs";
import { command, notify } from "ardia/chrome";
import { commandOf } from "./claims.ts";
import { looksLikePdfUrl } from "./detect.ts";
import { claimKeys, clearLeftovers, openPicked, registry, watcher, openBlank } from "./host.ts";

type TabEvent = { id: string; url?: string | null; loading?: boolean } | null;

const docs = registry();
const tabs = watcher();

function tell(body: string): void {
  try {
    void Promise.resolve(notify("Darkline PDF", body)).catch(() => {});
  } catch {
    return;
  }
}

function track(tab: TabEvent): void {
  if (!tab || !tab.id) return;
  void tabs.consider({ id: tab.id, url: tab.url ?? null, loading: !!tab.loading });
}

async function openFiles(): Promise<void> {
  await openPicked(null).catch(() => tell("Couldn't open that PDF."));
}

async function toggleOriginal(): Promise<void> {
  const tabId = docs.activeTabId ?? active()?.id ?? null;
  if (!tabId) return;
  const result = await tabs.toggleOriginal(tabId);
  if (result === null) tell("This tab isn't showing a PDF.");
}

function wire(): void {
  const holder = globalThis as unknown as { __darklinePdfWired?: boolean };
  if (holder.__darklinePdfWired) return;
  holder.__darklinePdfWired = true;
  void clearLeftovers();
  docs.activeTabId = active()?.id ?? null;
  opened.on((tab: TabEvent) => track(tab));
  updated.on((tab: TabEvent) => track(tab));
  activeChanged.on((tab: TabEvent) => {
    docs.activeTabId = tab?.id ?? null;
    claimKeys();
    track(tab);
  });
  closed.on((tab: { id: string }) => {
    if (docs.activeTabId === tab.id) docs.activeTabId = null;
    claimKeys();
    void tabs.closed(tab.id);
  });
  command.on((event: { command: string }) => {
    const name = commandOf(event.command);
    if (!name.startsWith("pdf-viewer.")) return;
    if (name === "pdf-viewer.openFile") {
      void openFiles();
      return;
    }
    if (name === "pdf-viewer.newBlank") {
      void openBlank();
      return;
    }
    if (name === "pdf-viewer.toggleOriginal") {
      void toggleOriginal();
      return;
    }
    const tabId = docs.activeTabId ?? active()?.id ?? null;
    void docs.run(tabId, name).then((handled) => {
      if (!handled) tell("Open a PDF to use this command.");
    });
  });
  const open = list() as Array<NonNullable<TabEvent>>;
  const sure = (tab: NonNullable<TabEvent>) => looksLikePdfUrl(tab.url ?? "");
  for (const tab of [...open.filter(sure), ...open.filter((tab) => !sure(tab))]) track(tab);
}

wire();
