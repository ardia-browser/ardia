import { Canvas, Icon, ScrollView } from "ardia/widgets";
import type { Size } from "../layout.ts";
import { imageSrc, middleTruncate, px } from "../look.ts";
import { cellAt, clickSelection, cutParts, dropCards, duplicateSelectedCards, extractSelection, formatPagesAsRanges, insertBlankCard, joinParts, movePath, moveSelectedCards, organizeBlocker, rangesOf, removeSelectedCards, rotateSelectedCards, rowWindow, setOf, slotAt, splitPreviewOf, splitRows, toggleExtractPage } from "../organize.ts";
import type { ClickKeys, OrganizeCard, OrganizeState, OrganizeTab, OutlineMode, SplitModeKind, SplitPreviewItem } from "../organize.ts";
import { gridWindow } from "../thumbs.ts";
import type { Thumb } from "../types.ts";
import { Spacer } from "./Sidebar.tsx";
import { Badge, Button, CARD, EmptyNote, Field, FileRow, FormRow, Group, IconButton, Press, SegmentedControl, Sheet, TEXT, innerWidth } from "../ui/index.ts";
import type { Feedback, Room } from "../ui/index.ts";

type Patch = Partial<OrganizeState> | ((current: OrganizeState) => Partial<OrganizeState>);
type Viewport = { scrollTop: number; viewportHeight: number };

export type OrganizeModalProps = {
  room: Room;
  docName: string;
  sizes: Size[];
  thumbs: ReadonlyMap<number, Thumb>;
  busy: boolean;
  feedback: Feedback | null;
  state: OrganizeState;
  onStateChange: (patch: Patch) => void;
  onNeedThumb: (page: number) => void;
  onPickPdfFiles: () => Promise<string[]>;
  onOrganize: () => void;
  onMerge: () => void;
  onSplit: () => void;
  onExtract: () => void;
  onClose: () => void;
};

const WIDTH = 660;
const TALLEST = 620;
const HEIGHT: Record<OrganizeTab, number> = { organize: 580, merge: 460, split: 620, extract: 580 };
const TILE = { w: 100, h: 144, page: 108 };
const TABS: Array<{ id: OrganizeTab; label: string }> = [
  { id: "organize", label: "Organize" },
  { id: "merge", label: "Merge" },
  { id: "split", label: "Split" },
  { id: "extract", label: "Extract" },
];
const OUTLINES: Array<{ id: OutlineMode; label: string }> = [
  { id: "keep", label: "Keep" },
  { id: "files", label: "By File" },
  { id: "none", label: "None" },
];
const SPLITS: Array<{ id: SplitModeKind; label: string }> = [
  { id: "ranges", label: "Ranges" },
  { id: "every", label: "Every N Pages" },
  { id: "all", label: "Every Page" },
];
const ACTION: Record<OrganizeTab, string> = { organize: "Apply", merge: "Merge…", split: "Split…", extract: "Extract…" };

function leaf(path: string): string {
  return path.split(/[/\\]/).pop() || path;
}

type TileFace = { caption: string; note?: string; page: number | null; size: Size; thumb?: Thumb; selected: boolean };
type Pointer = { x: number; y: number; pressed?: boolean; modifiers?: { shift?: boolean; platform?: boolean; control?: boolean } };

function Plate(props: { page: number | null; size: Size; thumb?: Thumb; room: { w: number; h: number }; selected?: boolean }) {
  const zoom = Math.min(props.room.w / Math.max(1, props.size.w), props.room.h / Math.max(1, props.size.h));
  const w = Math.round(props.size.w * zoom);
  const h = Math.round(props.size.h * zoom);
  return (
    <div class={`relative flex flex-row items-center justify-center shrink-0 w-[${px(w)}] h-[${px(h)}] border shadow-sm ${props.thumb?.path ? "" : "bg-white"} ${props.selected ? "border-accent" : "border-border"}`}>
      {props.thumb?.path ? <img src={imageSrc(props.thumb.path)} class="size-full" /> : props.page === null ? null : <div class="text-[13px] font-medium text-[#8a8a96]">{`${props.page + 1}`}</div>}
    </div>
  );
}

function PageTile(props: TileFace & { id: string; faded: boolean }) {
  return (
    <div key={props.id} class={`flex flex-col items-center shrink-0 w-[${px(TILE.w)}] h-[${px(TILE.h)}] ${props.faded ? "opacity-35" : ""}`}>
      <div class={`relative flex flex-row items-center justify-center shrink-0 w-[${px(TILE.w - 6)}] h-[${px(TILE.page)}] rounded-lg ${props.selected ? "bg-accent/18" : ""}`}>
        <Plate page={props.page} size={props.size} thumb={props.thumb} room={{ w: TILE.w - 20, h: TILE.page - 8 }} selected={props.selected} />
        {props.selected ? (
          <div class="absolute top-1 right-1 flex flex-row items-center justify-center size-[18px] rounded-full bg-accent">
            <Icon name="checkmark" size={10} color="accent-foreground" />
          </div>
        ) : null}
        {props.note ? <Badge text={props.note} place="absolute bottom-1 right-1" /> : null}
      </div>
      <div class={`pt-1.5 text-[11px] whitespace-nowrap ${props.selected ? "font-semibold text-accent" : "font-medium text-muted"}`}>{props.caption}</div>
    </div>
  );
}

const EDGE = 34;
const EDGE_STEP = 14;
const DRAG_FROM = 4;
let edgeTimer: ReturnType<typeof setTimeout> | null = null;

function followEdge(onStateChange: (patch: Patch) => void, across: number, count: number): void {
  if (edgeTimer !== null) return;
  edgeTimer = setTimeout(() => {
    edgeTimer = null;
    onStateChange((current) => {
      const press = current.press;
      if (!press?.moving || press.edge === 0) return {};
      const limit = Math.max(0, Math.ceil(count / across) * TILE.h + 8 - current.gridHeight);
      const top = Math.max(0, Math.min(limit, current.gridTop + press.edge * EDGE_STEP));
      if (top === current.gridTop) return {};
      followEdge(onStateChange, across, count);
      const at = { x: press.at.x, y: press.at.y + top - current.gridTop };
      return { gridTop: top, gridScroll: { top, nonce: current.gridScroll.nonce + 1 }, press: { ...press, at, slot: slotAt(at, across, TILE, count) } };
    });
  }, 16);
}

function PageGrid(props: OrganizeModalProps & { id: string; count: number; reorders: boolean; face: (index: number) => TileFace; idOf: (index: number) => string; onPick: (index: number, keys: ClickKeys) => void; onDrop?: (slot: number) => void; onLift?: (index: number) => void; onClear: () => void }) {
  const { state, onStateChange, count } = props;
  const across = Math.max(1, Math.floor((innerWidth(WIDTH, props.room) - 14) / TILE.w));
  const seen = gridWindow(count, across, TILE.h, state.gridTop, state.gridHeight);
  const rows: number[] = [];
  for (let start = seen.from; start < seen.to; start += across) rows.push(start);
  const press = state.press;
  const moving = press?.moving ? press : null;
  const lifted = moving ? state.selected.length : 0;
  const local = (event: Pointer) => ({ x: event.x, y: event.y + seen.before });
  const barRow = moving ? Math.floor(Math.min(moving.slot, Math.max(0, count - 1)) / across) : 0;
  const barSlot = moving ? (moving.slot === count && count % across !== 0 ? count % across : moving.slot === count ? across : moving.slot % across) : 0;
  const face = moving ? props.face(Math.min(moving.index, count - 1)) : null;
  return (
    <ScrollView
      key={props.id}
      direction="vertical"
      class={`flex-1 min-h-0 ${CARD}`}
      scrollTop={state.gridScroll.top}
      scrollNonce={state.gridScroll.nonce}
      onViewport={(event: Viewport) => {
        if (Math.abs(event.scrollTop - state.gridTop) > (press ? 0 : 40) || event.viewportHeight !== state.gridHeight) onStateChange({ gridTop: event.scrollTop, gridHeight: event.viewportHeight });
      }}
    >
      <div class="flex flex-col items-center pt-2">
        <Spacer id={`${props.id}-before`} height={seen.before} />
        <div class={`relative flex flex-col shrink-0 w-[${px(across * TILE.w)}] h-[${px(rows.length * TILE.h)}]`}>
          {rows.map((start) => (
            <div key={`${props.id}-row-${start}`} class={`flex flex-row shrink-0 h-[${px(TILE.h)}]`}>
              {Array.from({ length: Math.min(across, seen.to - start) }, (_, offset) => {
                const tile = props.face(start + offset);
                return <PageTile id={props.idOf(start + offset)} {...tile} faded={!!moving && tile.selected} />;
              })}
            </div>
          ))}
          <Canvas
            key={`${props.id}-pointer`}
            class={`absolute inset-0 ${moving ? "cursor-grabbing" : "cursor-pointer"}`}
            commands={moving ? [{ type: "roundedRect", x: Math.max(1, barSlot * TILE.w - 2), y: barRow * TILE.h - seen.before + 2, w: 3, h: TILE.page - 4, radius: 1.5, fill: "accent" }] : []}
            onPointerDown={(event: Pointer) => {
              const at = local(event);
              onStateChange({ press: { index: cellAt(at, across, TILE, count), x: at.x, y: at.y, at, moving: false, slot: 0, edge: 0 } });
            }}
            onPointerMove={(event: Pointer) => {
              const at = local(event);
              if (!event.pressed) {
                if (state.press) onStateChange({ press: null });
                return;
              }
              if (!press || press.index < 0 || !props.reorders || (!press.moving && Math.hypot(at.x - press.x, at.y - press.y) < DRAG_FROM)) return;
              if (!press.moving) props.onLift?.(press.index);
              const inView = at.y - state.gridTop;
              const edge = inView < EDGE ? -1 : inView > state.gridHeight - EDGE ? 1 : 0;
              onStateChange((current) => (current.press ? { press: { ...current.press, at, moving: true, slot: slotAt(at, across, TILE, count), edge } } : {}));
              if (edge !== 0) followEdge(onStateChange, across, count);
            }}
            onPointerUp={(event: Pointer) => {
              onStateChange({ press: null });
              if (!press) return;
              if (press.moving) props.onDrop?.(slotAt(local(event), across, TILE, count));
              else if (press.index < 0) props.onClear();
              else props.onPick(press.index, { shift: !!event.modifiers?.shift, toggle: !!(event.modifiers?.platform || event.modifiers?.control) });
            }}
          />
          {moving && face ? (
            <div class={`absolute left-[${px(moving.at.x + 12)}] top-[${px(moving.at.y - seen.before + 10)}]`}>
              <div class="relative shadow-xl">
                {lifted > 1 ? <div class="absolute left-[5px] top-[5px] size-full border border-border bg-elevated" /> : null}
                <Plate page={face.page} size={face.size} thumb={face.thumb} room={{ w: 68, h: 84 }} selected />
                {lifted > 1 ? <Badge text={`${lifted}`} tone="accent" place="absolute -top-[9px] -right-[9px]" /> : null}
              </div>
            </div>
          ) : null}
        </div>
        <Spacer id={`${props.id}-after`} height={seen.after} />
      </div>
    </ScrollView>
  );
}

function OrganizePane(props: OrganizeModalProps) {
  const { state, sizes, thumbs, onStateChange } = props;
  const selected = setOf(state.selected);
  const some = selected.size > 0;
  const every = selected.size === state.cards.length;
  const wide = innerWidth(WIDTH, props.room) >= 560;
  const change = (run: (cards: OrganizeCard[], chosen: Set<string>) => OrganizeCard[]) => () => onStateChange((current) => ({ cards: run(current.cards, new Set(current.selected)) }));
  const remove = () =>
    onStateChange((current) => {
      const cards = removeSelectedCards(current.cards, new Set(current.selected));
      const kept = new Set(cards.map((card) => card.id));
      return { cards, selected: current.selected.filter((id) => kept.has(id)) };
    });
  const duplicate = () =>
    onStateChange((current) => {
      let next = current.nextId;
      const cards = duplicateSelectedCards(current.cards, new Set(current.selected), () => `d-${next++}`);
      return { cards, nextId: next };
    });
  const insert = () => onStateChange((current) => ({ cards: insertBlankCard(current.cards, new Set(current.selected), `b-${current.nextId}`), nextId: current.nextId + 1 }));
  const action = (id: string, icon: string, label: string, disabled: boolean, run: () => void, kind: "quiet" | "danger" = "quiet") =>
    wide ? <Button id={id} icon={icon} label={label} kind={kind} small disabled={disabled} onClick={run} /> : <IconButton id={id} icon={icon} danger={kind === "danger"} disabled={disabled} onClick={run} />;
  return (
    <div class="flex flex-col flex-1 min-h-0 gap-2">
      <div class="flex flex-row items-center justify-between h-7 shrink-0">
        <Button id="organize-select" label={every ? "Select None" : some ? `${selected.size} Selected` : "Select All"} kind="link" small onClick={() => onStateChange({ selected: some ? [] : state.cards.map((card) => card.id), anchor: null })} />
        <div class="flex flex-row items-center gap-0.5">
          <IconButton id="organize-earlier" icon="arrow.left" disabled={!some} onClick={change((cards, chosen) => moveSelectedCards(cards, chosen, -1))} />
          <IconButton id="organize-later" icon="arrow.right" disabled={!some} onClick={change((cards, chosen) => moveSelectedCards(cards, chosen, 1))} />
          {action("organize-rotate", "rotate.right", "Rotate", !some, change((cards, chosen) => rotateSelectedCards(cards, chosen, 90)))}
          {action("organize-duplicate", "plus.square.on.square", "Duplicate", !some, duplicate)}
          {action("organize-blank", "plus", "Insert Blank Page", false, insert)}
          {action("organize-remove", "trash", "Remove", !some || every, remove, "danger")}
        </div>
      </div>
      <PageGrid
        {...props}
        id="organize-grid"
        count={state.cards.length}
        reorders
        idOf={(index) => `tile-${state.cards[index]?.id}`}
        face={(index) => {
          const card = state.cards[index];
          if (card.page !== null) props.onNeedThumb(card.page);
          return {
            caption: card.page === null ? "Blank" : `Page ${card.page + 1}`,
            note: card.rotate ? `${card.rotate}°` : undefined,
            page: card.page,
            size: sizes[card.page ?? 0] ?? { w: 612, h: 792 },
            thumb: card.page === null ? undefined : thumbs.get(card.page),
            selected: selected.has(card.id),
          };
        }}
        onPick={(index, keys) =>
          onStateChange((current) => {
            const ids = current.cards.map((card) => card.id);
            return ids[index] === undefined ? {} : clickSelection(ids, current.selected, current.anchor, ids[index], keys);
          })
        }
        onLift={(index) =>
          onStateChange((current) => {
            const id = current.cards[index]?.id;
            return id === undefined || current.selected.includes(id) ? {} : { selected: [id], anchor: id };
          })
        }
        onDrop={(slot) => onStateChange((current) => ({ cards: dropCards(current.cards, new Set(current.selected), slot) }))}
        onClear={() => onStateChange({ selected: [], anchor: null })}
      />
    </div>
  );
}

function MergePane(props: OrganizeModalProps) {
  const { state, onStateChange } = props;
  const add = () => {
    void props.onPickPdfFiles().then((picked) => {
      if (picked.length) onStateChange((current) => ({ mergePaths: [...current.mergePaths, ...picked] }));
    });
  };
  return (
    <div class="flex flex-col flex-1 min-h-0 gap-3">
      <div class="flex flex-row items-center justify-between h-7 shrink-0">
        <div class={`px-1 ${TEXT.quiet}`}>{state.mergePaths.length > 1 ? `${state.mergePaths.length} files, joined top to bottom` : "Files are joined top to bottom"}</div>
        <Button id="merge-add" label="Add PDFs…" icon="plus" kind="link" small onClick={add} />
      </div>
      {state.mergePaths.length ? (
        <ScrollView key="merge-files" direction="vertical" class={`flex-1 min-h-0 ${CARD}`}>
          <div class="flex flex-col p-1">
            {state.mergePaths.map((path, index) => (
              <FileRow
                id={`merge-${index}`}
                index={index}
                name={leaf(path)}
                detail={middleTruncate(path, 72)}
                icon="doc.text"
                first={index === 0}
                last={index === state.mergePaths.length - 1}
                onMove={(delta) => onStateChange((current) => ({ mergePaths: movePath(current.mergePaths, index, delta) }))}
                onRemove={() => onStateChange((current) => ({ mergePaths: current.mergePaths.filter((_, at) => at !== index) }))}
              />
            ))}
          </div>
        </ScrollView>
      ) : (
        <div class={`flex flex-col flex-1 min-h-0 ${CARD}`}>
          <EmptyNote icon="doc.on.doc" title="Add PDFs to Merge">
            <Button id="merge-first" label="Add PDFs…" small onClick={add} />
          </EmptyNote>
        </div>
      )}
      <Group
        rows={[
          <FormRow label="Bookmarks">
            <SegmentedControl id="merge-outline" value={state.outlineMode} choices={OUTLINES} width={222} onSelect={(outlineMode) => onStateChange({ outlineMode })} />
          </FormRow>,
        ]}
      />
    </div>
  );
}

const CELL = { w: 88, gap: 22, h: 122, page: 98 };

function SplitPreview(props: OrganizeModalProps & { parts: SplitPreviewItem[] }) {
  const { state, sizes, thumbs, parts, onStateChange } = props;
  const wide = innerWidth(WIDTH, props.room) - 22;
  const across = Math.max(1, Math.floor((wide - 14 + CELL.gap) / (CELL.w + CELL.gap)));
  const rows = splitRows(parts, across, CELL.h);
  const seen = rowWindow(rows, state.gridTop, state.gridHeight);
  const apply = (groups: number[][]) => onStateChange({ splitMode: "ranges", splitRanges: rangesOf(groups), cutHover: null });
  const hover = (id: string) => (hovered: boolean) => onStateChange((current) => (hovered ? { cutHover: id } : current.cutHover === id ? { cutHover: null } : {}));
  const ground = "bg-background/45";
  return (
    <ScrollView
      key="split-parts"
      direction="vertical"
      class={`flex-1 min-h-0 ${CARD}`}
      onViewport={(event: Viewport) => {
        if (Math.abs(event.scrollTop - state.gridTop) > 40 || event.viewportHeight !== state.gridHeight) onStateChange({ gridTop: event.scrollTop, gridHeight: event.viewportHeight });
      }}
    >
      <div class="flex flex-col px-2.5 py-2.5">
        <Spacer id="split-before" height={seen.before} />
        {rows.slice(seen.from, seen.to).map((row) => {
          const part = parts[row.part];
          if (row.kind === "head") {
            return (
              <div key={`split-head-${row.part}`} class={`flex flex-row items-center gap-3 shrink-0 h-[${px(row.height)}] px-3 rounded-t-xl ${ground}`}>
                <div class="shrink-0 whitespace-nowrap text-[12px] font-semibold text-foreground">{`Part ${part.index} · ${part.pages.length === 1 ? "Page" : "Pages"} ${formatPagesAsRanges(part.pages).replace(/-/g, "–")}`}</div>
                <div class={`flex-1 min-w-0 truncate text-right ${TEXT.caption}`}>{middleTruncate(part.filename, 46)}</div>
              </div>
            );
          }
          if (row.kind === "cut") {
            const id = `join-${row.part}`;
            const lit = state.cutHover === id;
            const line = <div class={`flex-1 h-px ${lit ? "bg-accent" : "bg-border"}`} />;
            const face = [line, <Icon name="scissors" size={11} color={lit ? "accent" : "muted"} />, lit ? <div class="text-[11px] font-medium text-accent whitespace-nowrap">Join these parts</div> : null, line];
            const shape = `flex flex-row items-center gap-2 shrink-0 h-[${px(row.height)}] px-2`;
            if (!row.joins) return <div key={id} class={shape}>{face}</div>;
            return (
              <Press id={id} class={shape} wash="none" onHover={hover(id)} onPress={() => apply(joinParts(parts, row.part))}>
                {face}
              </Press>
            );
          }
          return (
            <div key={`split-row-${row.part}-${row.from}`} class={`flex flex-row shrink-0 h-[${px(row.height)}] pl-2 ${ground} ${row.last ? "rounded-b-xl" : ""}`}>
              {part.pages.slice(row.from, row.to).map((page, offset) => {
                const at = row.from + offset;
                props.onNeedThumb(page);
                const id = `cut-${row.part}-${page}`;
                const lit = state.cutHover === id;
                return (
                  <div key={`split-${row.part}-${page}`} class="flex flex-row shrink-0">
                    <div class={`flex flex-col items-center shrink-0 w-[${px(CELL.w)}]`}>
                      <div class={`flex flex-row items-center justify-center h-[${px(CELL.page)}]`}>
                        <Plate page={page} size={sizes[page] ?? { w: 612, h: 792 }} thumb={thumbs.get(page)} room={{ w: CELL.w - 10, h: CELL.page - 6 }} />
                      </div>
                      <div class={TEXT.caption}>{`${page + 1}`}</div>
                    </div>
                    {at < part.pages.length - 1 ? (
                      <Press id={id} class={`relative flex flex-col items-center justify-center shrink-0 w-[${px(CELL.gap)}] h-[${px(CELL.page)}]`} wash="none" onHover={hover(id)} onPress={() => apply(cutParts(parts, row.part, page))}>
                        <div class={`w-px h-[74px] ${lit ? "bg-accent" : "bg-border"}`} />
                        {lit ? (
                          <div class="absolute left-0 top-[38px] flex flex-row items-center justify-center size-[22px] rounded-full bg-accent">
                            <Icon name="scissors" size={11} color="accent-foreground" />
                          </div>
                        ) : null}
                      </Press>
                    ) : null}
                  </div>
                );
              })}
            </div>
          );
        })}
        <Spacer id="split-after" height={seen.after} />
      </div>
    </ScrollView>
  );
}

function SplitPane(props: OrganizeModalProps) {
  const { state, sizes, onStateChange } = props;
  const count = sizes.length;
  const preview = splitPreviewOf(state, count);
  return (
    <div class="flex flex-col flex-1 min-h-0 gap-3">
      <Group
        rows={[
          <FormRow label="Split by">
            <SegmentedControl id="split-mode" value={state.splitMode} choices={SPLITS} width={318} onSelect={(splitMode) => onStateChange({ splitMode })} />
          </FormRow>,
          state.splitMode === "ranges" ? (
            <FormRow label="Page ranges">
              <div class="w-[318px]">
                <Field value={state.splitRanges} placeholder={`1-3, 4-${Math.max(4, count)}`} invalid={!!preview.error} onChange={(splitRanges) => onStateChange({ splitRanges })} onSubmit={() => (props.busy || organizeBlocker(state, sizes.length) ? undefined : props.onSplit())} />
              </div>
            </FormRow>
          ) : null,
          state.splitMode === "every" ? (
            <FormRow label="Pages per file">
              <div class="w-20">
                <Field value={state.splitEvery} placeholder="2" invalid={!!preview.error} onChange={(splitEvery) => onStateChange({ splitEvery })} onSubmit={() => (props.busy || organizeBlocker(state, sizes.length) ? undefined : props.onSplit())} />
              </div>
            </FormRow>
          ) : null,
          <FormRow label="File names start with">
            <div class="w-[318px]">
              <Field value={state.splitPrefix} placeholder="split" onChange={(splitPrefix) => onStateChange({ splitPrefix })} />
            </div>
          </FormRow>,
        ]}
      />
      <div class="flex flex-row items-center justify-between px-1 shrink-0">
        <div class={TEXT.caption}>{preview.error ? "" : "Click between pages to split or join them"}</div>
        <div class={TEXT.caption}>{preview.error ? "" : `${preview.parts.length} ${preview.parts.length === 1 ? "file" : "files"}`}</div>
      </div>
      {preview.error ? (
        <div class={`flex flex-col flex-1 min-h-0 ${CARD}`}>
          <EmptyNote icon="rectangle.split.2x1" title={preview.error} />
        </div>
      ) : (
        <SplitPreview {...props} parts={preview.parts} />
      )}
    </div>
  );
}

function ExtractPane(props: OrganizeModalProps) {
  const { state, sizes, thumbs, onStateChange } = props;
  const count = sizes.length;
  const picked = extractSelection(state.extractInput, count);
  const chosen = setOf(picked.pages);
  const every = count > 0 && chosen.size === count;
  return (
    <div class="flex flex-col flex-1 min-h-0 gap-2">
      <div class="flex flex-row items-center gap-2 h-8 shrink-0">
        <div class="flex-1 min-w-0">
          <Field value={state.extractInput} placeholder={`Pages, like 1, 3-5 (of ${count})`} invalid={!!state.extractInput.trim() && !!picked.error} onChange={(extractInput) => onStateChange({ extractInput })} onSubmit={props.onExtract} />
        </div>
        <Button id="extract-all" label={every ? "Select None" : "Select All"} kind="link" small onClick={() => onStateChange({ extractInput: every ? "" : count > 1 ? `1-${count}` : "1" })} />
      </div>
      <PageGrid
        {...props}
        id="extract-grid"
        count={count}
        reorders={false}
        idOf={(page) => `extract-${page}`}
        face={(page) => {
          props.onNeedThumb(page);
          return { caption: `Page ${page + 1}`, page, size: sizes[page], thumb: thumbs.get(page), selected: chosen.has(page) };
        }}
        onPick={(page, keys) =>
          onStateChange((current) => {
            if (!keys.shift || current.anchor === null) return { extractInput: toggleExtractPage(current.extractInput, page, count), anchor: `${page}` };
            const from = Number(current.anchor);
            const range = Array.from({ length: Math.abs(page - from) + 1 }, (_, step) => Math.min(page, from) + step);
            return { extractInput: formatPagesAsRanges([...extractSelection(current.extractInput, count).pages, ...range]) };
          })
        }
        onClear={() => {}}
      />
    </div>
  );
}

export function OrganizeModal(props: OrganizeModalProps) {
  const { state, onStateChange, sizes } = props;
  const blocker = organizeBlocker(state, sizes.length);
  const run = { organize: props.onOrganize, merge: props.onMerge, split: props.onSplit, extract: props.onExtract }[state.tab];
  return (
    <Sheet
      id="organize"
      title="Organize"
      subtitle={props.docName}
      width={WIDTH}
      height={HEIGHT[state.tab]}
      tallest={TALLEST}
      room={props.room}
      fill
      feedback={props.feedback}
      tabs={<SegmentedControl id="organize-tabs" value={state.tab} choices={TABS} width={innerWidth(WIDTH, props.room)} onSelect={(tab) => onStateChange((current) => ({ tab, gridTop: 0, gridScroll: { top: 0, nonce: current.gridScroll.nonce + 1 }, anchor: null, press: null, cutHover: null }))} />}
      extra={blocker ? <div class={`truncate ${TEXT.quiet}`}>{blocker}</div> : null}
      primary={{ label: ACTION[state.tab], disabled: props.busy || !!blocker, onPress: run }}
      onClose={props.onClose}
    >
      {state.tab === "organize" ? <OrganizePane {...props} /> : null}
      {state.tab === "merge" ? <MergePane {...props} /> : null}
      {state.tab === "split" ? <SplitPane {...props} /> : null}
      {state.tab === "extract" ? <ExtractPane {...props} /> : null}
    </Sheet>
  );
}
