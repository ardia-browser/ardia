import { STACK_WIDTH } from "../read.ts";
import type { DocumentStore } from "../store.ts";
import { Button, Divider, GlassBar, GlassPopover, IconButton, MenuRow } from "../ui/index.ts";

type Entry = { id: string; icon: string; label: string; width: number; swatch?: boolean; run: () => void };

const ICON = 28;
const RULE = 13;
const GAP = 2;
const EDGE = 8;

function entries(doc: DocumentStore, read: boolean): Entry[] {
  const link: Entry[] = read && doc.readLink ? [{ id: "link", icon: "arrow.up.right", label: "Open Link", width: 94, run: () => void doc.openReadLink() }] : [];
  return [
    ...link,
    { id: "highlight", icon: "highlighter", label: "Highlight", width: 92, swatch: true, run: () => void (read ? doc.highlightRead() : doc.markSelection("highlight")) },
    { id: "note", icon: "note.text", label: "Add Note", width: 92, run: () => void (read ? doc.noteOnRead() : doc.noteOnSelection()) },
    { id: "copy", icon: "doc.on.doc", label: "Copy", width: 68, run: () => void doc.copySelection(false) },
    { id: "search", icon: "magnifyingglass", label: "Search in Split", width: 122, run: () => void doc.searchSelection() },
  ];
}

export function pillWidth(doc: DocumentStore, read: boolean, narrow: boolean): number {
  const list = entries(doc, read);
  const marks = read ? 0 : 3 * (ICON + GAP) + RULE + GAP;
  return EDGE + marks + list.reduce((sum, entry) => sum + (narrow ? ICON : entry.width), 0) + GAP * (list.length - 1);
}

const ROW = 28;
const STACK_PAD = 5;

export function stackHeight(doc: DocumentStore): number {
  return entries(doc, true).length * ROW + 2 * STACK_PAD;
}

export function SelectionPill(props: { doc: DocumentStore; read: boolean; narrow: boolean; stacked?: boolean }) {
  const { doc, read, narrow } = props;
  const press = (run: () => void) => () => {
    doc.blockCanvasPointer();
    run();
  };
  if (props.stacked) {
    return (
      <GlassPopover width={STACK_WIDTH}>
        {entries(doc, read).map((entry) => (
          <MenuRow id={`sel-${entry.id}`} icon={entry.icon} swatch={entry.swatch ? doc.color : undefined} label={entry.label} onClick={press(entry.run)} />
        ))}
      </GlassPopover>
    );
  }
  return (
    <GlassBar role="pill" width={pillWidth(doc, read, narrow)}>
      {read ? null : (
        <div class="flex flex-row items-center gap-0.5 shrink-0">
          <IconButton id="sel-underline" icon="underline" onClick={press(() => void doc.markSelection("underline"))} />
          <IconButton id="sel-strike" icon="strikethrough" onClick={press(() => void doc.markSelection("strikeout"))} />
          <IconButton id="sel-redact" icon="eye.slash" onClick={press(() => void doc.markSelection("redact"))} />
          <Divider />
        </div>
      )}
      {entries(doc, read).map((entry) => (narrow ? <IconButton id={`sel-${entry.id}`} icon={entry.icon} onClick={press(entry.run)} /> : <Button id={`sel-${entry.id}`} label={entry.label} icon={entry.swatch ? undefined : entry.icon} swatch={entry.swatch ? doc.color : undefined} width={entry.width} kind="quiet" small onClick={press(entry.run)} />))}
    </GlassBar>
  );
}
