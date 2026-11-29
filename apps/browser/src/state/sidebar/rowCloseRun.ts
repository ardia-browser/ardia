import type { GestureResponderEvent } from "react-native";
import { useBrowser } from "../browser/store";
import { lastTabOfWindow } from "../omnibox/newTabBarPolicy";
import { closeKind } from "../tabs/tabs";
import { consentToken } from "../telemetry/client";
import { noteRowCloseRun } from "../telemetry/tabPresses";
import { pressTabClose } from "./closeControl";
import { DOUBLE_CLICK_MS, near, pressPoint, type TabPress } from "./heldTabPress";
import { rowRunMouse } from "./rowDoubleClick";

export type RunPress = { plain: boolean; button?: number; pageX?: number; pageY?: number };

export type RowRunMouse = {
  bodyPress: (press: GestureResponderEvent) => number | null;
  plainRelease: (release: GestureResponderEvent) => boolean;
  inRow: (release: GestureResponderEvent) => boolean;
  endsPress: (click: GestureResponderEvent, press: number) => boolean;
  onPress: ((press: RunPress) => void) | null;
};

type RowPoint = { windowId: string; tabId: string; at: TabPress["at"] };

let lastClose: (RowPoint & { endedAt: number }) | null = null;
let runPress: (RowPoint & { press: number }) | null = null;

const tabOf = (tabId: string) => useBrowser.getState().tabs[tabId];

function closeRow(row: RowPoint) {
  const s = useBrowser.getState();
  if (!s.tabs[row.tabId]) return;
  const closes = closeKind(s, row.tabId) === "close";
  pressTabClose(row.tabId);
  lastClose = closes && !tabOf(row.tabId) ? { ...row, endedAt: performance.now() } : null;
}

export const endRun = () => void (lastClose = null);

export function endRunOnStray({ plain, button, pageX = NaN, pageY = NaN }: RunPress) {
  if (!plain || button !== 0 || !near(lastClose?.at ?? null, { x: pageX, y: pageY })) endRun();
}

if (rowRunMouse) rowRunMouse.onPress = endRunOnStray;

export const pressRowClose = (windowId: string, tabId: string, press: GestureResponderEvent) => closeRow({ windowId, tabId, at: pressPoint(press) });

function closesOnlyItself({ windowId, tabId }: RowPoint) {
  const s = useBrowser.getState();
  return s.tabs[tabId]?.windowId === windowId && closeKind(s, tabId) === "close" && !lastTabOfWindow(s, tabId);
}

function followsClose(row: RowPoint) {
  const last = lastClose;
  return !!last && last.windowId === row.windowId && performance.now() - last.endedAt < DOUBLE_CLICK_MS && near(last.at, row.at);
}

export function takeRunClick(windowId: string, tabId: string, click: GestureResponderEvent, mouse: RowRunMouse | null = rowRunMouse) {
  const row = runPress;
  runPress = null;
  return !!mouse && row?.windowId === windowId && row.tabId === tabId && mouse.endsPress(click, row.press);
}

const keepsThroughScroll = (e: GestureResponderEvent) => (e.nativeEvent as { type?: string }).type !== "scroll";

export function rowCloseRun(windowId: string, tabId: string, mouse: RowRunMouse | null = rowRunMouse) {
  if (!mouse) return null;
  return {
    onStartShouldSetResponderCapture(e: GestureResponderEvent) {
      const row = { windowId, tabId, at: pressPoint(e) };
      const press = mouse.bodyPress(e);
      const joins = press !== null && followsClose(row) && closesOnlyItself(row);
      runPress = joins ? { ...row, press } : null;
      return joins;
    },
    onResponderTerminationRequest: keepsThroughScroll,
    onResponderTerminate: endRun,
    onResponderRelease(e: GestureResponderEvent) {
      const row = runPress;
      if (!row || !mouse.plainRelease(e) || !near(row.at, pressPoint(e))) return endRun();
      if (!mouse.inRow(e)) return;
      const consent = consentToken();
      setTimeout(() => {
        if (!closesOnlyItself(row)) return;
        closeRow(row);
        if (!tabOf(tabId)) void noteRowCloseRun(consent);
      }, 0);
    },
  };
}
