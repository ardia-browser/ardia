import { Canvas, Icon, ScrollView } from "ardia/widgets";
import { matchesOn } from "../matches.ts";
import { LABEL, isGrid, pageRect, rectToView, tileFrame, windowSpan } from "../layout.ts";
import type { Layout } from "../layout.ts";
import {
  ACTIVE_MATCH_EDGE,
  ACTIVE_MATCH_FILL,
  ANNOT_SELECT_EDGE,
  ANNOT_SELECT_FILL,
  FIELD_EDGE,
  FIELD_FILL,
  INK_COLORS,
  MATCH_FILL,
  REDACT_EDGE,
  REDACT_FILL,
  SELECTION_FILL,
  box,
  bytes,
  imageSrc,
  inkOnPaper,
  paperIsDark,
  paperStyle,
  px,
  withAlpha,
} from "../look.ts";
import { canHoldNote, canMove, canRecolor, canResize, hasNote, isDrawn, isPin, isTextMark } from "../marks.ts";
import { arrowHead, boxOf, dashOf, dashed, handlePoint, handlesFor, isStraight, outline, innerRect, showsHandle } from "../draw.ts";
import type { MarkStyle } from "../draw.ts";
import type { Sketch } from "../draw.ts";
import { markerRect } from "../notes.ts";
import { HIGHLIGHT_COLORS, signatureSize } from "../store.ts";
import type { DocumentStore, LiveZoom } from "../store.ts";
import type { Rect, SelectedAnnot } from "../types.ts";
import { showsPanel } from "./Draw.tsx";
import { wheelImage } from "../host.ts";
import { ColorPicker } from "./ColorPicker.tsx";
import { InlineText, Words, pushDraft, pushText } from "./InlineText.tsx";
import type { Written } from "./InlineText.tsx";
import { carriedArea, placeOf } from "../lift.ts";
import type { Cover, Picture } from "../lift.ts";
import { TEXT_PAD, linesOf } from "../typing.ts";
import { DropLayer } from "./Drops.tsx";
import type { DropChoice } from "./Drops.tsx";
import { NoteLayer } from "./Notes.tsx";
import { SelectionPill, pillWidth } from "./SelectionPill.tsx";
import { Button, Divider, EmptyNote, Field, GlassBar, GlassPopover, IconButton, MenuRow, Presence, Swatches, TEXT, paneLook } from "../ui/index.ts";
import { InsertGaps } from "./InsertGaps.tsx";
import { pageGaps } from "../gaps.ts";

type Pointer = { x: number; y: number; clickCount?: number; modifiers?: { shift?: boolean; alt?: boolean }; pressed?: boolean };
type Viewport = { scrollTop: number; scrollLeft: number; viewportWidth: number; viewportHeight: number; scaleFactor: number };
type Pinch = { delta: number; localX: number; localY: number; phase?: string };
type Wheel = { dx: number; dy: number; unit: "pixels" | "lines"; localX: number; localY: number; modifiers?: { platform?: boolean; control?: boolean } };
type FileDrag = { phase: string; localX: number; localY: number; count: number; extensions: string[] };
type FileLanding = { paths: string[]; localX: number; localY: number };
type Command = Record<string, unknown>;

const ZOOMS_ITSELF = (ScrollView as { events?: readonly string[] }).events?.includes("zoom") === true;

function pinching(doc: DocumentStore): Record<string, unknown> {
  if (!ZOOMS_ITSELF) return { onPinch: (event: Pinch) => doc.pinch(event.delta, { x: event.localX, y: event.localY }, event.phase) };
  const { min, max } = doc.zoomRange();
  return { zoomGesture: doc.zoomAnswer.gesture, zoomScale: doc.zoomAnswer.scale, zoomMin: min, zoomMax: max, zoomFits: doc.pagesFit(), onZoom: (event: LiveZoom) => doc.liveZoom(event) };
}

const OVERSCAN = 256;
const MAX_COMMANDS = 900;

function pushSignatureStrokes(commands: Command[], rect: Rect, strokes: Array<Array<[number, number]>>, zoom: number, color: string, width: number): void {
  for (const stroke of strokes) {
    if (stroke.length < 2) continue;
    commands.push({
      type: "polyline",
      points: stroke.map(([nx, ny]) => [(rect.x + nx * rect.w) * zoom, (rect.y + ny * rect.h) * zoom]),
      stroke: color,
      width: Math.max(1, width * zoom),
    });
  }
}

function pushNotes(commands: Command[], doc: DocumentStore, page: number, zoom: number): void {
  const active = doc.draft?.annotId ?? doc.focusedNote;
  const wash = (rects: readonly Rect[], color: string, alpha: number) => {
    for (const rect of rects) commands.push({ type: "rect", x: rect.x * zoom, y: rect.y * zoom, w: rect.w * zoom, h: rect.h * zoom, radius: 2, fill: withAlpha(color, alpha) });
  };
  const marker = (rect: Rect, color: string, lit: boolean) => {
    const size = Math.max(9, rect.w * zoom);
    const x = (rect.x + rect.w) * zoom - size;
    const y = (rect.y + rect.h / 2) * zoom - size / 2;
    commands.push({ type: "roundedRect", x, y, w: size, h: size * 0.78, radius: size * 0.24, fill: withAlpha(color, lit ? 0.85 : 0.45), stroke: withAlpha(color, lit ? 1 : 0.8), width: 1 });
    commands.push({ type: "polygon", points: [[x + size * 0.24, y + size * 0.76], [x + size * 0.52, y + size * 0.76], [x + size * 0.24, y + size]], fill: withAlpha(color, lit ? 0.85 : 0.6) });
  };
  for (const annot of doc.shownOn(page)) {
    if (!hasNote(annot)) continue;
    const lit = annot.id === active || annot.id === doc.hoveredNote;
    if (annot.resolved && annot.id !== active) continue;
    if (!doc.isWashed(annot)) {
      if (isPin(annot.kind) && annot.id !== doc.pinDrag?.id) marker(annot.rects[0], annot.color, lit);
      continue;
    }
    if (isPin(annot.kind)) wash(annot.rects, annot.color, lit ? 0.5 : 0.28);
    else if (lit) wash(annot.rects, annot.color, 0.24);
  }
  const { draft, pinDrag } = doc;
  const carried = pinDrag?.page === page ? doc.annots.find((annot) => annot.id === pinDrag.id) : null;
  if (carried && pinDrag) marker(markerRect(doc.sizes[page], pinDrag.at.y), carried.color, true);
  if (draft?.kind !== "note" || draft.annotId || draft.page !== page) return;
  if (draft.rects.length) wash(draft.rects, doc.color, 0.45);
  else marker(markerRect(doc.sizes[page], draft.at.y), doc.color, true);
}

function pushSketch(commands: Command[], sketch: Sketch, zoom: number, ink: (color: string) => string): void {
  const { shape, from, to, style } = sketch;
  const stroke = withAlpha(ink(style.stroke), style.opacity);
  const width = Math.max(0.75, style.width * zoom);
  const place = (points: ReadonlyArray<[number, number]>) => points.map(([x, y]) => [x * zoom, y * zoom]);
  const dash = dashOf(style.line, style.width);
  if (isStraight(shape)) {
    const line: Array<[number, number]> = [[from.x, from.y], [to.x, to.y]];
    for (const piece of dashed(line, dash)) commands.push({ type: "polyline", points: place(piece), stroke, width });
    if (shape === "arrow") commands.push({ type: "polyline", points: place(arrowHead(line[0], line[1], style.width)), stroke, width });
    return;
  }
  const points = outline(shape, boxOf(from, to), style.edges);
  if (style.fill) commands.push({ type: "polygon", points: place(points), fill: withAlpha(style.fill, style.opacity) });
  if (!dash.length) commands.push({ type: "polygon", points: place(points), stroke, width });
  else for (const piece of dashed(points, dash, true)) commands.push({ type: "polyline", points: place(piece), stroke, width });
}

function pushLook(commands: Command[], style: MarkStyle, rect: Rect, zoom: number, ink: (color: string) => string): void {
  if (style.shape === "text") return;
  const place = (points: ReadonlyArray<[number, number]>) => points.map(([x, y]) => [x * zoom, y * zoom]);
  if (style.shape === "ink" || style.shape === "polygon" || style.shape === "polyline") {
    const stroke = withAlpha(ink(style.stroke), style.opacity);
    const width = Math.max(0.75, style.width * zoom);
    const dash = dashOf(style.line, style.width);
    for (const points of style.strokes) {
      if (style.shape === "polygon" && style.fill) commands.push({ type: "polygon", points: place(points), fill: withAlpha(style.fill, style.opacity) });
      if (style.shape === "polygon" && !dash.length) commands.push({ type: "polygon", points: place(points), stroke, width });
      else for (const piece of dashed(points, dash, style.shape === "polygon")) commands.push({ type: "polyline", points: place(piece), stroke, width });
    }
    return;
  }
  if (isStraight(style.shape)) {
    const [line] = style.strokes;
    if (line?.length > 1) pushSketch(commands, { shape: style.shape, from: { x: line[0][0], y: line[0][1] }, to: { x: line[line.length - 1][0], y: line[line.length - 1][1] }, style }, zoom, ink);
    return;
  }
  const inner = innerRect(rect, style);
  pushSketch(commands, { shape: style.shape, from: { x: inner.x, y: inner.y }, to: { x: inner.x + inner.w, y: inner.y + inner.h }, style }, zoom, ink);
}

function overlay(doc: DocumentStore, page: number, zoom: number, pageHex: string): { commands: Command[]; words: Written[] } {
  const commands: Command[] = [];
  const words: Written[] = [];
  const ink = (color: string) => inkOnPaper(color, paperIsDark(doc.paper, doc.themeDark));
  const scaled = (rect: Rect) => ({ x: rect.x * zoom, y: rect.y * zoom, w: rect.w * zoom, h: rect.h * zoom });
  const write = (id: string, text: string, rect: Rect, size: number, color: string, opacity: number) => {
    const written: Written = { id, text, lines: linesOf(text, size, rect.w - 2 * TEXT_PAD), rect, size, color: ink(color), opacity, scale: doc.viewport.scale || 1 };
    if (!pushText(commands, written, zoom)) words.push(written);
  };
  const lay = (id: string, style: MarkStyle, rect: Rect, text: string) => (style.shape === "text" ? write(id, text, rect, style.fontSize ?? 12, style.stroke, style.opacity) : pushLook(commands, style, rect, zoom, ink));
  if (doc.tool === "select") {
    for (const field of doc.fieldsOn(page)) {
      if (field.readOnly) continue;
      commands.push({ type: "rect", ...scaled(field.rect), radius: 2, fill: FIELD_FILL, stroke: FIELD_EDGE, width: 1 });
    }
  }
  pushNotes(commands, doc, page, zoom);
  for (const pending of doc.pendingOverlays) {
    if (pending.page !== page || !doc.showsPending(pending)) continue;
    if (pending.kind === "highlight") {
      for (const rect of pending.rects) {
        commands.push({ type: "rect", ...scaled(rect), radius: 1, fill: withAlpha(pending.color, 0.36) });
      }
    } else if (pending.kind === "underline") {
      for (const rect of pending.rects) {
        const y = (rect.y + rect.h - 1) * zoom;
        commands.push({ type: "line", x1: rect.x * zoom, y1: y, x2: (rect.x + rect.w) * zoom, y2: y, stroke: pending.color, width: Math.max(1.5, 1.8 * zoom) });
      }
    } else if (pending.kind === "strikeout") {
      for (const rect of pending.rects) {
        const y = (rect.y + rect.h * 0.5) * zoom;
        commands.push({ type: "line", x1: rect.x * zoom, y1: y, x2: (rect.x + rect.w) * zoom, y2: y, stroke: pending.color, width: Math.max(1.5, 1.6 * zoom) });
      }
    } else if (pending.kind === "redact") {
      for (const rect of pending.rects) {
        commands.push({ type: "rect", ...scaled(rect), fill: ink(pending.color) });
      }
    } else if (pending.kind === "mark") {
      lay(pending.id, pending.style, pending.rect, pending.text);
    } else if (pending.kind === "lifted") {
      if (pending.style && !asPicture(pending)) lay(pending.id, pending.style, pending.rect, pending.text);
    } else if (pending.kind === "shape") {
      pushSketch(commands, pending.sketch, zoom, ink);
    } else if (pending.kind === "ink") {
      if (pending.points.length > 1) {
        commands.push({
          type: "polyline",
          points: pending.points.map(([x, y]) => [x * zoom, y * zoom]),
          stroke: withAlpha(ink(pending.color), pending.opacity),
          width: Math.max(1, pending.width * zoom),
        });
      }
    } else if (pending.kind === "signature") {
      if (pending.strokes.length) pushSignatureStrokes(commands, pending.rect, pending.strokes, zoom, ink(pending.color), pending.width);
      else if (pending.text) write(pending.id, pending.text, pending.rect, signatureSize(pending.rect), pending.color, 1);
    }
  }
  const active = doc.find.matches[doc.find.active];
  if (doc.find.open) {
    for (const match of matchesOn(doc.find.matches, page)) {
      if (match === active) continue;
      for (const rect of match.rects) commands.push({ type: "rect", ...scaled(rect), radius: 2, fill: MATCH_FILL });
      if (commands.length > MAX_COMMANDS) break;
    }
    if (active && active.page === page) {
      for (const rect of active.rects) commands.push({ type: "rect", ...scaled(rect), radius: 2, fill: ACTIVE_MATCH_FILL, stroke: ACTIVE_MATCH_EDGE, width: 1.5 });
    }
  }
  if (doc.selection && doc.selection.page === page) {
    for (const rect of doc.selection.rects) commands.push({ type: "rect", ...scaled(rect), radius: 1, fill: SELECTION_FILL });
  }
  if (doc.stroke && doc.stroke.page === page && doc.stroke.points.length > 1) {
    commands.push({
      type: "polyline",
      points: doc.stroke.points.map(([x, y]) => [x * zoom, y * zoom]),
      stroke: withAlpha(ink(doc.strokeLook().color), doc.strokeLook().opacity),
      width: Math.max(1, doc.strokeLook().width * zoom),
    });
  }
  if (doc.corners && doc.corners.page === page) {
    const { points, at } = doc.corners;
    const style = doc.drawStyle();
    const stroke = withAlpha(ink(style.stroke), style.opacity);
    const path = [...points, [at.x, at.y] as [number, number]];
    for (const piece of dashed(path, dashOf(style.line, style.width))) commands.push({ type: "polyline", points: piece.map(([x, y]) => [x * zoom, y * zoom]), stroke, width: Math.max(0.75, style.width * zoom) });
    points.forEach(([x, y], index) => commands.push({ type: "circle", cx: x * zoom, cy: y * zoom, r: index ? 3.5 : 5, fill: "#ffffff", stroke: ANNOT_SELECT_EDGE, width: 1.5 }));
  }
  if (doc.drag && doc.drag.page === page) {
    const { from, to } = doc.drag;
    commands.push({ type: "rect", x: Math.min(from.x, to.x) * zoom, y: Math.min(from.y, to.y) * zoom, w: Math.abs(from.x - to.x) * zoom, h: Math.abs(from.y - to.y) * zoom, fill: REDACT_FILL, stroke: REDACT_EDGE, width: 1 });
  }
  if (doc.drawing && doc.drawing.page === page) pushSketch(commands, doc.drawing, zoom, ink);
  if (doc.erasing && doc.erasing.page === page) {
    const { indexes, images } = doc.erasing;
    const gone = [...doc.annotsOn(page).filter((annot) => indexes.has(annot.index)).flatMap((annot) => annot.rects), ...(doc.placed.get(page)?.images ?? []).filter((image) => images.has(image.id)).map((image) => image.rect)];
    for (const rect of gone) commands.push({ type: "rect", x: rect.x * zoom - 2, y: rect.y * zoom - 2, w: rect.w * zoom + 4, h: rect.h * zoom + 4, radius: 3, fill: withAlpha(pageHex, 0.72) });
  }
  const typing = pushDraft(commands, doc, page, zoom);
  if (typing) words.push(typing);
  const selected = doc.selectedAnnot;
  if (selected && selected.page === page) {
    const straight = selected.ends.length > 1;
    const moves = doc.movesNow();
    if (moves?.ready && selected.style && !(moves.object && selected.style.shape === "text" && moves.cover?.picture)) lay("moving", selected.style, selected.rect, doc.contentsOf(selected.id));
    if (moves?.ready && !selected.style && !moves.cover) pushSignatureStrokes(commands, selected.rect, selected.strokes, zoom, ink(selected.color), 2);
    const still = moves !== null && !moves.ready;
    const shown = still ? selected.originalRect : selected.rect;
    if (!canMove(selected.kind)) {
      for (const rect of selected.rects) commands.push({ type: "roundedRect", x: rect.x * zoom - 2, y: rect.y * zoom - 1.5, w: rect.w * zoom + 4, h: rect.h * zoom + 3, radius: 3, stroke: ANNOT_SELECT_EDGE, width: 1.5 });
      return { commands, words };
    }
    const r = scaled(shown);
    if (!straight) commands.push({ type: "roundedRect", x: r.x, y: r.y, w: r.w, h: r.h, radius: 2, ...(isDrawn(selected.kind) ? {} : { fill: ANNOT_SELECT_FILL }), stroke: ANNOT_SELECT_EDGE, width: 1.25 });
    if (!canResize(selected.kind)) return { commands, words };
    const handles = handlesFor(selected.kind, straight);
    for (const handle of handles) {
      const at = handlePoint(shown, handle, selected.ends);
      const side = handle.length === 1;
      if (!showsHandle(handle, r, 44, handles)) continue;
      const size = side ? 6 : 8;
      commands.push(straight ? { type: "circle", cx: at.x * zoom, cy: at.y * zoom, r: 5, fill: "#ffffff", stroke: ANNOT_SELECT_EDGE, width: 1.5 } : { type: "roundedRect", x: at.x * zoom - size / 2, y: at.y * zoom - size / 2, w: size, h: size, radius: 2, fill: "#ffffff", stroke: ANNOT_SELECT_EDGE, width: 1.25 });
    }
  }
  return { commands, words };
}

type Pan = { x: number; y: number; pressed: boolean };

function cursorFor(doc: DocumentStore): string {
  if (doc.selectedAnnot && doc.selectedAnnot.mode === "move") return "cursor-grabbing";
  if (doc.selectedAnnot && doc.selectedAnnot.mode === "resize") return "cursor-ew-resize";
  if (doc.hoveredNote || (doc.hoveredLink && doc.tool === "select")) return "cursor-pointer";
  if (doc.sketching && doc.tool === "select") return "cursor-default";
  if (doc.tool === "text") return "cursor-text";
  if (doc.tool === "select" || doc.tool === "highlight" || doc.tool === "underline" || doc.tool === "strikeout") return "cursor-text";
  return "cursor-crosshair";
}

function ImageGhost(props: { doc: DocumentStore; page: number; zoom: number }) {
  const ghost = props.doc.imageGhost;
  if (!ghost || ghost.page !== props.page) return null;
  const { zoom } = props;
  const drawn = ghost.from ? boxOf(ghost.from, ghost.at) : null;
  const rect = drawn && drawn.w >= 16 && drawn.h >= 16 ? { x: drawn.x * zoom, y: drawn.y * zoom, w: drawn.w * zoom, h: drawn.h * zoom } : { x: ghost.at.x * zoom - 66, y: ghost.at.y * zoom - 66, w: 132, h: 132 };
  return (
    <div class={`${box(rect)} rounded border border-accent bg-accent/8`}>
      <img src={imageSrc(ghost.path)} class="size-full opacity-80" />
    </div>
  );
}

const zoomed = (rect: Rect, zoom: number): Rect => ({ x: rect.x * zoom, y: rect.y * zoom, w: rect.w * zoom, h: rect.h * zoom });

function Covers(props: { doc: DocumentStore; page: number; zoom: number }) {
  const { doc, page, zoom } = props;
  const covers = doc.lifts.on(page);
  const shown = new Set(covers.flatMap(({ picture, older }) => [picture?.under, older?.under]));
  const warm = doc.lifts.warm(page).flatMap(({ under, object }) => [under, object]).filter((path) => !shown.has(path));
  const layer = (picture: Picture | null) => (picture ? <img key={picture.under} src={imageSrc(picture.under)} class={box(zoomed(placeOf(picture), zoom))} /> : null);
  return (
    <div class="absolute left-0 top-0">
      {warm.map((path) => (
        <img key={`warm-${path}`} src={imageSrc(path)} class="absolute left-0 top-0 size-px opacity-0" />
      ))}
      {covers.flatMap(({ picture, older }) => [layer(older), layer(picture)])}
    </div>
  );
}

function asPicture(entry: { cover: Cover; style: MarkStyle | null; moved: boolean }): boolean {
  return entry.cover.picture !== null && (!entry.style || (entry.moved && entry.style.shape === "text"));
}

function Carried(props: { doc: DocumentStore; page: number; zoom: number }) {
  const { doc, page, zoom } = props;
  const out: Array<{ id: string; path: string; rect: Rect }> = [];
  const add = (id: string, cover: Cover, rect: Rect) => {
    if (cover.picture) out.push({ id, path: cover.picture.object, rect: carriedArea(placeOf(cover.picture), cover.rect, rect) });
  };
  for (const entry of doc.pendingOverlays) if (entry.kind === "lifted" && entry.page === page && doc.showsPending(entry) && asPicture(entry)) add(entry.id, entry.cover, entry.rect);
  const selected = doc.selectedAnnot;
  const moves = selected?.page === page ? doc.movesNow() : null;
  if (selected && moves?.cover && (!selected.style || (moves.object && selected.style.shape === "text"))) add("moving", moves.cover, selected.rect);
  return (
    <div class="absolute left-0 top-0">
      {out.map((entry) => (
        <img key={`object-${entry.path}`} src={imageSrc(entry.path)} class={box(zoomed(entry.rect, zoom))} />
      ))}
    </div>
  );
}

function Page(props: { doc: DocumentStore; layout: Layout; page: number; inset: number }) {
  const { doc, layout, page, inset } = props;
  const rect = pageRect(layout, page);
  const zoom = layout.zoom;
  const paper = paperStyle(doc.paper, doc.themeDark, doc.pageColor);
  const view: Rect = { x: doc.scroll.x - rect.x - OVERSCAN, y: doc.scroll.y - rect.y - OVERSCAN, w: doc.viewport.width + 2 * OVERSCAN, h: doc.viewport.height + 2 * OVERSCAN };
  const sharp = isGrid(layout.arrange)
    ? []
    : doc.sharpTilesFor(page).filter((tile) => {
        const frame = tileFrame(layout, tile.scaleQ, { x: tile.x, y: tile.y, w: tile.w, h: tile.h });
        return frame.x < view.x + view.w && frame.x + frame.w > view.x && frame.y < view.y + view.h && frame.y + frame.h > view.y;
      });
  const pointer = (event: Pointer) => ({
    page,
    point: { x: event.x / zoom, y: event.y / zoom },
    clickCount: event.clickCount ?? 1,
    shift: !!event.modifiers?.shift,
    alt: !!event.modifiers?.alt,
    pressed: event.pressed !== false,
  });
  const card = { x: rect.x, y: rect.y + inset, w: rect.w, h: rect.h };
  const { commands, words } = overlay(doc, page, zoom, paper.pageHex);
  return (
    <div key={`page-${page}`} class={`${box(card)} border ${paper.pageEdgeClass} shadow-lg overflow-hidden ${paper.pageBgClass}`}>
      {doc.previewsFor(page).map((tile) =>
        tile.path ? <img key={`preview-${tile.key}`} src={imageSrc(tile.path)} class="absolute left-0 top-0 size-full" /> : <div key={`preview-${tile.key}`} class={`absolute inset-0 bg-[${tile.solid ?? paper.pageHex}]`} />,
      )}
      {sharp.map((tile) => {
        const frame = tileFrame(layout, tile.scaleQ, { x: tile.x, y: tile.y, w: tile.w, h: tile.h });
        if (!tile.path) return <div key={`tile-${tile.key}`} class={`${box(frame)} bg-[${tile.solid ?? paper.pageHex}]`} />;
        return <img key={`tile-${tile.key}`} src={imageSrc(tile.path)} class={box(frame)} />;
      })}
      <Covers key="covers" doc={doc} page={page} zoom={zoom} />
      <Canvas
        key="marks"
        class={`absolute inset-0 ${cursorFor(doc)}`}
        commands={commands}
        onPointerDown={(event: Pointer) => doc.pointerDown(pointer(event))}
        onPointerMove={(event: Pointer) => doc.pointerMove(pointer(event))}
        onPointerUp={(event: Pointer) => doc.pointerUp(pointer(event))}
      />
      {words.map((written) => (
        <Words written={written} zoom={zoom} />
      ))}
      <Carried key="carried" doc={doc} page={page} zoom={zoom} />
      <InlineText doc={doc} page={page} zoom={zoom} />
      <ImageGhost key="image-ghost" doc={doc} page={page} zoom={zoom} />
    </div>
  );
}

function PageLabel(props: { doc: DocumentStore; layout: Layout; page: number; inset: number }) {
  const rect = pageRect(props.layout, props.page);
  const current = props.page === props.doc.page;
  return (
    <div key={`label-${props.page}`} class={`absolute left-[${px(rect.x)}] top-[${px(rect.y + rect.h + props.inset + 2)}] w-[${px(rect.w)}] h-[${px(LABEL - 2)}] flex flex-row justify-center`}>
      <div class={current ? "text-[11px] font-semibold text-accent" : "text-[11px] font-medium text-muted"}>{`${props.page + 1}`}</div>
    </div>
  );
}

const TOOLBAR_CLEARANCE = 58;
const SWATCHES = 180;
const BAR_RULE = 17;
const ACTION_WIDTH = 96;
const DELETE_WIDTH = 78;
const HINT_WIDTH = 92;
const LAYERS_WIDTH = 58;

function barPlace(doc: DocumentStore, layout: Layout, inset: number, width: number, height: number, first: Rect, last: Rect): { x: number; y: number } {
  const seen = doc.viewport.width > 0 ? doc.viewport.width : layout.width;
  const x = Math.max(doc.scroll.x + doc.side + 8, Math.min(doc.scroll.x + seen - 8 - width, first.x + first.w / 2 - width / 2));
  const above = first.y + inset - height - 8;
  return { x, y: above < doc.scroll.y + inset + (doc.toolbarEdge === "top" ? TOOLBAR_CLEARANCE : 8) ? last.y + last.h + inset + 10 : above };
}

function SelectionBar(props: { doc: DocumentStore; layout: Layout; inset: number }) {
  const { doc, layout, inset } = props;
  const selection = doc.selection;
  if (!selection || !selection.rects.length || doc.isPressing() || doc.isZooming()) return <Presence id="selection-bar" open={false} away={{ y: 4 }} />;
  const first = rectToView(layout, selection.page, selection.rects[0]);
  const last = rectToView(layout, selection.page, selection.rects[selection.rects.length - 1]);
  const narrow = doc.viewport.width > 0 && doc.beside < pillWidth(doc, false, false) + 24;
  const at = barPlace(doc, layout, inset, pillWidth(doc, false, narrow), 36, first, last);
  return (
    <Presence id="selection-bar" open at={{ y: 0 }} class="absolute">
      <div class={`absolute left-[${px(at.x)}] top-[${px(at.y)}]`} onMouseDown={() => doc.blockCanvasPointer()}>
        <SelectionPill doc={doc} read={false} narrow={narrow} />
      </div>
    </Presence>
  );
}

function markAction(selected: SelectedAnnot, contents: string): string | null {
  if (selected.source !== "annot") return null;
  if (selected.kind === "freetext") return "Edit Text";
  if (!canHoldNote(selected.kind)) return null;
  return contents.trim() ? "Edit Note" : "Add Note";
}

function SelectedAnnotBar(props: { doc: DocumentStore; layout: Layout; inset: number }) {
  const { doc, layout, inset } = props;
  const selected = doc.selectedAnnot;
  if (!selected || selected.mode !== "idle" || doc.draft || doc.isZooming() || (showsPanel(doc) && selected.style)) return <Presence id="mark-bar" open={false} away={{ y: 4 }} />;
  const colors = selected.source === "annot" && canRecolor(selected.kind) && !showsPanel(doc) ? (isTextMark(selected.kind) ? HIGHLIGHT_COLORS : INK_COLORS.slice(0, 6)) : null;
  const action = markAction(selected, doc.annots.find((annot) => annot.id === selected.id)?.contents ?? "");
  const hint = colors || selected.style ? null : selected.source === "redaction" ? "Redaction" : "Drag to move";
  const width = 8 + (colors ? SWATCHES + BAR_RULE : 0) + (action ? ACTION_WIDTH + BAR_RULE : 0) + (hint ? HINT_WIDTH + BAR_RULE : 0) + (selected.style ? LAYERS_WIDTH + BAR_RULE : 0) + DELETE_WIDTH;
  const bounds = (rect: Rect) => rectToView(layout, selected.page, rect);
  const first = bounds(selected.rects.length > 1 ? selected.rects[0] : selected.rect);
  const last = bounds(selected.rects.length > 1 ? selected.rects[selected.rects.length - 1] : selected.rect);
  const at = barPlace(doc, layout, inset, width, 36, first, last);
  return (
    <Presence id="mark-bar" open at={{ y: 0 }} class="absolute">
      <div class={`absolute left-[${px(at.x)}] top-[${px(at.y)}]`} onMouseDown={() => doc.blockCanvasPointer()}>
        <GlassBar role="pill" width={width}>
          {hint ? <div class={`w-[${px(HINT_WIDTH)}] pl-2.5 shrink-0 whitespace-nowrap ${TEXT.quiet}`}>{hint}</div> : null}
          {hint ? <Divider /> : null}
          {colors ? <Swatches id="annot-color" colors={colors} value={selected.color} wheel={{ image: wheelImage(), active: doc.picker?.subject === "selected", onClick: () => doc.togglePicker("selected") }} onSelect={(color) => void doc.recolorSelected(color)} /> : null}
          {colors ? <Divider /> : null}
          {action ? <Button id="annot-note" label={action} icon={selected.kind === "freetext" ? "pencil" : "note.text"} width={ACTION_WIDTH} kind="quiet" small onClick={() => doc.writeOnSelected()} /> : null}
          {action ? <Divider /> : null}
          {selected.style ? <IconButton id="annot-front" icon="square.2.layers.3d.top.filled" disabled={!doc.canRestack("front")} onClick={() => void doc.restack("front")} /> : null}
          {selected.style ? <IconButton id="annot-back" icon="square.2.layers.3d.bottom.filled" disabled={!doc.canRestack("back")} onClick={() => void doc.restack("back")} /> : null}
          {selected.style ? <Divider /> : null}
          <Button id="annot-delete" label="Delete" icon="trash" width={DELETE_WIDTH} kind="danger" small onClick={() => void doc.deleteSelectedAnnot()} />
        </GlassBar>
        {colors && doc.picker?.subject === "selected" ? (
          <div class="absolute left-0 top-[44px]" onMouseDown={() => doc.blockCanvasPointer()}>
            <ColorPicker value={selected.color} swatches={colors} hexText={doc.picker.hex} onText={(text) => doc.typeHex(text)} onMove={() => {}} onDone={(color) => doc.pickColor("selected", color, true)} />
          </div>
        ) : null}
      </div>
    </Presence>
  );
}

const EDITOR_WIDTH = 316;
const OPTION_HEIGHT = 28;
const OPTION_ROOM = 160;

function FieldEditor(props: { doc: DocumentStore; left: number; top: number }) {
  const { doc } = props;
  const edit = doc.fieldEdit;
  const field = edit ? doc.fields.find((entry) => entry.id === edit.fieldId) : null;
  if (!edit || !field) return null;
  const options = field.kind === "choice" ? field.options ?? [] : [];
  const guarded = (run: () => void) => () => {
    doc.blockCanvasPointer();
    run();
  };
  const cancel = () => doc.cancelFieldEdit();
  const confirm = () => void doc.commitFieldEdit();
  return (
    <div class={`absolute left-[${px(props.left)}] top-[${px(props.top)}]`} onMouseDown={() => doc.blockCanvasPointer()}>
      <GlassPopover width={EDITOR_WIDTH} pad="form">
        <div class="flex flex-row items-center gap-1.5 h-5">
          <Icon name="square.and.pencil" size={13} color="muted" />
          <div class={`flex-1 min-w-0 truncate ${TEXT.strong}`}>{field.name || "Form Field"}</div>
        </div>
        {options.length ? (
          <ScrollView key="editor-options" direction="vertical" class={`shrink-0 h-[${px(Math.min(OPTION_ROOM, options.length * OPTION_HEIGHT))}]`}>
            <div class="flex flex-col">
              {options.map((option) => (
                <MenuRow id={`option-${option}`} label={option} checked={option === edit.value} onClick={guarded(() => doc.updateFieldEdit(option))} />
              ))}
            </div>
          </ScrollView>
        ) : (
          <Field
            focus
            value={edit.value}
            placeholder={field.name || "Enter value…"}
            onChange={(value) => doc.updateFieldEdit(value)}
            onCancel={cancel}
            onSubmit={(value) => {
              doc.updateFieldEdit(value);
              confirm();
            }}
          />
        )}
        <div class="flex flex-row items-center gap-1.5 h-7">
          <div class={`flex-1 ${TEXT.caption}`}>Return to save</div>
          <Button id="editor-cancel" label="Cancel" small onClick={guarded(cancel)} />
          <Button id="editor-confirm" label="Fill" kind="primary" small onClick={guarded(confirm)} />
        </div>
      </GlassPopover>
    </div>
  );
}

function Drafts(props: { doc: DocumentStore; layout: Layout; inset: number }) {
  const { doc, layout, inset } = props;
  const field = doc.fieldEdit ? doc.fields.find((entry) => entry.id === doc.fieldEdit?.fieldId) : null;
  const rect = field ? rectToView(layout, field.page, field.rect) : null;
  return (
    <Presence id="field-editor" open={!!rect} at={{ y: 0 }} away={{ y: -6 }}>
      {rect ? <FieldEditor doc={doc} left={Math.max(8, Math.min(layout.width - EDITOR_WIDTH - 8, rect.x))} top={rect.y + rect.h + inset + 6} /> : null}
    </Presence>
  );
}

export function PageCanvas(props: { doc: DocumentStore; mac: boolean; onDrop: (choice: DropChoice, paths: string[], slot: number) => void }) {
  const { doc } = props;
  const layout = doc.layout();
  const base = doc.scrollBase;
  const shift = doc.inset - base;
  const span = windowSpan(layout.height + doc.inset + doc.foot, base);
  const [from, to] = doc.mountedRange();
  const pages: number[] = [];
  for (let page = from; page < to; page++) pages.push(page);
  const paper = paperStyle(doc.paper, doc.themeDark, doc.pageColor);
  const corners = doc.paper === "theme" ? "" : paneLook(doc.themeDark, doc.registry.pane).corners;
  return (
    <div class="relative size-full">
      <ScrollView
        key={doc.asks ? `page-scroll-${doc.asks}` : "page-scroll"}
        direction={doc.keepsStill ? "horizontal" : "both"}
        class={`size-full ${corners} ${paper.deskClass}`}
        scrollTop={doc.target.top - base}
        scrollLeft={doc.target.left}
        scrollNonce={doc.target.nonce}
        onViewport={(event: Viewport) => doc.setViewport(event)}
        {...pinching(doc)}
        onWheel={(event: Wheel) => {
          doc.yieldScroll();
          if (!event.modifiers?.platform && !event.modifiers?.control) return;
          const amount = event.unit === "lines" ? event.dy * 16 : event.dy;
          doc.pinch(-amount * 0.0045, { x: event.localX, y: event.localY });
        }}
        onFileDrag={(event: FileDrag) => doc.dragFiles(event)}
        onFileDrop={(event: FileLanding) => void doc.dropFiles(event)}
      >
        <div class={`relative w-[${px(layout.width)}] h-[${px(span)}]`}>
          <div key="desk" class="absolute inset-0" onMouseDown={() => doc.pressDesk()} />
          {pages.map((page) => (
            <Page key={`p-${page}`} doc={doc} layout={layout} page={page} inset={shift} />
          ))}
          {isGrid(layout.arrange) && !doc.isZooming() ? pages.map((page) => <PageLabel key={`l-${page}`} doc={doc} layout={layout} page={page} inset={shift} />) : null}
          <div key="canvas-overlays" class="absolute left-0 top-0">
            <NoteLayer key="notes" doc={doc} board={doc.notes(layout)} shift={shift} mac={props.mac} />
            <div key="bars" class="absolute left-0 top-0">
              <SelectionBar doc={doc} layout={layout} inset={shift} />
              <SelectedAnnotBar doc={doc} layout={layout} inset={shift} />
            </div>
            <div key="gaps" class="absolute left-0 top-0">
              <InsertGaps doc={doc} gaps={pageGaps(layout, from, to)} shift={shift} />
            </div>
            <div key="drafts" class="absolute left-0 top-0">
              <Drafts doc={doc} layout={layout} inset={shift} />
            </div>
            <div key="drops" class="absolute left-0 top-0">
              <DropLayer doc={doc} layout={layout} shift={shift} onChoose={props.onDrop} />
            </div>
          </div>
        </div>
      </ScrollView>
      {doc.tool === "hand" ? (
        <Canvas
          key="hand"
          class={`absolute inset-0 ${doc.panning ? "cursor-grabbing" : "cursor-grab"}`}
          onPointerDown={(event: Pan) => doc.startPan(event.x, event.y)}
          onPointerMove={(event: Pan) => (event.pressed ? doc.movePan(event.x, event.y) : doc.endPan())}
          onPointerUp={() => doc.endPan(true)}
        />
      ) : null}
    </div>
  );
}

export function DocumentStatus(props: { doc: DocumentStore; onOriginal: () => void }) {
  const { doc } = props;
  if (doc.status === "error" && doc.problem) {
    return (
      <div class="flex flex-col size-full">
        <EmptyNote icon="exclamationmark.triangle" title={doc.problem.title} detail={doc.problem.message}>
          <Button id="status-original" label="Use the Original Viewer" onClick={() => props.onOriginal()} />
          <Button id="status-retry" label="Try Again" kind="primary" onClick={() => void doc.retry()} />
        </EmptyNote>
      </div>
    );
  }
  return (
    <div class="flex flex-col size-full">
      <EmptyNote icon="doc.text" title={`Opening ${doc.name}…`} detail={doc.received > 0 ? `${bytes(doc.received)} downloaded` : undefined} />
    </div>
  );
}
