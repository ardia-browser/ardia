import { webviews } from "../../platform/webviews";
import { useBrowser, type BrowserState } from "../browser/store";
import { inPinnedContainer, plural, viewTabIds } from "../browser/model";
import { showToast } from "../app/toasts";
import { tabEngine } from "../engines/engines";
import { withSharedFamily } from "../pins/pinShare";
import { noteTabsSleptFromMenu, type MenuSleepSource } from "../telemetry/tabSleepCounts";
import { keptAwakeReason, onlyAutomaticProtections, type KeptAwakeReason } from "./sleepRefusals";
import type { ConsentToken } from "../telemetry/choice";
import { splitOf, splitTabIdsOf, withPinnedPanes } from "../splits/splits";
import { inUse } from "./loadedTabBudget";
import { hasLoadedPage } from "./pageSession";
import { shownTabIds } from "./shownTabs";
import { isSleeping, noteSleptByHand } from "./sleepingTabs";

function visibleWith(s: BrowserState, id: string): boolean {
  const shown = shownTabIds(s);
  const family = withSharedFamily(s, withPinnedPanes(s, [id]));
  return family.some((x) => shown.has(x) || (splitTabIdsOf(splitOf(s, x)) ?? []).some((pane) => shown.has(pane)));
}

export function canSleep(s: BrowserState, id: string): boolean {
  const t = s.tabs[id];
  return !!t && hasLoadedPage(t) && webviews.has(id) && !isSleeping(id) && tabEngine(s, id) === "chromium" && !visibleWith(s, id);
}

type MenuSleep = { outcome: string; keptBy?: KeptAwakeReason; pastAutomatic?: boolean };

export async function sleepAsked(id: string, stillWanted: () => boolean = () => true): Promise<MenuSleep> {
  const result = await sleepAskedOnce(id, stillWanted);
  if (result.outcome === "asleep") noteSleptByHand(id);
  return result;
}

async function sleepAskedOnce(id: string, stillWanted: () => boolean): Promise<MenuSleep> {
  const s = useBrowser.getState();
  if (!s.tabs[id]) return { outcome: "gone" };
  if (visibleWith(s, id)) return { outcome: "shown" };
  const view = webviews.get(id);
  if (!view) return { outcome: "already" };
  if (inUse(s, id)) return { outcome: "kept", keptBy: "playingOrSharing" };
  if (!stillWanted()) return { outcome: "dropped" };
  const keptBy = await view.sleepIfHidden(0).catch(() => [-1]);
  if (!keptBy.length) return { outcome: "asleep" };
  if (!onlyAutomaticProtections(keptBy)) return { outcome: "kept", keptBy: keptAwakeReason(keptBy) };
  const after = useBrowser.getState();
  if (!after.tabs[id] || webviews.get(id) !== view) return { outcome: "gone" };
  if (visibleWith(after, id)) return { outcome: "shown" };
  if (inUse(after, id)) return { outcome: "kept", keptBy: "playingOrSharing" };
  if (!stillWanted()) return { outcome: "dropped" };
  const discarded = await view.discard().catch(() => "refused" as const);
  if (discarded === "already") return { outcome: "asleep" };
  return discarded === "discarded" ? { outcome: "asleep", pastAutomatic: true } : { outcome: "kept", keptBy: "other" };
}

export async function sleepTab(id: string, { mayWrite }: { mayWrite?: () => boolean } = {}): Promise<string> {
  const s = useBrowser.getState();
  if (!s.tabs[id]) return "gone";
  if (visibleWith(s, id)) return "shown";
  const view = webviews.get(id);
  if (inPinnedContainer(s, id)) {
    if (mayWrite && !mayWrite()) return "refused";
    s.closeTabs([id]);
    return "asleep";
  }
  const outcome = view ? await view.discard().catch(() => "refused" as const) : "already";
  if (outcome === "discarded") noteSleptByHand(id);
  return outcome === "discarded" ? "asleep" : outcome;
}

export function sleepableBackgroundTabIds(s: BrowserState, windowId: string, exceptTabId?: string): string[] {
  return viewTabIds(s, windowId).filter((id) => id !== exceptTabId && canSleep(s, id));
}

export async function sleepTabsFromMenu(ids: string[], from: MenuSleepSource, consent: ConsentToken | null, mayWrite: () => boolean = () => true) {
  const results = await Promise.all(ids.map((id) => sleepAsked(id, mayWrite)));
  noteTabsSleptFromMenu(from, results, consent);
  return results;
}

export function reportMenuSleeps(windowId: string, results: MenuSleep[]) {
  const slept = results.filter((r) => r.outcome === "asleep").length;
  const kept = results.filter((r) => r.outcome === "kept").length;
  if (useBrowser.getState().windows[windowId]) {
    if (slept > 0) showToast(windowId, `Slept ${plural(slept, "Tab")}`, kept > 0 ? `${kept} kept awake` : undefined, { icon: "moon.zzz" });
    else if (kept > 0) showToast(windowId, `${plural(kept, "Tab")} stayed awake`, undefined, { icon: "moon.zzz" });
  }
  return { slept, kept };
}

export async function sleepBackgroundTabs(
  windowId: string,
  { exceptTabId, consent = null, mayWrite }: { exceptTabId?: string; from?: "command" | "menu"; consent?: ConsentToken | null; mayWrite?: () => boolean } = {},
) {
  const s = useBrowser.getState();
  const ids = sleepableBackgroundTabIds(s, windowId, exceptTabId);
  if (!ids.length) return { slept: 0, kept: 0 };
  const results = await sleepTabsFromMenu(ids, "background", consent, mayWrite);
  return reportMenuSleeps(windowId, results);
}
