import { Canvas } from "ardia/widgets";
import { hasEdges, hasFill, isShapeTool, isStraight } from "../draw.ts";
import type { DrawStyle, StrokeStyle } from "../draw.ts";
import { wheelImage } from "../host.ts";
import { TOOL_FACE, px } from "../look.ts";
import { isDrawn } from "../marks.ts";
import { pickTool } from "../pick.ts";
import { labelFor } from "../shortcuts.ts";
import { HIGHLIGHT_COLORS } from "../store.ts";
import type { DocumentStore } from "../store.ts";
import { subBar } from "../toolbar.ts";
import type { SubBar } from "../toolbar.ts";
import type { PickerFor } from "../types.ts";
import { ActivePill, BAR, Chevron, Divider, GlassPopover, IconButton, OptionButton, Presence, Swatches, TEXT, ToolbarButton, Track } from "../ui/index.ts";
import type { SetUi, Ui } from "../view-state.ts";
import { ColorPicker, PICKER_HEIGHT, PICKER_WIDTH } from "./ColorPicker.tsx";

export const PANEL_WIDTH = 196;
const PANEL_ROOM = 760;
const PANEL_TALL = 520;

const STROKES = ["#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00", "#9c36b5"];
const FILLS = ["", "#ffc9c9", "#b2f2bb", "#a5d8ff", "#ffec99", "#eebefa"];
const WIDTHS = [1, 2, 4];
const LINES: StrokeStyle[] = ["solid", "dashed", "dotted"];
const SIZES = [
  { id: 10, label: "S" },
  { id: 12, label: "M" },
  { id: 16, label: "L" },
  { id: 24, label: "XL" },
];

export type SubProps = { doc: DocumentStore; ui: Ui; setUi: SetUi; mac: boolean; bar: SubBar; single: boolean; onHint: (id: string, text: string | null) => void };

function Tap(props: SubProps & { id: string; icon?: string; face?: unknown; glyph?: number; name: string; command?: string; active?: boolean; picked?: boolean; disabled?: boolean; run: () => void }) {
  const { id, name, doc } = props;
  const keys = props.command ? labelFor(props.command, doc.registry.bindings, props.mac) : "";
  return (
    <ToolbarButton
      id={id}
      icon={props.icon}
      face={props.face}
      glyph={props.glyph}
      active={props.active}
      picked={props.picked}
      disabled={props.disabled}
      onHint={(hovered) => props.onHint(id, hovered ? `${name}${keys ? `  ${keys}` : ""}` : null)}
      onClick={() => {
        props.onHint(id, null);
        props.run();
      }}
    />
  );
}

function Back(props: SubProps) {
  const { doc, setUi } = props;
  return (
    <Tap
      {...props}
      id="back"
      icon="chevron.left"
      glyph={13}
      name="Back"
      run={() => {
        setUi({ styling: false });
        if (doc.sketching) doc.toggleSketching();
        else doc.setTool("select");
      }}
    />
  );
}

function BarEnd(props: SubProps) {
  const { doc, single, bar } = props;
  return (
    <div key="bar-end" class="flex flex-row items-center gap-0.5 shrink-0">
      {bar.undo ? <Tap {...props} id="draw-undo" icon="arrow.uturn.backward" glyph={14} name="Undo" command="undo" disabled={!doc.canUndo} run={() => void doc.undo()} /> : null}
      {bar.undo ? <Tap {...props} id="draw-redo" icon="arrow.uturn.forward" glyph={14} name="Redo" command="redo" disabled={!doc.canRedo} run={() => void doc.redo()} /> : null}
      <Tap {...props} id="bars" face={<Chevron id="bars" up={!single} size={13} />} name={single ? "Show Both Bars" : "Show One Bar"} run={() => doc.toggleBars()} />
    </div>
  );
}

export function DrawTools(props: SubProps) {
  const { doc, ui, setUi, bar } = props;
  return (
    <div key="draw-tools" class="relative flex flex-row items-center gap-0.5 size-full">
      <ActivePill id="draw-active" center={bar.centers[`draw-${doc.tool}`] ?? null} />
      {props.single ? <Back {...props} /> : null}
      {bar.clusters.map((cluster, index) => (
        <div key={`cluster-${cluster[0]}`} class="flex flex-row items-center gap-0.5 shrink-0">
          {index || props.single ? <Divider /> : null}
          {cluster.map((tool) => (
            <Tap {...props} id={`draw-${tool}`} icon={TOOL_FACE[tool].icon} name={TOOL_FACE[tool].label} command={`tool.${tool}`} picked={doc.tool === tool} run={() => pickTool(doc, setUi, tool)} />
          ))}
        </div>
      ))}
      {bar.style || bar.lock ? <Divider /> : null}
      {bar.style ? <Tap {...props} id="draw-style" icon="slider.horizontal.3" name="Style" active={ui.styling} run={() => setUi({ styling: !ui.styling })} /> : null}
      {bar.lock ? <Tap {...props} id="draw-lock" icon={doc.toolLocked ? "lock" : "lock.open"} glyph={14} name="Keep Tool Active" command="toggleLock" active={doc.toolLocked} run={() => doc.toggleLock()} /> : null}
      <Divider />
      <BarEnd {...props} />
    </div>
  );
}

export function MarkTools(props: SubProps) {
  const { doc, bar, setUi } = props;
  const swatches = doc.markSwatches();
  return (
    <div key="mark-tools" class="relative flex flex-row items-center gap-0.5 size-full">
      <ActivePill id="mark-active" center={bar.centers[`mark-${doc.tool}`] ?? null} />
      {props.single ? <Back {...props} /> : null}
      {props.single ? <Divider /> : null}
      {bar.clusters.flat().map((tool) => (
        <Tap {...props} id={`mark-${tool}`} icon={TOOL_FACE[tool].icon} name={TOOL_FACE[tool].label} command={`tool.${tool}`} picked={doc.tool === tool} run={() => (doc.tool === tool ? undefined : pickTool(doc, setUi, tool))} />
      ))}
      <Divider />
      <Swatches id="mark" colors={swatches.colors} value={swatches.value} wheel={{ image: wheelImage(), active: doc.picker?.subject === "mark", onClick: () => doc.togglePicker("mark") }} onSelect={swatches.pick} />
      <Divider />
      <BarEnd {...props} />
    </div>
  );
}

function Section(props: { title: string; children?: unknown }) {
  return (
    <div class="flex flex-col gap-1.5">
      <div class={TEXT.caption}>{props.title}</div>
      {props.children}
    </div>
  );
}

function Colors(props: { id: string; colors: readonly string[]; value: string; wheel: { active: boolean; onClick: () => void }; onSelect: (color: string) => void }) {
  return <Swatches id={props.id} size={23} colors={props.colors} value={props.value} wheel={{ image: wheelImage(), ...props.wheel }} onSelect={props.onSelect} />;
}

function Picks<T extends string | number>(props: { id: string; value: T; options: ReadonlyArray<{ id: T; face: unknown }>; onSelect: (value: T) => void }) {
  return (
    <div class="flex flex-row items-center gap-1.5">
      {props.options.map((option) => (
        <OptionButton id={`${props.id}-${option.id}`} active={option.id === props.value} face={option.face} onClick={() => props.onSelect(option.id)} />
      ))}
    </div>
  );
}

function lineFace(width: number, line: StrokeStyle) {
  const pieces = line === "solid" ? [[0, 20]] : line === "dashed" ? [[0, 5], [7.5, 12.5], [15, 20]] : [[0, 1.8], [4.5, 6.3], [9, 10.8], [13.5, 15.3], [18, 19.8]];
  return <Canvas class="w-5 h-2.5" commands={pieces.map(([from, to]) => ({ type: "line", x1: from, y1: 5, x2: to, y2: 5, stroke: "foreground", width }))} />;
}

function edgeFace(round: boolean) {
  const points = round ? [[2, 13], [2, 7], [2.6, 4.4], [4.4, 2.6], [7, 2], [13, 2]] : [[2, 13], [2, 2], [13, 2]];
  return <Canvas class="size-[15px]" commands={[{ type: "polyline", points, stroke: "foreground", width: 1.6 }]} />;
}

const LEAST_OPACITY = 0.1;
const opacityAt = (share: number) => Math.round((LEAST_OPACITY + share * (1 - LEAST_OPACITY)) * 20) / 20;

export function panelSubject(doc: DocumentStore): string | null {
  const selected = doc.selectedAnnot;
  if (doc.draft?.kind === "text") return "text";
  if (selected?.style) return selected.style.shape;
  if (selected || !doc.sketching || doc.mode === "read") return null;
  return isShapeTool(doc.tool) || doc.tool === "polygon" || doc.tool === "ink" || doc.tool === "marker" || doc.tool === "text" ? doc.tool : null;
}

function askedSubject(doc: DocumentStore): string | null {
  return panelSubject(doc) ?? (doc.sketching && !doc.selectedAnnot ? "any" : null);
}

export function showsPanel(doc: DocumentStore): boolean {
  return roomForPanel(doc) && panelSubject(doc) !== null && !doc.isZooming();
}

export function roomForPanel(doc: DocumentStore): boolean {
  return doc.viewport.width >= PANEL_ROOM && doc.viewport.height >= PANEL_TALL;
}

export function panelPlace(doc: DocumentStore, covered: number): { x: number; y: number } | null {
  if (!showsPanel(doc)) return null;
  const x = covered + 12;
  const { width } = doc.viewport;
  const clear = x + PANEL_WIDTH + 8 <= (width - subBar("draw", width, false, true).width) / 2;
  if (doc.toolbarEdge === "bottom") return { x, y: BAR.top };
  return { x, y: clear || !doc.sketching || doc.bars === "one" ? 62 : 62 + BAR.drop };
}

function PanelPicker(props: { doc: DocumentStore }) {
  const { doc } = props;
  const subject = doc.picker?.subject;
  const open = !!doc.picker && !!subject && subject !== "selected";
  const room = doc.viewport.width >= 2 * PICKER_WIDTH + PANEL_WIDTH && roomForPanel(doc);
  const down = Math.min(40, Math.max(0, doc.viewport.height - PICKER_HEIGHT - 80));
  const wheel = open && subject ? <ColorPicker value={doc.pickedColor(subject)} swatches={subject === "mark" ? HIGHLIGHT_COLORS : subject === "fill" ? FILLS.filter(Boolean) : STROKES} hexText={doc.picker?.hex ?? null} onText={(hex) => doc.typeHex(hex)} onMove={(color) => doc.pickColor(subject, color, false)} onDone={(color) => doc.pickColor(subject, color, true)} /> : null;
  if (!room && doc.toolbarEdge === "bottom") {
    return (
      <div class="absolute left-0 bottom-0">
        <Presence id="panel-picker-up" open={open} at={{ y: 0 }} away={{ y: 8 }} class="relative">
          {wheel}
        </Presence>
      </div>
    );
  }
  return (
    <Presence id="panel-picker" open={open} at={room ? { x: PANEL_WIDTH + 8 } : { y: down }} away={room ? { x: PANEL_WIDTH } : { y: down - 8 }} class={room ? "absolute top-0" : "absolute left-0"}>
      {wheel}
    </Presence>
  );
}

function StyleSections(props: { doc: DocumentStore; subject: string }) {
  const { doc, subject } = props;
  const selected = doc.selectedAnnot;
  const look = doc.draft?.look;
  const style: DrawStyle = look ? { ...doc.drawStyle(), stroke: look.color, opacity: look.opacity } : selected?.style ?? doc.drawStyle();
  const text = subject === "text";
  const any = subject === "any";
  const size = look?.size ?? selected?.style?.fontSize ?? doc.textSize;
  const wheel = (id: PickerFor) => ({ active: doc.picker?.subject === id, onClick: () => doc.togglePicker(id) });
  if (subject === "marker") {
    return (
      <Section title="Color">
        <Colors id="style-marker" colors={HIGHLIGHT_COLORS} value={doc.color} wheel={wheel("mark")} onSelect={(color) => doc.setColor(color)} />
      </Section>
    );
  }
  return (
    <div class="flex flex-col gap-3">
      <Section title={text ? "Color" : "Stroke"}>
        <Colors id="style-stroke" colors={STROKES} value={style.stroke} wheel={wheel("stroke")} onSelect={(stroke) => doc.applyStyle({ stroke })} />
      </Section>
      {(any || hasFill(subject)) && doc.canFill() ? (
        <Section title="Background">
          <Colors id="style-fill" colors={FILLS} value={style.fill} wheel={wheel("fill")} onSelect={(fill) => doc.applyStyle({ fill })} />
        </Section>
      ) : null}
      {text ? (
        <Section title={`Font size  ${Math.round(size * 10) / 10} pt`}>
          <Picks id="style-size" value={size} options={SIZES.map((entry) => ({ id: entry.id, face: <div class={TEXT.label}>{entry.label}</div> }))} onSelect={(fontSize) => doc.applyStyle({ fontSize })} />
        </Section>
      ) : (
        <Section title="Stroke width">
          <Picks id="style-width" value={style.width} options={WIDTHS.map((width) => ({ id: width, face: lineFace(width, "solid") }))} onSelect={(width) => doc.applyStyle({ width })} />
        </Section>
      )}
      {any || hasFill(subject) || isStraight(subject) ? (
        <Section title="Stroke style">
          <Picks id="style-line" value={style.line} options={LINES.map((line) => ({ id: line, face: lineFace(1.5, line) }))} onSelect={(line) => doc.applyStyle({ line })} />
        </Section>
      ) : null}
      {any || hasEdges(subject) ? (
        <Section title="Edges">
          <Picks id="style-edges" value={style.edges} options={[{ id: "sharp" as const, face: edgeFace(false) }, { id: "round" as const, face: edgeFace(true) }]} onSelect={(edges) => doc.applyStyle({ edges })} />
        </Section>
      ) : null}
      <Section title={`Opacity  ${Math.round(style.opacity * 100)}%`}>
        <Track id="style-opacity" at={(style.opacity - LEAST_OPACITY) / (1 - LEAST_OPACITY)} onMove={(share) => doc.previewStyle({ opacity: opacityAt(share) })} onDone={(share) => doc.applyStyle({ opacity: opacityAt(share) })} />
      </Section>
      {selected && !look && (isDrawn(selected.kind) || selected.kind === "freetext") ? (
        <div class="flex flex-row items-center justify-between">
          <IconButton id="style-note" icon={text ? "pencil" : "note.text"} onClick={() => doc.writeOnSelected()} />
          {doc.canDuplicate() ? <IconButton id="style-copy" icon="plus.square.on.square" onClick={() => void doc.duplicateSelected()} /> : null}
          <IconButton id="style-front" icon="square.2.layers.3d.top.filled" disabled={!doc.canRestack("front")} onClick={() => void doc.restack("front")} />
          <IconButton id="style-back" icon="square.2.layers.3d.bottom.filled" disabled={!doc.canRestack("back")} onClick={() => void doc.restack("back")} />
          <IconButton id="style-delete" icon="trash" danger onClick={() => void doc.deleteSelectedAnnot()} />
        </div>
      ) : null}
    </div>
  );
}

export function DrawPanel(props: { doc: DocumentStore; asked?: boolean }) {
  const { doc } = props;
  const subject = props.asked ? askedSubject(doc) : panelSubject(doc);
  if (!subject) return null;
  return (
    <div class={`relative w-[${px(PANEL_WIDTH)}]`} onMouseDown={() => doc.blockCanvasPointer()}>
      <GlassPopover role="panel" width={PANEL_WIDTH} pad="form">
        <StyleSections doc={doc} subject={subject} />
      </GlassPopover>
      <PanelPicker doc={doc} />
    </div>
  );
}
