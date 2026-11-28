import type { BrowserState } from "../browser/store";
import { innermostGroupOf } from "../groups/groupNesting";

export function keptTabsAdded(groups: BrowserState["groups"], prev: BrowserState["groups"]): { kept: number; nested: number } {
  const added = new Set<string>();
  const nested = new Set<string>();
  for (const id in groups) {
    const shown = groups[id]!.shownTabIds;
    if (!shown || shown === prev[id]?.shownTabIds) continue;
    for (const tabId of shown) {
      if (prev[id]?.shownTabIds?.includes(tabId)) continue;
      added.add(tabId);
      if (innermostGroupOf(groups, tabId)?.id !== id) nested.add(tabId);
    }
  }
  return { kept: added.size, nested: nested.size };
}

export function countKeptTabs(counts: { groupTabsKept: number; groupTabsKeptNested: number }, groups: BrowserState["groups"], prev: BrowserState["groups"]) {
  const added = keptTabsAdded(groups, prev);
  counts.groupTabsKept += added.kept;
  counts.groupTabsKeptNested += added.nested;
}
