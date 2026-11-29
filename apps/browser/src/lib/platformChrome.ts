import { TRAFFIC_LIGHTS_WIDTH, type WindowButton, type WindowButtonLayout } from "./windowButtonLayout";

export type WindowChrome = {
  leadingWidth: number;
  trailingWidth: number;
  titleBarHeight: number;
  leadingButtons: readonly WindowButton[];
  trailingButtons: readonly WindowButton[];
};

export type WindowButtonStyle = "native" | "trafficLights" | "hidden";

export type PopUpChrome = {
  indicator: "accentUpDown" | "chevronDown";
  growsToItsTitle: boolean;
};

const NATIVE_WINDOW_CHROME: WindowChrome = { leadingWidth: TRAFFIC_LIGHTS_WIDTH, trailingWidth: 0, titleBarHeight: 0, leadingButtons: [], trailingButtons: [] };
const HIDDEN_WINDOW_CHROME: WindowChrome = { leadingWidth: 0, trailingWidth: 0, titleBarHeight: 0, leadingButtons: [], trailingButtons: [] };

export const WINDOW_CHROME: WindowChrome = { ...NATIVE_WINDOW_CHROME };

export const WINDOW_BUTTON_STYLES: readonly WindowButtonStyle[] = ["native", "hidden"];

export function applyWindowButtonStyle(style: WindowButtonStyle, _layout?: WindowButtonLayout): boolean {
  const next = style === "native" ? NATIVE_WINDOW_CHROME : style === "hidden" ? HIDDEN_WINDOW_CHROME : null;
  if (!next || (WINDOW_CHROME.leadingWidth === next.leadingWidth && WINDOW_CHROME.trailingWidth === next.trailingWidth && WINDOW_CHROME.titleBarHeight === next.titleBarHeight)) return false;
  Object.assign(WINDOW_CHROME, next);
  return true;
}

export const POP_UP_CHROME: PopUpChrome = { indicator: "accentUpDown", growsToItsTitle: false };

export const ADVANCED_PANE_SYMBOL = "slider.horizontal.3";

export const PANEL_FIELD_LIFT = 0;

export const REFRESH_ARROW_RING_OFFSET = { x: -0.25, y: 1.3 } as const;
export const NAVIGATION_GLYPH_WEIGHT = "semibold" as const;
