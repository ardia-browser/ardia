import type { BrowserCommand } from "./browserCommand";

export type CommandEvent = {
  command: BrowserCommand;
  arg: string | null;
  windowId: string | null;
  focusGeneration?: number | null;
  mouseButton?: MouseShortcutButton | null;
  sidebarMouseButton?: SidebarMouseButton | null;
  epoch?: string;
};

export type MouseShortcutButton = "middle" | "button4" | "button5";
export type SidebarMouseButton = "back" | "forward";
