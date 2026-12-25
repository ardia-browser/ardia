import { isListed } from "./marks.ts";
import { wrappedLines } from "./notes.ts";
import { stackOf } from "./thumbs.ts";
import type { Stack } from "./thumbs.ts";
import type { Annot } from "./types.ts";

export type NoteLine = { page: number; annot: Annot | null; height: number };
export type NoteList = { rows: NoteLine[]; stack: Stack };

const TEXT_WIDTH = 160;
const LINE = 18;
const MOST_LINES = 3;
const MOST_TEXT = 240;
const ROW_ROOM = 16;
const DETAIL = 17;
const HEADING = 30;

const lists = new WeakMap<Annot[], NoteList>();

export function noteRowHeight(annot: Annot): number {
  const text = annot.contents.trim();
  const lines = Math.min(MOST_LINES, wrappedLines(text.slice(0, MOST_TEXT) || " ", TEXT_WIDTH, 13));
  return Math.max(40, ROW_ROOM + lines * LINE + (text || annot.author || annot.modified || annot.resolved ? DETAIL : 0));
}

export function listedNotes(annots: Annot[]): NoteList {
  const known = lists.get(annots);
  if (known) return known;
  const rows: NoteLine[] = [];
  const listed = annots.filter((annot) => isListed(annot.kind)).sort((a, b) => a.page - b.page);
  for (const annot of listed) {
    if (rows[rows.length - 1]?.page !== annot.page) rows.push({ page: annot.page, annot: null, height: HEADING });
    rows.push({ page: annot.page, annot, height: noteRowHeight(annot) });
  }
  const list = { rows, stack: stackOf(rows.length, (index) => rows[index].height) };
  lists.set(annots, list);
  return list;
}
