import { isPinnedRow, pinKeyOf, pinSection } from "../browser/model";
import type { Tab } from "../browser/types";
import type { Item, Section } from "./pinMirror";
import { tileFolderOf } from "./tileFolders";

export const memberSig = (t: Tab) => `${pinKeyOf(t)}\u0001${t.pinnedUrl ?? ""}\u0001${t.customTitle ?? ""}\u0001${t.customIcon ?? ""}\u0001${t.tileLetters ?? ""}\u0001${t.reopenAtPinnedUrl ?? ""}`;
export const tileSig = (t: Tab) =>
  `${pinKeyOf(t)}\u0001${t.pinnedUrl ?? ""}\u0001${t.customTitle ?? ""}\u0001${t.customIcon ?? ""}\u0001${t.tileLetters ?? ""}\u0001${t.reopenAtPinnedUrl ?? ""}\u0001${isPinnedRow(t) ? "r" : ""}\u0001${tileFolderOf(t)?.id ?? ""}\u0001${tileFolderOf(t)?.name ?? ""}\u0001${tileFolderOf(t)?.renamedAt ?? ""}`;

export const isTopAppItem = (item: Item) => !item.group && pinSection(item.tab) === "tile";
export const sidebarSection = (section: Section): Section => ({ ...section, items: section.items.filter((item) => !isTopAppItem(item)) });
export const topAppItems = (section: Section) => section.items.filter(isTopAppItem);
export const tilesSig = (tiles: Item[]) => tiles.map(({ tab }) => tileSig(tab)).join("\n");

const keyOf = (i: Item) => pinKeyOf(i.tab);

const EDITABLE = ["pinnedUrl", "customTitle", "customIcon", "tileLetters", "reopenAtPinnedUrl", "pin"] as const;
const sameField = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

function mergeTiles(parts: Item[][]): Item[] {
  const merged: Item[] = [];
  const keys = new Set<string>();
  for (const part of parts) {
    part.forEach((item, i) => {
      const key = keyOf(item);
      if (keys.has(key)) return;
      keys.add(key);
      const position = (anchor: Item) => merged.findIndex((other) => keyOf(other) === keyOf(anchor));
      let at = -1;
      for (let before = i - 1; before >= 0 && at < 0; before--) {
        const previous = position(part[before]!);
        if (previous >= 0) at = previous + 1;
      }
      for (let after = i + 1; after < part.length && at < 0; after++) at = position(part[after]!);
      merged.splice(at < 0 ? merged.length : at, 0, item);
    });
  }
  return merged;
}

export function withTileChanges(target: Item[], before: Item[], after: Item[], blocked: Set<string>, reentry: "keepDetails" | "useSource"): Item[] {
  const beforeOf = new Map(before.map((i) => [keyOf(i), i]));
  const afterKeys = new Set(after.map(keyOf));
  const held = new Set(target.map(keyOf));
  const reentering = new Set(after.map(keyOf).filter((k) => !beforeOf.has(k) && held.has(k) && !blocked.has(k)));
  const out = target
    .filter((i) => afterKeys.has(keyOf(i)) || !beforeOf.has(keyOf(i)))
    .map((i) => {
      const now = after.find((a) => keyOf(a) === keyOf(i));
      if (!now || blocked.has(keyOf(i))) return i;
      if (reentering.has(keyOf(i))) return reentry === "useSource" ? now : { ...i, tab: { ...i.tab, pin: now.tab.pin } };
      const was = beforeOf.get(keyOf(i));
      if (!was) return i;
      const edited = EDITABLE.filter((f) => !sameField(was.tab[f], now.tab[f]));
      return edited.length ? { ...i, tab: { ...i.tab, ...Object.fromEntries(edited.map((f) => [f, now.tab[f]])) } } : i;
    });
  const shared = (keys: string[]) => keys.filter((k) => (beforeOf.has(k) && afterKeys.has(k)) || reentering.has(k));
  const sourceOrder = shared(after.map(keyOf));
  if (reentering.size || shared(before.map(keyOf)).join("\n") !== sourceOrder.join("\n")) {
    const inOut = new Set(out.map(keyOf));
    const order = sourceOrder.filter((k) => inOut.has(k));
    const slots = out.map((i, n) => (order.includes(keyOf(i)) ? n : -1)).filter((n) => n >= 0);
    const byKey = new Map(out.map((i) => [keyOf(i), i]));
    slots.forEach((slot, n) => (out[slot] = byKey.get(order[n]!)!));
  }
  after.forEach((item, n) => {
    const key = keyOf(item);
    if (beforeOf.has(key) || blocked.has(key) || out.some((i) => keyOf(i) === key)) return;
    let anchor = -1;
    for (let m = n - 1; m >= 0 && anchor < 0; m--) anchor = out.findIndex((i) => keyOf(i) === keyOf(after[m]!));
    out.splice(anchor + 1, 0, item);
  });
  return out;
}

export function mirroredTiles(ordered: string[], before: Map<string, Section>, sections: Map<string, Section>, sidebar: Item[]): Item[] {
  const blocked = new Set(sidebar.map(({ tab }) => pinKeyOf(tab)));
  const tiles = new Map(ordered.map((id) => [id, topAppItems(sections.get(id)!)]));
  const prior = new Map([...before].map(([id, was]) => [id, topAppItems(was)]));
  const parts = ordered.map((id) => prior.get(id) ?? tiles.get(id)!).sort((a, b) => b.length - a.length);
  const merged = mergeTiles(parts);
  const edited = [...prior].find(([id, was]) => tilesSig(was) !== tilesSig(tiles.get(id)!));
  const wanted = edited ? withTileChanges(merged, edited[1], tiles.get(edited[0])!, blocked, "useSource") : merged;
  return wanted.filter(({ tab }) => !blocked.has(pinKeyOf(tab)));
}
