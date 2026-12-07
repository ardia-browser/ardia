import { haptics } from "../../state/app/haptics";
import { hideArchiveCard } from "../../state/browse/archiveCard";
import { closeAllFromDeck, openTab, showDeck, useBrowse } from "../../state/browse/store";
import { sendDeckCommand } from "../../state/browse/deckCommands";
import { showToast } from "../../state/toasts/store";
import { lastClosedGroup, moveTabToSpace, reopenClosedGroup, returnTabToSpace, useTabs } from "../../state/tabs/store";
import type { BrowserTab } from "../../state/tabs/tabModels";

export const UNDO = "Undo";

export const closedTabsTitle = (count: number) => (count === 1 ? "Closed 1 Tab" : `Closed ${count} Tabs`);

export const movedToSpaceTitle = (space: string) => `Moved to ${space}`;

export function closeAllWithUndo(focused: string | null = null) {
  const before = useTabs.getState().undo;
  const fromDeck = useBrowse.getState().surface === "deck";
  hideArchiveCard();
  haptics.press();
  closeAllFromDeck();
  if (useTabs.getState().undo === before) return;
  const closed = lastClosedGroup();
  showToast({
    key: "deckClosedAll",
    title: closedTabsTitle(closed.length),
    icon: "checkmark",
    action: {
      label: UNDO,
      run: () => {
        const tab = reopenClosedGroup(closed);
        if (!tab) return;
        if (!fromDeck) {
          openTab(tab.id);
          return;
        }
        sendDeckCommand({ kind: "focus", tabId: focused && closed.includes(focused) ? focused : tab.id, animated: false });
        if (useBrowse.getState().surface !== "deck") void showDeck();
      },
    },
  });
}

export function moveToSpaceWithUndo(tab: BrowserTab, space: { syncId: string; name: string }) {
  const wasSelected = useTabs.getState().selectedId === tab.id;
  const from = tab.profileSyncId;
  moveTabToSpace(tab.id, space.syncId);
  if (useTabs.getState().open.find((open) => open.id === tab.id)?.profileSyncId !== space.syncId) return;
  haptics.tap();
  showToast({ key: `deckMoved:${tab.id}`, title: movedToSpaceTitle(space.name), icon: "checkmark", action: {
      label: UNDO,
      run: () => {
        returnTabToSpace(tab.id, from, wasSelected);
        sendDeckCommand({ kind: "focus", tabId: tab.id, animated: true });
      },
    },
  });
}
