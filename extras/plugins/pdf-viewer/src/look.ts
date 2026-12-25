import { fileUrlOf } from "./detect.ts";
import type { FindState, Paper, Rect, Tool } from "./types.ts";

export const PAPER: Record<Paper, { desk: string; page: string; ink: string; edge: string; label: string }> = {
  theme: { desk: "background", page: "#ffffff", ink: "foreground", edge: "border", label: "Match Theme" },
  light: { desk: "#f1f2f6", page: "#ffffff", ink: "#1c1c1e", edge: "#00000012", label: "Paper" },
  sepia: { desk: "#e8dfd0", page: "#f4ecd8", ink: "#433422", edge: "#43342218", label: "Sepia" },
  dark: { desk: "#131417", page: "#18181a", ink: "#e4e4e7", edge: "#ffffff12", label: "Dark" },
};

export const READ_PAPER: Record<Paper, { ground: string; ink: string; soft: string }> = {
  theme: { ground: "background", ink: "foreground", soft: "muted" },
  light: { ground: "#fbfbf8", ink: "#1c1c1e", soft: "#6b6b73" },
  sepia: { ground: "#f4ecd8", ink: "#433422", soft: "#8a7558" },
  dark: { ground: "#161618", ink: "#e6e6e8", soft: "#8e8e96" },
};

const hexOf = (color: string): number[] | null => /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(color)?.slice(1).map((part) => Number.parseInt(part, 16)) ?? null;

const PAGE_SHADE = 0.75;
const PAGE_TINT = 1.4;
const STRONGEST_TINT = 10;
const PAGE_WASH = 0.45;

export function pageOn(pane: string | null, dark: boolean): string | null {
  const color = pane === null ? null : hexOf(pane);
  if (!color) return null;
  const grey = (color[0] + color[1] + color[2]) / 3;
  const most = Math.max(...color.map((value) => Math.abs(value - grey)));
  const depth = Math.max(PAGE_SHADE, Math.min(PAGE_TINT, STRONGEST_TINT / Math.max(1, most)));
  const toned = color.map((value) => (dark ? Math.max(0, grey * PAGE_SHADE + (value - grey) * depth) : 255 - (255 - value) * PAGE_WASH));
  return `#${toned.map((value) => Math.round(value).toString(16).padStart(2, "0")).join("")}`;
}

export function paperStyle(paper: Paper, dark: boolean, page: string | null = null): { deskClass: string; pageBgClass: string; pageEdgeClass: string; pageHex: string; label: string } {
  if (paper === "theme") {
    const pageHex = page ?? (dark ? "#18181a" : "#ffffff");
    return {
      deskClass: "",
      pageBgClass: `bg-[${pageHex}]`,
      pageEdgeClass: "border-border",
      pageHex,
      label: PAPER.theme.label,
    };
  }
  const spec = PAPER[paper];
  return {
    deskClass: `bg-[${spec.desk}]`,
    pageBgClass: `bg-[${spec.page}]`,
    pageEdgeClass: `border-[${spec.edge}]`,
    pageHex: spec.page,
    label: spec.label,
  };
}

export const BACKDROP = { light: "bg-[#ffffff]", dark: "bg-[#1c1c1e]" };

export function readStyle(paper: Paper): { groundClass: string; inkClass: string; softClass: string; codeClass: string; ruleClass: string; quoteBorderClass: string } {
  if (paper === "theme") {
    return {
      groundClass: "",
      inkClass: "text-foreground",
      softClass: "text-muted",
      codeClass: "bg-surface/60",
      ruleClass: "bg-border",
      quoteBorderClass: "border-border",
    };
  }
  const spec = READ_PAPER[paper];
  return {
    groundClass: `bg-[${spec.ground}]`,
    inkClass: `text-[${spec.ink}]`,
    softClass: `text-[${spec.soft}]`,
    codeClass: `bg-[${spec.soft}1a]`,
    ruleClass: `bg-[${spec.soft}33]`,
    quoteBorderClass: `border-[${spec.soft}]`,
  };
}

export function readInk(paper: Paper, dark: boolean, own: string | null): string {
  if (paper !== "theme") return READ_PAPER[paper].ink;
  const hex = /^#[0-9a-f]{6}/i.exec(own ?? "")?.[0];
  return hex ?? READ_PAPER[dark ? "dark" : "light"].ink;
}

export const TOOL_FACE: Record<Tool, { icon: string; label: string }> = {
  select: { icon: "cursorarrow", label: "Select" },
  hand: { icon: "hand.raised", label: "Hand" },
  rect: { icon: "rectangle", label: "Rectangle" },
  diamond: { icon: "diamond", label: "Diamond" },
  ellipse: { icon: "circle", label: "Ellipse" },
  arrow: { icon: "arrow.right", label: "Arrow" },
  line: { icon: "line.diagonal", label: "Line" },
  polygon: { icon: "pentagon", label: "Polygon" },
  ink: { icon: "pencil", label: "Draw" },
  marker: { icon: "paintbrush.pointed", label: "Marker" },
  text: { icon: "character.textbox", label: "Text" },
  image: { icon: "photo", label: "Image" },
  eraser: { icon: "eraser", label: "Eraser" },
  highlight: { icon: "highlighter", label: "Highlight" },
  underline: { icon: "underline", label: "Underline" },
  strikeout: { icon: "strikethrough", label: "Strikethrough" },
  note: { icon: "note.text", label: "Note" },
  signature: { icon: "signature", label: "Sign" },
  redact: { icon: "eye.slash", label: "Redact" },
};

export const INK_COLORS = ["#1c1c24", "#2563eb", "#e5484d", "#16a34a", "#f59e0b", "#8b5cf6", "#ffffff"];
export const SELECTION_FILL = "#2f6fed47";
export const MATCH_FILL = "#ffd4006b";
export const ACTIVE_MATCH_FILL = "#ff9f0ab0";
export const ACTIVE_MATCH_EDGE = "#ff9f0a";
export const FIELD_FILL = "#2f6fed14";
export const FIELD_EDGE = "#2f6fed80";
export const REDACT_FILL = "#00000052";
export const REDACT_EDGE = "#000000";
export const ANNOT_SELECT_FILL = "#2f6fed18";
export const ANNOT_SELECT_EDGE = "#2f6fed";

export function withAlpha(hex: string, alpha: number): string {
  const clean = hex.trim().replace(/^#/, "");
  const full = clean.length === 3 ? clean.split("").map((c) => c + c).join("") : clean.slice(0, 6);
  if (!/^[0-9a-f]{6}$/i.test(full)) return hex;
  const byte = Math.round(Math.max(0, Math.min(1, alpha)) * 255)
    .toString(16)
    .padStart(2, "0");
  return `#${full}${byte}`;
}

export function paperIsDark(paper: Paper, themeDark: boolean): boolean {
  return paper === "dark" || (paper === "theme" && themeDark);
}

export function inkOnPaper(color: string, dark: boolean): string {
  const match = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(color);
  if (!dark || !match) return color;
  const [r, g, b] = match.slice(1).map((part) => Number.parseInt(part, 16));
  if (Math.max(r, g, b) - Math.min(r, g, b) > 28) return color;
  const gray = Math.round(r * 0.213 + g * 0.715 + b * 0.072);
  const light = 216 - Math.floor((gray * (765 + gray) * 192 + 130050) / 260100);
  const hex = (value: number) => value.toString(16).padStart(2, "0");
  return `#${hex(light)}${hex(light)}${hex(light + 2)}`;
}

export function keysLabel(keys: string, mac: boolean): string {
  if (mac) return keys;
  const names: Array<[string, string]> = [["⌘", "Ctrl"], ["⌥", "Alt"], ["⇧", "Shift"]];
  const held = names.filter(([glyph]) => keys.includes(glyph)).map(([, name]) => name);
  return [...held, keys.replace(/[⌘⌥⇧]/g, "")].join("+");
}

export function px(value: number): string {
  if (!Number.isFinite(value)) return "0px";
  return `${Math.round(value * 100) / 100}px`;
}

export function box(rect: Rect): string {
  return `absolute left-[${px(rect.x)}] top-[${px(rect.y)}] w-[${px(rect.w)}] h-[${px(rect.h)}]`;
}

export function imageSrc(path: string): string {
  return /^(?:file|data|https?):/i.test(path) ? path : fileUrlOf(path);
}

export function percent(zoom: number): string {
  return `${Math.round(zoom * 100)}%`;
}

export function bytes(size: number): string {
  if (size < 1024) return `${size} B`;
  if (size < 1024 * 1024) return `${Math.round(size / 102.4) / 10} KB`;
  return `${Math.round(size / 104857.6) / 10} MB`;
}

export function middleTruncate(text: string, max: number): string {
  if (text.length <= max) return text;
  const keep = Math.max(2, max - 1);
  const head = Math.ceil(keep / 2);
  return `${text.slice(0, head)}…${text.slice(text.length - (keep - head))}`;
}

export function kindLabel(kind: string): string {
  const labels: Record<string, string> = {
    highlight: "Highlight",
    underline: "Underline",
    strikeout: "Strikethrough",
    squiggly: "Squiggly",
    note: "Note",
    text: "Note",
    freetext: "Text",
    ink: "Drawing",
    shape: "Shape",
    square: "Shape",
    circle: "Shape",
    redact: "Redaction",
    signature: "Signature",
    stamp: "Stamp",
  };
  return Object.prototype.hasOwnProperty.call(labels, kind) ? labels[kind] : "Annotation";
}

export function pointsToSize(w: number, h: number): string {
  const inches = (value: number) => Math.round((value / 72) * 100) / 100;
  if (Math.abs(w - 612) < 2 && Math.abs(h - 792) < 2) return "US Letter";
  if (Math.abs(w - 595) < 2 && Math.abs(h - 842) < 2) return "A4";
  return `${inches(w)} × ${inches(h)} in`;
}

export function countLabel(find: FindState): string {
  if (!find.query.trim()) return "";
  const total = find.matches.length;
  if (!total) return find.done ? "No matches" : "Searching…";
  const at = find.active >= 0 ? find.active + 1 : 0;
  return `${at} / ${total}${find.done ? "" : "+"}`;
}
