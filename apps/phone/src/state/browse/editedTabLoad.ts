import { pageHandle, settled } from "../pages/store";
import { editedPageTabId } from "../search/store";
import { submitLands, type SubmitLands } from "../search/editing";
import { currentTabs, useTabs } from "../tabs/store";
import type { BrowserTab } from "../tabs/tabModels";
import { findTab } from "../tabs/tabsState";
import { countUsage } from "../telemetry/telemetry";

export function editLands(fromField: boolean): SubmitLands {
  const { selectedId, incognito } = useTabs.getState();
  return submitLands({ editing: editedPageTabId(), selectedId, incognito, fromField }, (id) => {
    const tab = findTab(currentTabs(), id);
    return tab ? { isPrivate: tab.isPrivate, loads: pageHandle(id) !== null } : null;
  });
}

export function loadInEditedTab(lands: SubmitLands, url: string): BrowserTab | null {
  if (lands.kind !== "editedTab") return null;
  const tab = findTab(currentTabs(), lands.tabId);
  const handle = pageHandle(lands.tabId);
  if (!tab || !handle) return null;
  void settled(() => handle.loadUrl(url), undefined);
  if (!tab.isPrivate) countUsage("address_edits_loaded_in_tab");
  return tab;
}
