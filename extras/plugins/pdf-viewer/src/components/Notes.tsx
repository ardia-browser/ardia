import { Animated, Canvas } from "ardia/widgets";
import { px, withAlpha } from "../look.ts";
import { isPin, isTextMark } from "../marks.ts";
import { NEW_NOTE, NOTE_LINE, OPEN_LINES, QUIET_LINES, THREAD_MOST } from "../notes.ts";
import { whenLabel } from "../when.ts";
import type { NoteBoard, NoteCard } from "../notes.ts";
import { HIGHLIGHT_COLORS } from "../store.ts";
import type { DocumentStore } from "../store.ts";
import { Button, IconButton, Press, Surface, Swatches, TEXT, TextArea, hostWraps } from "../ui/index.ts";
import type { Hover } from "../ui/index.ts";

type CardProps = { doc: DocumentStore; card: NoteCard; margin: boolean; mac: boolean };

function guarded(doc: DocumentStore, run: () => void): () => void {
  return () => {
    doc.blockCanvasPointer();
    run();
  };
}

function Writer(props: CardProps) {
  const { doc, card, mac } = props;
  const text = doc.draft?.text ?? "";
  const annot = card.annot;
  const pin = !annot || isPin(annot.kind);
  const color = annot?.color ?? doc.color;
  const ready = text.trim().length > 0 || (!!annot && isTextMark(annot.kind));
  const save = () => {
    if (ready) void doc.commitDraft();
  };
  return (
    <div class="flex flex-col gap-2 p-[9px]">
      <TextArea
        key="note-text"
        focus
        rows={3}
        maxRows={10}
        value={text}
        placeholder="Write a note…"
        onChange={(value) => doc.updateDraft(value)}
        onSubmit={(value) => {
          doc.updateDraft(value);
          if (value.trim() || !pin) void doc.commitDraft();
        }}
        onCancel={() => doc.cancelDraft()}
      />
      {pin ? <Swatches id="note-color" size={22} colors={HIGHLIGHT_COLORS} value={color} onSelect={(next) => guarded(doc, () => (annot ? void doc.recolorNote(annot.id, next) : doc.setColor(next)))()} /> : null}
      <div class="flex flex-row items-center h-7">
        <div class={`flex-1 min-w-0 truncate pl-0.5 ${TEXT.caption}`}>{hostWraps() ? (mac ? "⌘↩ to save" : "Ctrl+Enter") : "Return to save"}</div>
        <Button id="note-cancel" label="Cancel" kind="quiet" small onClick={guarded(doc, () => doc.cancelDraft())} />
        <Button id="note-save" label={annot ? "Save" : "Add"} kind="primary" small disabled={!ready} onClick={guarded(doc, save)} />
      </div>
    </div>
  );
}

function Reader(props: CardProps) {
  const { doc, card, margin } = props;
  const annot = card.annot;
  if (!annot) return null;
  const open = card.state === "open";
  const text = annot.contents.trim();
  const lines = open ? OPEN_LINES : QUIET_LINES;
  const press = guarded(doc, () => doc.openNote(annot.id, open || !margin));
  const stamp = annot.resolved ? "Resolved" : whenLabel(annot.modified, Date.now());
  const thread = open ? annot.thread.slice(-THREAD_MOST) : [];
  return (
    <div class="flex flex-col px-[11px] py-[9px]">
      <div class="flex flex-row items-center gap-1.5 h-[28px]">
        <div class={`size-2 shrink-0 rounded-full border border-border bg-[${annot.color}]`} />
        <Press id="note-who" class="flex flex-col justify-center flex-1 min-w-0" wash="none" onPress={press}>
          <div class="truncate text-[12px] leading-[14px] font-semibold text-foreground">{annot.author ?? "Note"}</div>
          {stamp ? <div class={`truncate ${TEXT.tiny}`}>{stamp}</div> : null}
        </Press>
        {open ? (
          <div class="flex flex-row items-center shrink-0">
            {doc.skills.edits.has("resolve") ? <IconButton id="note-resolve" icon={annot.resolved ? "arrow.uturn.backward" : "checkmark"} size="s" onClick={guarded(doc, () => void doc.resolveNote(annot.id, !annot.resolved))} /> : null}
            <IconButton id="note-edit" icon="pencil" size="s" onClick={guarded(doc, () => doc.openNote(annot.id, true))} />
            <IconButton id="note-delete" icon="trash" size="s" danger onClick={guarded(doc, () => void doc.deleteAnnot(annot.id))} />
          </div>
        ) : null}
      </div>
      <Press id="note-body" class="flex flex-col" wash="none" onPress={press}>
        <div class={`line-clamp-${lines} text-[12px] leading-[${px(NOTE_LINE)}] ${text ? "text-foreground" : "text-muted"}`}>{text || "Add a note…"}</div>
        {thread.map((reply) => (
          <div class={`truncate h-[18px] pl-3 ${TEXT.caption}`}>{reply.author ? `${reply.author}: ${reply.text}` : reply.text}</div>
        ))}
      </Press>
    </div>
  );
}

function Card(props: CardProps & { shift: number; still: boolean }) {
  const { doc, card, margin, shift, still } = props;
  const active = card.state !== "quiet";
  const hovered = doc.hoveredNote === card.id;
  const body = card.state === "editing" ? <Writer doc={doc} card={card} margin={margin} mac={props.mac} /> : <Reader doc={doc} card={card} margin={margin} mac={props.mac} />;
  const edge = active ? "border-accent/50 shadow-lg" : hovered ? "border-foreground/25 shadow-md" : "border-border shadow-sm";
  return (
    <div key={`note-card-${card.id}`} class={`absolute left-[${px(card.x)}] top-[${px(card.anchor.y + shift)}]`}>
      <Animated x={margin && active ? -6 : 0} y={card.y - card.anchor.y} opacity={1} durationMs={still ? 1 : 140} easing="ease-out" class="absolute">
        <div
          key="card"
          class={`w-[${px(card.w)}]`}
          onMouseDown={() => doc.blockCanvasPointer()}
          onHover={(event: Hover) => {
            if (event.hovered) doc.hoverNote(card.id);
            else if (doc.hoveredNote === card.id) doc.hoverNote(null);
          }}
        >
          {margin ? (
            <div key="plate" class={`rounded-2xl border bg-elevated ${edge} ${active ? "" : "cursor-pointer hover:bg-surface-hover"}`}>{body}</div>
          ) : (
            <Surface role="panel" class="flex flex-col">
              {body}
            </Surface>
          )}
        </div>
      </Animated>
    </div>
  );
}

function Leader(props: { doc: DocumentStore; card: NoteCard; shift: number }) {
  const { card } = props;
  const color = card.annot?.color ?? props.doc.color;
  const from = { x: card.anchor.x + card.anchor.w + 3, y: card.anchor.y + card.anchor.h / 2 };
  const to = { x: card.x - 6, y: card.y + 18 };
  const top = Math.min(from.y, to.y) - 2;
  const width = to.x - from.x;
  if (width < 8) return null;
  const elbow = Math.max(6, width - 14);
  return (
    <Canvas
      class={`absolute left-[${px(from.x)}] top-[${px(top + props.shift)}] w-[${px(width)}] h-[${px(Math.abs(from.y - to.y) + 4)}]`}
      commands={[
        {
          type: "polyline",
          points: [
            [0, from.y - top],
            [elbow, from.y - top],
            [width, to.y - top],
          ],
          stroke: withAlpha(color, 0.75),
          width: 1.5,
        },
      ]}
    />
  );
}

export function NoteLayer(props: { doc: DocumentStore; board: NoteBoard; shift: number; mac: boolean }) {
  const { doc, board, shift } = props;
  const linked = board.margin ? board.cards.find((card) => card.state !== "quiet") ?? board.cards.find((card) => card.id === doc.hoveredNote) : undefined;
  return (
    <div class="absolute left-0 top-0">
      <div key="note-leader" class="absolute left-0 top-0">
        {linked ? <Leader doc={doc} card={linked} shift={shift} /> : null}
      </div>
      {board.cards.map((card) => (
        <Card key={card.id === NEW_NOTE ? "card-new" : `card-${card.id}`} doc={doc} card={card} margin={board.margin} mac={props.mac} shift={shift} still={doc.isZooming()} />
      ))}
    </div>
  );
}
