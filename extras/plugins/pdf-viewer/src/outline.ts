import { partitionPoint } from "./layout.ts";
import type { OutlineItem } from "./types.ts";

export const OUTLINE_ROW = 30;

export type OutlineRow = { item: OutlineItem; depth: number; open: boolean };
type Entry = { id: string; page: number };

const byPage = new WeakMap<OutlineItem[], Entry[]>();
const opened = new WeakMap<OutlineItem[], { state: Record<string, boolean>; rows: OutlineRow[] }>();

function entriesOf(items: OutlineItem[]): Entry[] {
  const known = byPage.get(items);
  if (known) return known;
  const entries: Entry[] = [];
  const visit = (list: OutlineItem[]) => {
    for (const item of list) {
      if (item.page !== null) entries.push({ id: item.id, page: item.page });
      visit(item.children);
    }
  };
  visit(items);
  entries.sort((a, b) => a.page - b.page);
  byPage.set(items, entries);
  return entries;
}

export function currentOutlineId(items: OutlineItem[], page: number): string | null {
  const entries = entriesOf(items);
  return entries[partitionPoint(entries.length, (index) => entries[index].page <= page) - 1]?.id ?? null;
}

export function outlineRows(items: OutlineItem[], state: Record<string, boolean>): OutlineRow[] {
  const known = opened.get(items);
  if (known?.state === state) return known.rows;
  const rows: OutlineRow[] = [];
  const visit = (list: OutlineItem[], depth: number) => {
    for (const item of list) {
      const open = state[item.id] ?? depth === 0;
      rows.push({ item, depth, open });
      if (open) visit(item.children, depth + 1);
    }
  };
  visit(items, 0);
  opened.set(items, { state, rows });
  return rows;
}
