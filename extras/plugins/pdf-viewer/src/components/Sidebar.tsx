import { Icon, ScrollView } from "ardia/widgets";
import { bytes, imageSrc, kindLabel, middleTruncate, paperStyle, pointsToSize, px } from "../look.ts";
import { listedNotes } from "../note-list.ts";
import { OUTLINE_ROW, currentOutlineId, outlineRows } from "../outline.ts";
import type { OutlineRow } from "../outline.ts";
import type { DocumentStore } from "../store.ts";
import { whenLabel } from "../when.ts";
import { THUMB_FRAME, THUMB_GAP, THUMB_LABEL, THUMB_TOP, THUMB_WIDTH, gridWindow, spacers, stackWindow, thumbHeight, thumbStack } from "../thumbs.ts";
import type { Annot, SidebarTab } from "../types.ts";
import type { SetUi, Ui } from "../view-state.ts";
import { Button, CONTAIN, EmptyNote, IconButton, ListRow, Nearness, Plate, Presence, Press, Rule, SectionLabel, SegmentedControl, Surface, TEXT } from "../ui/index.ts";
import { InsertGaps } from "./InsertGaps.tsx";
import { thumbGaps } from "../gaps.ts";

type Props = { doc: DocumentStore; ui: Ui; setUi: SetUi };
type Viewport = { scrollTop: number; viewportHeight: number };

export const SIDEBAR_WIDTH = 256;

export function Spacer(props: { id: string; height: number }) {
  return (
    <div class="flex flex-col shrink-0">
      {spacers(props.height).map((height, index) => (
        <div key={`${props.id}-${index}`} class={`w-px shrink-0 h-[${px(height)}]`} />
      ))}
    </div>
  );
}

function PageActions(props: { doc: DocumentStore; page: number; visible: boolean }) {
  const { doc, page, visible } = props;
  const count = doc.sizes.length;
  const action = (id: string, icon: string, run: () => void, disabled = false, danger = false) => <IconButton id={`page-${id}`} icon={icon} size="s" danger={danger} disabled={disabled} claims onClick={run} />;
  return (
    <Presence id={`page-actions-${page}`} open={visible} class="absolute bottom-2 left-0 right-0 flex flex-row justify-center">
      <Plate round class="p-[2px]">
        {action("rotate-left", "rotate.left", () => void doc.rotatePages([page], -90))}
        {action("rotate-right", "rotate.right", () => void doc.rotatePages([page], 90))}
        {action("insert", "plus", () => void doc.insertBlank(page))}
        {action("up", "arrow.up", () => void doc.movePage(page, -1), page === 0)}
        {action("down", "arrow.down", () => void doc.movePage(page, 1), page >= count - 1)}
        {action("delete", "trash", () => void doc.deletePages([page]), count < 2, true)}
      </Plate>
    </Presence>
  );
}

function Pages(props: Props) {
  const { doc, ui, setUi } = props;
  const stack = thumbStack(doc.sizes);
  const { from, to, before, after } = stackWindow(stack, ui.thumbScroll - THUMB_TOP, ui.thumbHeight);
  const paper = paperStyle(doc.paper, doc.themeDark, doc.pageColor);
  const pages = Array.from({ length: Math.max(0, to - from) }, (_, index) => from + index);
  return (
    <ScrollView
      key="sidebar-pages"
      direction="vertical"
      class="flex-1 min-h-0"
      onViewport={(event: Viewport) => {
        if (Math.abs(event.scrollTop - ui.thumbScroll) > 40 || event.viewportHeight !== ui.thumbHeight) setUi({ thumbScroll: event.scrollTop, thumbHeight: event.viewportHeight });
      }}
    >
      <div class={`flex flex-col items-center pt-[${px(THUMB_TOP)}] pb-3`}>
        <Spacer id="thumbs-before" height={before} />
        <div class="relative flex flex-col items-center shrink-0">
          {pages.map((page) => {
            doc.needThumb(page);
            const active = page === doc.page;
            const hovered = ui.hoveredThumb === page;
            const thumb = doc.thumbs.get(page);
            const ring = active ? "border-accent" : hovered ? "border-border" : "border-transparent";
            return (
              <Press id={`thumb-${page}`} class={`flex flex-col items-center shrink-0 pb-[${px(THUMB_GAP)}]`} wash="none" yields onHover={(hovered) => setUi((current) => ({ hoveredThumb: hovered ? page : current.hoveredThumb === page ? null : current.hoveredThumb }))} onPress={() => doc.goToPage(page)}>
                <div class={`relative w-[${px(THUMB_WIDTH + THUMB_FRAME)}] h-[${px(thumbHeight(doc.sizes[page]) + THUMB_FRAME)}] p-[2px] rounded-lg border-2 ${ring}`}>
                  <div class={`relative size-full rounded shadow-sm ${paper.pageBgClass}`}>
                    {thumb && thumb.path ? <img src={imageSrc(thumb.path)} class="absolute left-0 top-0 size-full rounded" /> : null}
                    {thumb && !thumb.path && thumb.solid ? <div class={`absolute inset-0 rounded bg-[${thumb.solid}]`} /> : null}
                    <div class="absolute inset-0 rounded border border-border" />
                  </div>
                  <PageActions doc={doc} page={page} visible={hovered} />
                </div>
                <div class={`flex flex-row items-end justify-center h-[${px(THUMB_LABEL)}] text-[11px] ${active ? "font-semibold text-accent" : "font-medium text-muted"}`}>{`${page + 1}`}</div>
              </Press>
            );
          })}
          <InsertGaps doc={doc} gaps={thumbGaps(stack, from, to)} />
        </div>
        <Spacer id="thumbs-after" height={after} />
      </div>
    </ScrollView>
  );
}

function OutlineLine(props: Props & { row: OutlineRow; current: boolean }) {
  const { doc, ui, setUi, current } = props;
  const { item, depth, open } = props.row;
  return (
    <Press
      id={item.id}
      class={`flex flex-row items-center gap-1 shrink-0 h-[${px(OUTLINE_ROW)}] pr-2.5 rounded-lg pl-[${px(Math.min(depth, 6) * 12 + 4)}]`}
      wash={current ? "on" : "rest"}
      yields
      onPress={() => {
        if (item.page !== null || item.url) void doc.followLink(item);
        else if (item.children.length) setUi({ outlineOpen: { ...ui.outlineOpen, [item.id]: !open } });
      }}
    >
      {item.children.length ? (
        <Press id={`${item.id}-toggle`} class="flex flex-row items-center justify-center size-5 shrink-0 rounded" claims onPress={() => setUi({ outlineOpen: { ...ui.outlineOpen, [item.id]: !open } })}>
          <Icon name={open ? "chevron.down" : "chevron.right"} size={9} color="muted" />
        </Press>
      ) : (
        <div class="size-5 shrink-0" />
      )}
      <div class={`flex-1 min-w-0 truncate text-[13px] text-foreground ${current || depth === 0 ? "font-medium" : ""}`}>{item.title}</div>
      {item.page !== null ? <div class={`shrink-0 ${TEXT.caption}`}>{`${item.page + 1}`}</div> : null}
    </Press>
  );
}

function Outline(props: Props) {
  const { doc, ui, setUi } = props;
  if (doc.outline === null || doc.outlineLoading) return <EmptyNote icon="list.bullet" title="Reading the outline…" />;
  if (!doc.outline.length) {
    return (
      <EmptyNote icon="list.bullet" title="No Outline" detail="This PDF has no bookmarks. One can be built from its headings.">
        <Button id="outline-build" label="Build Outline" kind="primary" small onClick={() => void doc.loadOutline(true)} />
      </EmptyNote>
    );
  }
  const rows = outlineRows(doc.outline, ui.outlineOpen);
  const seen = gridWindow(rows.length, 1, OUTLINE_ROW, ui.outlineScroll, ui.thumbHeight);
  const current = currentOutlineId(doc.outline, doc.page);
  return (
    <ScrollView
      key="sidebar-outline"
      direction="vertical"
      class="flex-1 min-h-0"
      onViewport={(event: Viewport) => {
        if (Math.abs(event.scrollTop - ui.outlineScroll) > 40 || event.viewportHeight !== ui.thumbHeight) setUi({ outlineScroll: event.scrollTop, thumbHeight: event.viewportHeight });
      }}
    >
      <div class="flex flex-col px-2 pb-3">
        <Spacer id="outline-before" height={seen.before} />
        {rows.slice(seen.from, seen.to).map((row) => (
          <OutlineLine {...props} row={row} current={row.item.id === current} />
        ))}
        <Spacer id="outline-after" height={seen.after} />
      </div>
    </ScrollView>
  );
}

function NoteRow(props: { doc: DocumentStore; annot: Annot; height: number }) {
  const { doc, annot, height } = props;
  const text = annot.contents.trim();
  const detail = [text ? annot.author ?? kindLabel(annot.kind) : annot.author, annot.resolved ? "Resolved" : whenLabel(annot.modified, Date.now())].filter(Boolean).join(" · ");
  const chosen = doc.focusedNote === annot.id || doc.draft?.annotId === annot.id || doc.selectedAnnot?.id === annot.id;
  return (
    <Press
      id={`annot-${annot.id}`}
      class={`flex flex-row items-start gap-2.5 shrink-0 h-[${px(height)}] overflow-hidden pl-2.5 pr-1.5 py-2 rounded-lg`}
      wash={chosen ? "on" : "rest"}
      yields
      onHover={(hovered) => {
        if (hovered) doc.hoverNote(annot.id);
        else if (doc.hoveredNote === annot.id) doc.hoverNote(null);
      }}
      onPress={() => doc.selectMark(annot.id)}
    >
      <div class={`mt-[5px] size-2 shrink-0 rounded-full border border-border bg-[${annot.color}]`} />
      <div class="flex flex-col flex-1 min-w-0 gap-0.5">
        <div class={`line-clamp-3 leading-[18px] text-[13px] ${annot.resolved ? "text-muted" : "text-foreground"}`}>{text || kindLabel(annot.kind)}</div>
        {detail ? <div class={`truncate ${TEXT.caption}`}>{detail}</div> : null}
      </div>
      <IconButton id={`annot-delete-${annot.id}`} icon="trash" size="s" claims onClick={() => void doc.deleteAnnot(annot.id)} />
    </Press>
  );
}

function Notes(props: Props) {
  const { doc, ui, setUi } = props;
  const { rows, stack } = listedNotes(doc.annots);
  if (!rows.length) return <EmptyNote icon="note.text" title="No Notes Yet" detail="Highlights, notes, drawings and signatures you add show up here." />;
  const seen = stackWindow(stack, ui.notesScroll, ui.thumbHeight);
  return (
    <ScrollView
      key="sidebar-notes"
      direction="vertical"
      class="flex-1 min-h-0"
      onViewport={(event: Viewport) => {
        if (Math.abs(event.scrollTop - ui.notesScroll) > 40 || event.viewportHeight !== ui.thumbHeight) setUi({ notesScroll: event.scrollTop, thumbHeight: event.viewportHeight });
      }}
    >
      <div class="flex flex-col px-2 pb-3">
        <Spacer id="notes-before" height={seen.before} />
        {rows.slice(seen.from, seen.to).map((row) =>
          row.annot ? (
            <NoteRow key={`note-${row.annot.id}`} doc={doc} annot={row.annot} height={row.height} />
          ) : (
            <Press id={`notes-${row.page}`} class={`flex flex-col justify-end shrink-0 h-[${px(row.height)}] px-2.5 pb-1 ${TEXT.heading}`} wash="none" onPress={() => doc.goToPage(row.page)}>{`Page ${row.page + 1}`}</Press>
          ),
        )}
        <Spacer id="notes-after" height={seen.after} />
      </div>
    </ScrollView>
  );
}

function Layers(props: Props) {
  const { doc } = props;
  return (
    <ScrollView key="sidebar-layers" direction="vertical" class="flex-1 min-h-0">
      <div class="flex flex-col px-2 pb-3">
        {doc.layers.map((layer) => (
          <ListRow id={`layer-${layer.id}`} icon={layer.visible ? "eye" : "eye.slash"} label={layer.name} muted={!layer.visible} checked={layer.visible} onClick={() => void doc.toggleLayer(layer.id)} />
        ))}
      </div>
    </ScrollView>
  );
}

function Fact(props: { label: string; value: string | null }) {
  if (!props.value) return null;
  return (
    <div class="flex flex-row gap-2 px-2 py-[5px]">
      <div class={`w-[68px] shrink-0 ${TEXT.quiet}`}>{props.label}</div>
      <div class="flex-1 min-w-0 text-[12px] text-foreground">{props.value}</div>
    </div>
  );
}

function Info(props: Props) {
  const { doc } = props;
  const info = doc.info;
  const size = doc.sizes[doc.page];
  const actions = [
    { id: "ocr", icon: "text.viewfinder", label: "Recognize Text on This Page", run: () => void doc.runOcr(doc.page) },
    { id: "markdown", icon: "doc.plaintext", label: "Export as Markdown…", run: () => void doc.exportMarkdown() },
    { id: "print", icon: "printer", label: "Print…", run: () => void doc.print() },
  ];
  return (
    <ScrollView key="sidebar-info" direction="vertical" class="flex-1 min-h-0">
      <div class="flex flex-col px-2 pb-3">
        <div class={`px-2 pt-1 pb-1.5 ${TEXT.strong}`}>{middleTruncate(doc.name, 30)}</div>
        <Fact label="Title" value={info?.title ?? null} />
        <Fact label="Author" value={info?.author ?? null} />
        <Fact label="Subject" value={info?.subject ?? null} />
        <Fact label="Pages" value={`${doc.sizes.length}`} />
        <Fact label="Page size" value={size ? pointsToSize(size.w, size.h) : null} />
        <Fact label="Made with" value={info?.producer ?? null} />
        <Fact label="Security" value={info?.encrypted ? "Password protected" : null} />
        {doc.attachments.length ? (
          <div class="flex flex-col pt-2">
            <SectionLabel text="Attachments" />
            {doc.attachments.map((file) => (
              <ListRow id={`file-${file.index}`} icon="paperclip" label={middleTruncate(file.name, 24)} detail={bytes(file.size)} onClick={() => void doc.saveAttachment(file.name)} />
            ))}
          </div>
        ) : null}
        <Rule class="mx-2 my-2" />
        {actions.map((action) => (
          <ListRow id={`info-${action.id}`} icon={action.icon} label={action.label} onClick={action.run} />
        ))}
      </div>
    </ScrollView>
  );
}

export function Sidebar(props: Props) {
  const { doc } = props;
  const tab = doc.sidebarTab === "layers" && !doc.layers.length ? "pages" : doc.sidebarTab;
  const choices: Array<{ id: SidebarTab; label: string }> = [
    { id: "pages", label: "Pages" },
    { id: "outline", label: "Outline" },
    { id: "notes", label: "Notes" },
    ...(doc.layers.length ? [{ id: "layers" as const, label: "Layers" }] : []),
    { id: "info", label: "Info" },
  ];
  return (
    <div key="sidebar" class="size-full" onHover={(event: { hovered: boolean }) => doc.hoverSidebar(event.hovered)} onMouseDown={() => doc.blockCanvasPointer()}>
      <Surface role="sidebar" class={`${CONTAIN} flex flex-col size-full pb-1.5`}>
        <Nearness />
        <div class="flex flex-row justify-center py-[7px] shrink-0">
          <SegmentedControl id="sidebar-tabs" dense value={tab} choices={choices} width={SIDEBAR_WIDTH - 16} onSelect={(next) => doc.setSidebarTab(next)} />
        </div>
        {tab === "pages" ? <Pages {...props} /> : null}
        {tab === "outline" ? <Outline {...props} /> : null}
        {tab === "notes" ? <Notes {...props} /> : null}
        {tab === "layers" ? <Layers {...props} /> : null}
        {tab === "info" ? <Info {...props} /> : null}
      </Surface>
    </div>
  );
}
