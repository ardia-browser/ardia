import type { Tool } from "./types.ts";

export type Modifiers = { shift: boolean; control: boolean; alt: boolean; platform: boolean };
export type KeyEvent = { key: string; keyChar?: string | null; modifiers: Modifiers };

export type ViewerAction =
  | "find"
  | "findNext"
  | "findPrevious"
  | "zoomIn"
  | "zoomOut"
  | "actualSize"
  | "fitWidth"
  | "fitPage"
  | "save"
  | "saveAs"
  | "print"
  | "undo"
  | "redo"
  | "copy"
  | "copyMarkdown"
  | "selectAll"
  | "back"
  | "forward"
  | "nextPage"
  | "previousPage"
  | "screenDown"
  | "screenUp"
  | "firstPage"
  | "lastPage"
  | "toggleSidebar"
  | "toggleReadMode"
  | "deleteSelection"
  | "duplicate"
  | "bringToFront"
  | "sendToBack"
  | "toggleLock"
  | "shortcuts";

export type Command = { id: string; label: string; group: "tools" | "edit" | "view"; keys: string[]; action: ViewerAction | { tool: Tool } };
export type Bindings = Record<string, string[]>;

const tool = (id: Tool, label: string, keys: string[]): Command => ({ id: `tool.${id}`, label, group: "tools", keys, action: { tool: id } });
const act = (action: ViewerAction, label: string, group: "edit" | "view" | "tools", keys: string[]): Command => ({ id: action, label, group, keys, action });

export const COMMANDS: readonly Command[] = [
  tool("select", "Select", ["1", "v"]),
  tool("hand", "Hand", ["h"]),
  tool("rect", "Rectangle", ["2", "r"]),
  tool("diamond", "Diamond", ["3", "d"]),
  tool("ellipse", "Ellipse", ["4", "o"]),
  tool("arrow", "Arrow", ["5", "a"]),
  tool("line", "Line", ["6", "l"]),
  tool("polygon", "Polygon", []),
  tool("ink", "Draw", ["7", "p"]),
  tool("marker", "Marker", []),
  tool("text", "Text", ["8", "t"]),
  tool("image", "Image", ["9"]),
  tool("eraser", "Eraser", ["0", "e"]),
  tool("highlight", "Highlight", ["m"]),
  tool("underline", "Underline", ["u"]),
  tool("strikeout", "Strikethrough", ["k"]),
  tool("note", "Note", ["n"]),
  tool("signature", "Sign", ["g"]),
  tool("redact", "Redact", ["b"]),
  act("toggleLock", "Keep Tool Active", "tools", ["q"]),
  act("undo", "Undo", "edit", ["mod+z"]),
  act("redo", "Redo", "edit", ["shift+mod+z", "mod+y"]),
  act("copy", "Copy", "edit", ["mod+c"]),
  act("copyMarkdown", "Copy as Markdown", "edit", ["alt+mod+c"]),
  act("selectAll", "Select All Text", "edit", ["mod+a"]),
  act("deleteSelection", "Delete", "edit", ["backspace", "delete"]),
  act("duplicate", "Duplicate", "edit", ["mod+d"]),
  act("bringToFront", "Bring to Front", "edit", ["]"]),
  act("sendToBack", "Send to Back", "edit", ["["]),
  act("save", "Save", "edit", ["mod+s"]),
  act("saveAs", "Save a Copy", "edit", ["shift+mod+s"]),
  act("print", "Print", "edit", ["mod+p"]),
  act("zoomIn", "Zoom In", "view", ["mod+="]),
  act("zoomOut", "Zoom Out", "view", ["mod+-"]),
  act("actualSize", "Actual Size", "view", ["mod+0"]),
  act("fitPage", "Fit Page", "view", ["shift+1"]),
  act("fitWidth", "Fit Width", "view", ["shift+2"]),
  act("find", "Find", "view", ["mod+f"]),
  act("findNext", "Next Match", "view", ["mod+g"]),
  act("findPrevious", "Previous Match", "view", ["shift+mod+g"]),
  act("back", "Go Back", "view", ["alt+left"]),
  act("forward", "Go Forward", "view", ["alt+right"]),
  act("nextPage", "Next Page", "view", ["right"]),
  act("previousPage", "Previous Page", "view", ["left"]),
  act("screenDown", "Scroll Down", "view", ["space", "pagedown"]),
  act("screenUp", "Scroll Up", "view", ["shift+space", "pageup"]),
  act("firstPage", "First Page", "view", ["home", "mod+up"]),
  act("lastPage", "Last Page", "view", ["end", "mod+down"]),
  act("toggleSidebar", "Show Sidebar", "view", ["alt+mod+s"]),
  act("toggleReadMode", "Read Mode", "view", ["alt+mod+r"]),
  act("shortcuts", "Keyboard Shortcuts", "view", ["shift+/"]),
];

const KEY_ALIASES: Record<string, string> = {
  arrowleft: "left",
  arrowright: "right",
  arrowup: "up",
  arrowdown: "down",
  esc: "escape",
  " ": "space",
  spacebar: "space",
  plus: "=",
  "+": "=",
  minus: "-",
  equal: "=",
  page_up: "pageup",
  page_down: "pagedown",
  del: "delete",
  return: "enter",
};

const SHIFTED: Record<string, string> = { "!": "1", "@": "2", "#": "3", $: "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0", "?": "/", _: "-", ":": ";", '"': "'", "<": ",", ">": ".", "{": "[", "}": "]", "|": "\\", "~": "`" };
const NAMES: Record<string, string> = { left: "←", right: "→", up: "↑", down: "↓", backspace: "⌫", delete: "⌦", space: "Space", pageup: "Page Up", pagedown: "Page Down", home: "Home", end: "End", enter: "↩", tab: "Tab", escape: "Esc", "-": "−" };
const MODIFIER_KEYS = new Set(["shift", "control", "ctrl", "alt", "option", "platform", "cmd", "command", "meta", "super", "win", "function", "fn", "capslock"]);
const RESERVED = new Set(["escape", "tab", "enter"]);

const own = (table: Record<string, string>, key: string): string | undefined => (Object.prototype.hasOwnProperty.call(table, key) ? table[key] : undefined);

export function normalizeKey(key: string): string {
  const lower = key.toLowerCase();
  return own(KEY_ALIASES, lower) ?? lower;
}

export function chordOf(event: KeyEvent, mac: boolean): string | null {
  const raw = event.keyChar === "?" ? "?" : event.key.toLowerCase();
  const base = own(SHIFTED, raw);
  const key = base ?? normalizeKey(raw);
  if (!key || MODIFIER_KEYS.has(key)) return null;
  const m = event.modifiers;
  const mod = mac ? m.platform : m.control;
  const other = mac ? m.control : m.platform;
  const parts: string[] = [];
  if (other) parts.push(mac ? "ctrl" : "win");
  if (m.alt) parts.push("alt");
  if ((m.shift || base !== undefined) && !(key === "=" && mod)) parts.push("shift");
  if (mod) parts.push("mod");
  parts.push(key);
  return parts.join("+");
}

function keyOf(chord: string): { mods: string[]; key: string } {
  const parts = chord.split("+");
  return { mods: parts.slice(0, -1), key: parts[parts.length - 1] };
}

export function isBareKey(chord: string): boolean {
  return !keyOf(chord).mods.some((part) => part !== "shift");
}

export function validChord(chord: unknown): chord is string {
  if (typeof chord !== "string" || chord.length > 32) return false;
  const { mods, key } = keyOf(chord);
  return key.length > 0 && !RESERVED.has(key) && mods.every((part) => ["ctrl", "win", "alt", "shift", "mod"].includes(part));
}

export function keysFor(command: Command, bindings: Bindings): string[] {
  return Object.prototype.hasOwnProperty.call(bindings, command.id) ? bindings[command.id] : command.keys;
}

export function commandFor(chord: string, bindings: Bindings): Command | null {
  return COMMANDS.find((command) => keysFor(command, bindings).includes(chord)) ?? null;
}

export function chordLabel(chord: string, mac: boolean): string {
  if (chord === "shift+/") return "?";
  const { mods, key } = keyOf(chord);
  const name = own(NAMES, key) ?? (key.length === 1 ? key.toUpperCase() : key.charAt(0).toUpperCase() + key.slice(1));
  if (mac) {
    const glyph = (part: string, sign: string) => (mods.includes(part) ? sign : "");
    return `${glyph("ctrl", "⌃")}${glyph("alt", "⌥")}${glyph("shift", "⇧")}${glyph("mod", "⌘")}${name}`;
  }
  const word = (part: string, label: string) => (mods.includes(part) ? [label] : []);
  const plain = key === "backspace" ? "Backspace" : key === "delete" ? "Delete" : name;
  return [...word("mod", "Ctrl"), ...word("win", "Win"), ...word("alt", "Alt"), ...word("shift", "Shift"), plain].join("+");
}

export function labelFor(id: string, bindings: Bindings, mac: boolean): string {
  const command = COMMANDS.find((entry) => entry.id === id);
  const keys = command ? keysFor(command, bindings) : [];
  return keys.length ? chordLabel(keys[0], mac) : "";
}

export function hasCustomKeys(command: Command, bindings: Bindings): boolean {
  return keysFor(command, bindings).join(" ") !== command.keys.join(" ");
}

export function rebind(bindings: Bindings, id: string, chord: string | null): Bindings {
  const next: Bindings = { ...bindings };
  if (chord !== null) {
    for (const command of COMMANDS) {
      const keys = keysFor(command, next);
      if (command.id !== id && keys.includes(chord)) next[command.id] = keys.filter((key) => key !== chord);
    }
  }
  next[id] = chord === null ? [] : [chord];
  return tidy(next);
}

export function restore(bindings: Bindings, id: string): Bindings {
  const command = COMMANDS.find((entry) => entry.id === id);
  if (!command) return bindings;
  let next = bindings;
  for (const chord of command.keys) {
    const holder = commandFor(chord, next);
    if (holder && holder.id !== id) next = { ...next, [holder.id]: keysFor(holder, next).filter((key) => key !== chord) };
  }
  return tidy({ ...next, [id]: command.keys });
}

function tidy(bindings: Bindings): Bindings {
  const next: Bindings = {};
  for (const command of COMMANDS) if (hasCustomKeys(command, bindings)) next[command.id] = keysFor(command, bindings);
  return next;
}

export function mergeBindings(stored: unknown): Bindings {
  if (!stored || typeof stored !== "object" || Array.isArray(stored)) return {};
  const raw = stored as Record<string, unknown>;
  const next: Bindings = {};
  for (const command of COMMANDS) {
    const keys = Object.prototype.hasOwnProperty.call(raw, command.id) ? raw[command.id] : undefined;
    if (Array.isArray(keys)) next[command.id] = [...new Set(keys.filter(validChord))].slice(0, 4);
  }
  return tidy(next);
}
