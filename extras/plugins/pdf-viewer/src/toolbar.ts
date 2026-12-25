import { DRAW_TOOLS } from "./draw.ts";
import type { Tool } from "./types.ts";
import { BAR } from "./ui/tokens.ts";

export type Density = "roomy" | "full" | "compact" | "tight" | "mini";

export const DENSITIES: readonly Density[] = ["roomy", "full", "compact", "tight", "mini"];
export type Face = "main" | "draw" | "marks";
export type BarLayout = { width: number; centers: Record<string, number> };

type Slot = { id: string; width: number };

export const MARKUP_TOOLS: Tool[] = ["highlight", "note", "ink", "signature"];
export const MARK_TOOLS: Tool[] = ["highlight", "underline", "strikeout"];
export const MODE_WIDTH = 104;
export const ZOOM_LABEL = 48;
export const SWATCH_ROW = 180;
const DIGIT = 8;
const EDGE_ROOM = 16;

const button = (id: string): Slot => ({ id, width: BAR.button });
const buttons = (ids: readonly string[]): Slot[] => ids.map(button);

export function barLayout(clusters: readonly (readonly Slot[])[]): BarLayout {
  const centers: Record<string, number> = {};
  let x = BAR.pad;
  clusters.filter((cluster) => cluster.length).forEach((cluster, index) => {
    if (index) x += BAR.rule + BAR.gap;
    for (const slot of cluster) {
      centers[slot.id] = x + slot.width / 2;
      x += slot.width + BAR.gap;
    }
  });
  return { width: x - BAR.gap + BAR.pad, centers };
}

export function roomFor(viewportWidth: number): number {
  return viewportWidth <= 0 ? Number.POSITIVE_INFINITY : viewportWidth - EDGE_ROOM;
}

export function densityFor(viewportWidth: number, pages: number): Density {
  const room = roomFor(viewportWidth);
  return DENSITIES.find((density) => Math.max(mainBar(density, pages, false).width, mainBar(density, pages, true).width) <= room) ?? "mini";
}

export function visibleTools(density: Density): Tool[] {
  return density === "tight" || density === "mini" ? ["highlight", "ink"] : MARKUP_TOOLS;
}

export function hiddenTools(density: Density): Tool[] {
  const shown = visibleTools(density);
  return [...MARKUP_TOOLS, "redact" as const].filter((tool) => !shown.includes(tool));
}

export function counterWidth(pages: number): number {
  const digits = `${Math.max(1, pages)}`.length;
  return 2 * digits * DIGIT + 27;
}

const MENU = { row: 28, rule: 13, label: 28, papers: 46, zoom: 32, rows: 34, edges: 12 };

export function menuHeight(density: Density, reading: boolean, creates = true): number {
  const tools = reading ? 0 : hiddenTools(density).length;
  const mini = density === "mini" ? 3 * MENU.row + MENU.rule : 0;
  const history = density === "roomy" ? 0 : 2 * MENU.row + MENU.rule;
  const layout = reading ? 0 : (hasScale(density) ? 0 : MENU.zoom) + MENU.label + MENU.rows + 3 * MENU.row + MENU.rule;
  return mini + tools * MENU.row + (tools ? MENU.rule : 0) + history + (creates ? 4 : 3) * MENU.row + MENU.rule + layout + MENU.label + MENU.papers + MENU.rule + MENU.rows + 4 * MENU.row + MENU.edges;
}

export function hasScale(density: Density): boolean {
  return density === "roomy" || density === "full";
}

function readSlots(density: Density): Slot[] {
  if (density === "tight" || density === "mini") return buttons(["read-smaller", "read-larger"]);
  if (density === "compact") return buttons(["paper-next", "read-smaller", "read-size", "read-larger"]);
  return buttons(["paper-theme", "paper-light", "paper-sepia", "paper-dark"]);
}

export function mainBar(density: Density, pages: number, reading: boolean): BarLayout {
  const middle = { id: reading ? "read-size" : "zoom-fit", width: ZOOM_LABEL };
  const scale = reading ? [button("read-smaller"), middle, button("read-larger")] : [button("zoom-out"), middle, button("zoom-in")];
  return barLayout([
    [...buttons(density === "mini" ? [] : ["sidebar"]), { id: "counter", width: counterWidth(pages) }],
    hasScale(density) ? scale : [],
    [{ id: "mode", width: MODE_WIDTH }],
    reading ? readSlots(density) : buttons(visibleTools(density).map((tool) => `tool-${tool}`)),
    density === "roomy" ? buttons(["undo", "redo"]) : [],
    buttons(density === "mini" ? ["find", "menu"] : ["find", "tools", "save", "menu"]),
  ]);
}

const DRAW_CLUSTERS: Tool[][] = [
  ["select", "hand"],
  ["rect", "diamond", "ellipse", "arrow", "line", "polygon"],
  ["ink", "marker", "eraser"],
  ["text", "image"],
];
const LEFT_OUT: Tool[][] = [[], ["hand"], ["hand", "diamond"], ["hand", "diamond"], ["hand", "diamond", "image", "line"], ["hand", "diamond", "image", "line", "polygon", "marker"], ["hand", "diamond", "image", "line", "polygon", "marker", "ellipse"]];

export type SubBar = BarLayout & { clusters: Tool[][]; lock: boolean; style: boolean; undo: boolean };

export function subBar(kind: "draw" | "marks", viewportWidth: number, single: boolean, docked: boolean, undoable = single): SubBar {
  const room = roomFor(viewportWidth);
  const back = single ? [button("back")] : [];
  const plan = (step: number): SubBar => {
    const undo = undoable && step < (kind === "marks" ? 1 : 3);
    const end = buttons([...(undo ? ["draw-undo", "draw-redo"] : []), "bars"]);
    if (kind === "marks") {
      const marks = step < 2 ? MARK_TOOLS : MARK_TOOLS.slice(0, 2);
      return { ...barLayout([back, buttons(marks.map((tool) => `mark-${tool}`)), [{ id: "mark", width: SWATCH_ROW }], end]), clusters: [marks], lock: false, style: false, undo };
    }
    const clusters = DRAW_CLUSTERS.map((cluster) => cluster.filter((tool) => DRAW_TOOLS.includes(tool) && !LEFT_OUT[step].includes(tool)));
    const lock = step === 0;
    const extras = [...(docked ? [] : ["draw-style"]), ...(lock ? ["draw-lock"] : [])];
    return { ...barLayout([back, ...clusters.map((cluster) => buttons(cluster.map((tool) => `draw-${tool}`))), buttons(extras), end]), clusters, lock, style: !docked, undo };
  };
  for (let step = 0; step < LEFT_OUT.length - 1; step++) {
    const bar = plan(step);
    if (bar.width <= room) return bar;
  }
  return plan(LEFT_OUT.length - 1);
}
