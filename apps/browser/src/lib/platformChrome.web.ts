import type { WindowButtonStyle } from "./platformChrome.ts";

export type { PopUpChrome, WindowButtonStyle, WindowChrome } from "./platformChrome.ts";
export { ADVANCED_PANE_SYMBOL, NAVIGATION_GLYPH_WEIGHT, POP_UP_CHROME, WINDOW_CHROME } from "./platformChrome.ts";

export const WINDOW_BUTTON_STYLES: readonly WindowButtonStyle[] = [];
export const applyWindowButtonStyle = (_style: WindowButtonStyle): boolean => false;

export const PANEL_FIELD_LIFT = -3;

export const REFRESH_ARROW_RING_OFFSET = { x: 0.45, y: 0.6 } as const;
