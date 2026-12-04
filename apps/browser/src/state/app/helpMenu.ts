import type { MenuItem } from "../../platform/menus";

export type HelpCommand = "keyboardShortcuts" | "releaseNotes" | "copyDiagnostics" | "reportProblem";

export const helpMenuItems = (listed: (command: HelpCommand) => MenuItem): MenuItem[] => [
  listed("keyboardShortcuts"),
  listed("releaseNotes"),
  listed("copyDiagnostics"),
  { id: "checkForUpdates", title: "Check for Updates…", symbol: "arrow.triangle.2.circlepath" },
  listed("reportProblem"),
];
