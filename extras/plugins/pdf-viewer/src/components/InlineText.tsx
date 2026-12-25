import { Canvas } from "ardia/widgets";
import type { Rect } from "../layout.ts";
import { SELECTION_FILL, inkOnPaper, paperIsDark, px, withAlpha } from "../look.ts";
import type { DocumentStore } from "../store.ts";
import { LINE, RISE, TEXT_PAD, caretSpot, lineOfCaret, shapesOf, widthOf } from "../typing.ts";
import type { TypedLine } from "../typing.ts";

const LIFT = 0.155;

export type Written = { id: string; text: string; lines: readonly TypedLine[]; rect: Rect; size: number; color: string; opacity: number; scale: number };

export function pushText(commands: Record<string, unknown>[], written: Written, zoom: number): boolean {
  const shapes = shapesOf(written.text, written.lines, written.size, zoom, written.rect, written.scale);
  const fill = withAlpha(written.color, written.opacity);
  for (const points of shapes ?? []) commands.push({ type: "polygon", points, fill });
  return shapes !== null;
}

export function Words(props: { written: Written; zoom: number }) {
  const { zoom } = props;
  const { lines, size, rect, color, opacity, id } = props.written;
  const high = size * LINE * zoom;
  return (
    <div key={id} class={`absolute left-[${px((rect.x + TEXT_PAD) * zoom)}] top-[${px((rect.y + TEXT_PAD + size * (RISE - 0.8 - LIFT)) * zoom)}] text-[${px(size * zoom)}] text-[${withAlpha(color, opacity)}]`}>
      {lines.flatMap((line, row) =>
        line.words.map((word) => (
          <div key={`${row}-${word.x}`} class={`absolute left-[${px(word.x * zoom)}] top-[${px(row * high)}] h-[${px(high)}] leading-[${px(high)}] whitespace-nowrap`}>{word.text}</div>
        )),
      )}
    </div>
  );
}

function marks(text: string, at: { x: number; y: number }, lines: readonly TypedLine[], size: number, zoom: number, caret: number, anchor: number): Record<string, unknown>[] {
  const [from, to] = [Math.min(caret, anchor), Math.max(caret, anchor)];
  const high = size * LINE;
  if (from === to) {
    const spot = caretSpot(text, lines, caret, size);
    return [{ type: "rect", x: (at.x + TEXT_PAD + spot.x) * zoom - 0.75, y: (at.y + TEXT_PAD + spot.y) * zoom, w: 1.5, h: high * zoom, fill: "accent" }];
  }
  return lines.slice(lineOfCaret(lines, from), lineOfCaret(lines, to) + 1).flatMap((line, index) => {
    const row = lineOfCaret(lines, from) + index;
    const x = widthOf(text.slice(line.start, Math.max(line.start, Math.min(line.end, from))), size);
    const end = widthOf(text.slice(line.start, Math.max(line.start, Math.min(line.end, to))), size);
    return [{ type: "rect", x: (at.x + TEXT_PAD + x) * zoom, y: (at.y + TEXT_PAD + row * high) * zoom, w: Math.max(3, (end - x) * zoom), h: high * zoom, fill: SELECTION_FILL }];
  });
}

export function pushDraft(commands: Record<string, unknown>[], doc: DocumentStore, page: number, zoom: number): Written | null {
  const { draft } = doc;
  const box = doc.textBox();
  if (!draft || !box || draft.page !== page) return null;
  const { rect, lines, size } = box;
  const caret = draft.caret ?? draft.text.length;
  const color = inkOnPaper(draft.look?.color ?? doc.inkColor, paperIsDark(doc.paper, doc.themeDark));
  const written: Written = { id: "inline-words", text: draft.text, lines, rect, size, color, opacity: draft.look?.opacity ?? 1, scale: doc.viewport.scale || 1 };
  commands.push({ type: "roundedRect", x: rect.x * zoom, y: rect.y * zoom, w: rect.w * zoom, h: rect.h * zoom, radius: 3, stroke: withAlpha("#2f6fed", 0.55), width: 1 });
  commands.push(...marks(draft.text, rect, lines, size, zoom, caret, draft.anchor ?? caret));
  return pushText(commands, written, zoom) ? null : written;
}

export function InlineText(props: { doc: DocumentStore; page: number; zoom: number }) {
  const { doc, page, zoom } = props;
  const box = doc.textBox();
  if (!box || doc.draft?.page !== page) return null;
  const { rect } = box;
  return <Canvas key="inline-caret" class={`absolute left-[${px(rect.x * zoom)}] top-[${px(rect.y * zoom)}] w-[${px(rect.w * zoom + 2)}] h-[${px(rect.h * zoom)}] cursor-text`} commands={[]} />;
}
