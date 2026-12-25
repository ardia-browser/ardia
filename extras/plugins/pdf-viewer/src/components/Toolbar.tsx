import { Canvas } from "ardia/widgets";
import { parsePageInput } from "../keys.ts";
import { TOOL_FACE, percent, px } from "../look.ts";
import { pickTool } from "../pick.ts";
import { claimPress, dragPress, freeDraws } from "../press.ts";
import { labelFor } from "../shortcuts.ts";
import { HIGHLIGHT_COLORS, READ_SIZES } from "../store.ts";
import type { DocumentStore } from "../store.ts";
import { MARK_TOOLS, MODE_WIDTH, ZOOM_LABEL, counterWidth, densityFor, hasScale, mainBar, subBar as subBarOf, visibleTools } from "../toolbar.ts";
import type { BarLayout, Density, Face, SubBar } from "../toolbar.ts";
import { hubWidth } from "../tools.ts";
import type { ToolTarget } from "../tools.ts";
import type { Tool } from "../types.ts";
import { ActivePill, BAR, Divider, Field, GlassBar, Glide, MOTION, Nearness, Presence, SegmentedControl, Surface, TEXT, ToolbarButton, Tooltip, Tray } from "../ui/index.ts";
import type { Hint, SetUi, Ui } from "../view-state.ts";
import { Drop } from "./Drop.tsx";
import { ColorPicker } from "./ColorPicker.tsx";
import { DrawPanel, DrawTools, MarkTools, PANEL_WIDTH, roomForPanel } from "./Draw.tsx";
import type { SubProps } from "./Draw.tsx";
import { MoreMenu, PAPERS, PAPER_NAME, PaperDot } from "./MoreMenu.tsx";
import { ToolsHub } from "./ToolsHub.tsx";

type Props = { doc: DocumentStore; ui: Ui; setUi: SetUi; mac: boolean; covered: boolean; onOriginal: () => void; onOpen: () => void; onNew: () => void; onShortcuts: () => void; onToolTarget: (target: ToolTarget) => void };
type Grab = { y: number; pressed: boolean; button: string };
type Bar = Props & { density: Density; layout: BarLayout; hint: (id: string, text: string) => (hovered: boolean) => void; act: (run: () => void) => () => void; choose: (tool: Tool) => void };

const HINT_COLD_MS = 450;
const HINT_WARM_MS = 400;
const HINT_WIDTH = 280;
export const NO_POPOVERS = { menu: false, toolsHub: false, styling: false, jump: false, jumpText: "", hubTool: null };

let hintTimer: ReturnType<typeof setTimeout> | null = null;
let lastHintAt = 0;

function dropHint(): void {
  if (hintTimer === null) return;
  clearTimeout(hintTimer);
  hintTimer = null;
}

function scheduleHint(setUi: SetUi, hint: Hint | null): void {
  dropHint();
  if (!hint) {
    setUi((current) => {
      if (!current.hint) return {};
      lastHintAt = Date.now();
      return { hint: null };
    });
    return;
  }
  if (Date.now() - lastHintAt < HINT_WARM_MS) {
    setUi({ hint });
    return;
  }
  hintTimer = setTimeout(() => {
    hintTimer = null;
    setUi({ hint });
  }, HINT_COLD_MS);
}

function Counter(props: Bar) {
  const { doc, ui, setUi, act } = props;
  const count = doc.sizes.length;
  const width = counterWidth(count);
  if (ui.jump) {
    return (
      <div key="counter-field" class={`flex flex-row items-center shrink-0 w-[${px(width)}]`}>
        <Field
          face="bar"
          focus
          value={ui.jumpText}
          placeholder={`${doc.page + 1}`}
          onChange={(value) => setUi({ jumpText: value })}
          onCancel={() => setUi({ jump: false, jumpText: "" })}
          onSubmit={(value) => {
            const page = parsePageInput(value, count);
            if (page !== null) doc.goToPage(page);
            setUi({ jump: false, jumpText: "" });
          }}
        />
      </div>
    );
  }
  const face = (
    <div class="flex flex-row items-center gap-1">
      <div class={TEXT.label}>{count ? `${doc.page + 1}` : "–"}</div>
      {count ? <div class={`whitespace-nowrap ${TEXT.quiet}`}>{`/ ${count}`}</div> : null}
    </div>
  );
  return <ToolbarButton id="counter" width={width} face={face} onHint={props.hint("counter", "Go to Page")} onClick={act(() => setUi({ jump: true }))} />;
}

function TextSize(props: Bar & { width: number }) {
  const { doc, hint, act, width } = props;
  return (
    <div key="read-scale" class="flex flex-row items-center gap-0.5 shrink-0">
      <ToolbarButton id="read-smaller" icon="textformat.size.smaller" disabled={doc.readSize <= READ_SIZES[0]} onHint={hint("read-smaller", "Smaller Text")} onClick={act(() => doc.stepReadSize(-1))} />
      {width ? <div class={`text-center w-[${px(width)}] ${TEXT.label}`}>{`${doc.readSize}`}</div> : null}
      <ToolbarButton id="read-larger" icon="textformat.size.larger" disabled={doc.readSize >= READ_SIZES[READ_SIZES.length - 1]} onHint={hint("read-larger", "Larger Text")} onClick={act(() => doc.stepReadSize(1))} />
    </div>
  );
}

function ScaleControls(props: Bar) {
  const { doc, hint, act, mac } = props;
  if (doc.mode === "read") return <TextSize {...props} width={ZOOM_LABEL} />;
  const keys = (id: string) => labelFor(id, doc.registry.bindings, mac);
  const { least, most } = doc.zoomEnds();
  const zoom = doc.sizes.length ? doc.layout().zoom : doc.zoom;
  const label = doc.zoomMode === "fitWidth" ? "Width" : doc.zoomMode === "fitPage" ? "Page" : percent(zoom);
  return (
    <div key="page-scale" class="flex flex-row items-center gap-0.5 shrink-0">
      <ToolbarButton instant id="zoom-out" icon="minus" glyph={13 * doc.tapScale("zoom-out")} disabled={least} onHint={hint("zoom-out", `Zoom Out  ${keys("zoomOut")}`)} onClick={act(() => (doc.tap("zoom-out"), doc.zoomStep(-1)))} />
      <ToolbarButton id="zoom-fit" width={ZOOM_LABEL} label={label} onHint={hint("zoom-fit", "Fit Width, Fit Page or 100%")} onClick={act(() => doc.cycleZoom())} />
      <ToolbarButton instant id="zoom-in" icon="plus" glyph={13 * doc.tapScale("zoom-in")} disabled={most} onHint={hint("zoom-in", `Zoom In  ${keys("zoomIn")}`)} onClick={act(() => (doc.tap("zoom-in"), doc.zoomStep(1)))} />
    </div>
  );
}

function markupOf(doc: DocumentStore): Tool | null {
  if (doc.sketching) return "ink";
  if (MARK_TOOLS.includes(doc.tool)) return "highlight";
  return doc.tool === "note" ? "note" : null;
}

function MarkupControls(props: Bar) {
  const { doc, density, hint, act, mac } = props;
  if (doc.mode === "read") {
    const next = PAPERS[(PAPERS.indexOf(doc.readPaper) + 1) % PAPERS.length];
    if (!hasScale(density)) {
      return (
        <div key="read-short" class="flex flex-row items-center gap-0.5 shrink-0">
          {density !== "compact" ? null : <ToolbarButton id="paper-next" face={<PaperDot paper={doc.readPaper} active />} onHint={hint("paper-next", `Switch to ${PAPER_NAME[next]}`)} onClick={act(() => doc.setReadPaper(next))} />}
          <TextSize {...props} width={density === "compact" ? BAR.button : 0} />
        </div>
      );
    }
    return (
      <div key="read-papers" class="flex flex-row items-center gap-0.5 shrink-0">
        {PAPERS.map((paper) => (
          <ToolbarButton id={`paper-${paper}`} picked={doc.readPaper === paper} face={<PaperDot paper={paper} active={doc.readPaper === paper} />} onHint={hint(`paper-${paper}`, `${PAPER_NAME[paper]} Background`)} onClick={act(() => doc.setReadPaper(paper))} />
        ))}
      </div>
    );
  }
  const active = markupOf(doc);
  const key = (tool: Tool) => (tool === "ink" ? "" : `  ${labelFor(`tool.${tool}`, doc.registry.bindings, mac)}`);
  return (
    <div key="markup" class="flex flex-row items-center gap-0.5 shrink-0">
      {visibleTools(density).map((tool) => (
        <ToolbarButton
          id={`tool-${tool}`}
          icon={tool === "ink" ? "scribble" : TOOL_FACE[tool].icon}
          picked={active === tool}
          badge={tool === "highlight" ? doc.color : undefined}
          onHint={hint(`tool-${tool}`, tool === "ink" ? "Draw, Shapes and Text" : `${TOOL_FACE[tool].label}${key(tool)}`)}
          onClick={act(() => props.choose(tool))}
        />
      ))}
    </div>
  );
}

function MainBar(props: Bar) {
  const { doc, ui, setUi, density, layout, hint, act, mac } = props;
  const keys = (id: string) => labelFor(id, doc.registry.bindings, mac);
  const toggle = (name: "menu" | "toolsHub") => () => {
    scheduleHint(setUi, null);
    setUi({ ...NO_POPOVERS, [name]: !ui[name] });
  };
  const active = doc.mode === "read" ? `paper-${doc.readPaper}` : `tool-${markupOf(doc)}`;
  return (
    <div class="relative flex flex-row items-center gap-0.5 size-full">
      <ActivePill id="main-active" center={layout.centers[active] ?? null} />
      {density === "mini" ? null : <ToolbarButton id="sidebar" icon="sidebar.left" active={doc.sidebarOpen} onHint={hint("sidebar", `Sidebar  ${keys("toggleSidebar")}`)} onClick={act(() => doc.toggleSidebar())} />}
      <Counter {...props} />
      <Divider />
      {hasScale(density) ? <ScaleControls key="scale" {...props} /> : null}
      {hasScale(density) ? <Divider /> : null}
      <SegmentedControl
        id="mode"
        size="bar"
        value={doc.mode}
        choices={[
          { id: "page", label: "Page" },
          { id: "read", label: "Read" },
        ]}
        width={MODE_WIDTH}
        onSelect={(mode: "page" | "read") => act(() => void doc.setMode(mode))()}
      />
      <Divider />
      <MarkupControls key="markup-controls" {...props} />
      <Divider />
      {density === "roomy" ? <ToolbarButton id="undo" icon="arrow.uturn.backward" glyph={14} disabled={!doc.canUndo} onHint={hint("undo", `Undo  ${keys("undo")}`)} onClick={act(() => void doc.undo())} /> : null}
      {density === "roomy" ? <ToolbarButton id="redo" icon="arrow.uturn.forward" glyph={14} disabled={!doc.canRedo} onHint={hint("redo", `Redo  ${keys("redo")}`)} onClick={act(() => void doc.redo())} /> : null}
      {density === "roomy" ? <Divider /> : null}
      <ToolbarButton id="find" icon="magnifyingglass" glyph={14} active={doc.find.open} onHint={hint("find", `Find  ${keys("find")}`)} onClick={act(() => (doc.find.open ? doc.closeFind() : doc.openFind()))} />
      {density === "mini" ? null : <ToolbarButton id="tools" icon="square.grid.2x2" glyph={14} active={ui.toolsHub} onHint={hint("tools", "Merge, Convert, Protect and More")} onClick={toggle("toolsHub")} />}
      {density === "mini" ? null : <ToolbarButton id="save" icon="square.and.arrow.down" badge={doc.dirty ? "accent" : undefined} onHint={hint("save", `${doc.dirty ? "Save Changes" : "Save"}  ${keys("save")}`)} onClick={act(() => void doc.save(false))} />}
      <ToolbarButton id="menu" icon="ellipsis" active={ui.menu} onHint={hint("menu", "More")} onClick={toggle("menu")} />
    </div>
  );
}

export function openSubBar(doc: DocumentStore, ui: Ui): "draw" | "marks" | null {
  if (doc.mode === "read" || ui.menu || ui.toolsHub) return null;
  if (doc.sketching) return "draw";
  return MARK_TOOLS.includes(doc.tool) ? "marks" : null;
}

const TRAY_ROOM = 400;
const STILL: BarLayout = { width: 0, centers: {} };

export function Toolbar(props: Props) {
  const { doc, ui, setUi, mac } = props;
  const reading = doc.mode === "read";
  const density = densityFor(doc.viewport.width, doc.sizes.length);
  const main = mainBar(density, doc.sizes.length, reading);
  const popover = ui.menu || ui.toolsHub;
  const open = openSubBar(doc, ui);
  const single = doc.bars === "one";
  const docked = roomForPanel(doc);
  const sub = open ? subBarOf(open, doc.viewport.width, single, docked, single || density !== "roomy") : null;
  const face: Face = single && open ? open : "main";
  const width = face === "main" ? main.width : sub?.width ?? main.width;
  const styling = ui.styling && open === "draw" && !docked;
  const picking = open === "marks" && doc.picker?.subject === "mark";
  const showHint = !!ui.hint && !popover && !styling && !picking && (ui.hint.bar === face || (!single && ui.hint.bar === open));
  const below = !single && sub ? BAR.drop : 0;
  const say = (bar: string, layout: BarLayout) => (id: string, text: string | null) => scheduleHint(setUi, text ? { text, x: (width - layout.width) / 2 + (layout.centers[id] ?? layout.width / 2), bar } : null);
  const hint = (id: string, text: string) => (hovered: boolean) => say("main", main)(id, hovered ? text : null);
  const act = (run: () => void) => () => {
    scheduleHint(setUi, null);
    setUi(NO_POPOVERS);
    run();
  };
  const choose = (tool: Tool) => {
    if (tool === "ink") doc.toggleSketching();
    else if (tool === "highlight" && MARK_TOOLS.includes(doc.tool)) doc.setTool("select");
    else pickTool(doc, setUi, tool, true);
  };
  const press = () => {
    dropHint();
    doc.blockCanvasPointer();
    if (popover || styling || ui.jump) claimPress();
  };
  const tools = (bar: SubBar): SubProps => ({ doc, ui, setUi, mac, bar, single, onHint: say(open ?? "main", bar) });
  const palette = !sub ? null : open === "draw" ? <DrawTools {...tools(sub)} /> : <MarkTools {...tools(sub)} />;
  const inside = (name: Face, size: number, away: number, children: unknown) => (
    <Presence id={`face-${name}`} open={face === name} kind="morph" at={{ x: 0 }} away={{ x: away }} class="absolute inset-0 flex flex-row justify-center">
      <div class={`shrink-0 h-full w-[${px(size)}]`}>{children}</div>
    </Presence>
  );
  const guarded = (children: unknown) => <div onMouseDown={press}>{children}</div>;
  const bar: Bar = { ...props, density, layout: main, hint, act, choose };
  const anchor = (sub?.centers["draw-style"] ?? 0) + (width - (sub?.width ?? width)) / 2 - PANEL_WIDTH / 2;
  const left = Math.max(8 - (doc.viewport.width - width) / 2, Math.min((doc.viewport.width + width) / 2 - PANEL_WIDTH - 8, anchor));
  const edge = doc.toolbarEdge;
  const { height } = doc.viewport;
  const place = doc.dock.place(edge, height, Date.now(), doc.still);
  const flown = edge === "top" ? -12 : 12;
  const slot = doc.dock.slot(place.flying);
  const grab = (pointer: number, pressed: boolean) => {
    const said = pressed ? doc.dock.move(slot.y + pointer, Date.now()) : null;
    if (said) dragPress();
    if (said === "started") {
      scheduleHint(setUi, null);
      setUi(NO_POPOVERS);
      freeDraws();
    }
    if (said) setUi((current) => ({ grabs: current.grabs + 1 }));
  };
  const letGo = () => {
    const landed = doc.dock.release(Date.now());
    if (!landed) return;
    dragPress();
    doc.registry.placeToolbar(landed);
    setUi((current) => ({ grabs: current.grabs + 1 }));
    setTimeout(() => setUi((current) => ({ grabs: current.grabs + 1 })), 760);
  };
  const spare = (doc.viewport.width - hubWidth(doc.viewport.width)) / 2;
  const aside = Math.max(0, Math.min(spare - 8, doc.viewport.width - doc.beside - spare));
  const centered = "left-0 right-0 flex flex-row justify-center";
  return (
    <div class={`absolute left-0 right-0 top-[${px(place.shift)}]`}>
      <Presence id={height > 0 ? "toolbar" : "toolbar-early"} open={!props.covered} kind="morph" at={{ y: place.y }} away={{ y: place.y + flown }} motion={props.covered ? undefined : place.motion} class="absolute left-0 right-0 flex flex-row justify-center">
        <div class="relative flex flex-col items-center" onMouseDown={press}>
          <Tray id="drop-sub" up={edge === "bottom"} open={!single && sub !== null} width={Math.max(TRAY_ROOM, doc.viewport.width)}>
            {guarded(<GlassBar width={(sub ?? STILL).width}>{single ? null : palette}</GlassBar>)}
          </Tray>
          <Glide id="bar" to={{ width }} motion={MOTION.morph} class={`relative shrink-0 h-[${px(BAR.height)}]`}>
            <Surface role="bar" class="size-full">
              <div class="absolute inset-0 overflow-hidden">
                <Nearness />
                {inside("main", main.width - 2 * BAR.pad, -28, <MainBar {...bar} />)}
                {inside("draw", (sub?.width ?? 0) - 2 * BAR.pad, 28, palette)}
                {inside("marks", (sub?.width ?? 0) - 2 * BAR.pad, 28, palette)}
              </div>
            </Surface>
          </Glide>
          <Drop id="drop-tools" open={ui.toolsHub} edge={edge} class={centered}>
            {guarded(
              <div class={`relative left-[${px(aside)}]`}>
                <ToolsHub
                  room={doc.viewport}
                  ui={ui}
                  setUi={setUi}
                  onSelect={(target) => {
                    setUi(NO_POPOVERS);
                    props.onToolTarget(target);
                  }}
                />
              </div>,
            )}
          </Drop>
          <Drop id="drop-menu" open={ui.menu} edge={edge} class="right-0">
            {guarded(
              <MoreMenu doc={doc} density={density} mac={mac} onTools={() => setUi({ ...NO_POPOVERS, toolsHub: true })} onOpen={props.onOpen} onNew={props.onNew} onOriginal={props.onOriginal} onShortcuts={props.onShortcuts} onTool={choose} onClose={() => setUi(NO_POPOVERS)} room={doc.viewport.height > 0 ? Math.max(160, doc.viewport.height - BAR.top - below - BAR.drop - BAR.top) : Infinity} />,
            )}
          </Drop>
          <Drop id="drop-style" open={styling} edge={edge} lift={below} class={`left-[${px(left)}]`}>
            {guarded(<DrawPanel doc={doc} asked />)}
          </Drop>
          <Drop id="drop-color" open={picking} edge={edge} lift={below} class={centered}>
            {guarded(
              <ColorPicker value={doc.color} swatches={HIGHLIGHT_COLORS} hexText={doc.picker?.hex ?? null} onText={(text) => doc.typeHex(text)} onMove={(color) => doc.pickColor("mark", color, false)} onDone={(color) => doc.pickColor("mark", color, true)} />,
            )}
          </Drop>
          <Drop id="hint" open={showHint} edge={edge} lift={below} slide={3} class={`left-[${px((ui.hint?.x ?? 0) - HINT_WIDTH / 2)}]`}>
            <div class={`w-[${px(HINT_WIDTH)}] flex flex-row justify-center`}>
              <Tooltip text={ui.hint?.text ?? ""} />
            </div>
          </Drop>
        </div>
      </Presence>
      {props.covered || ui.jump ? null : (
        <div class={`absolute left-0 right-0 top-[${px(slot.y - place.shift)}] flex flex-row justify-center`}>
          <Canvas key="toolbar-grip" class={`h-[${px(slot.h)}] w-[${px(width)}]`} onPointerDown={(event: Grab) => (event.button === "left" ? doc.dock.press(slot.y + event.y, Date.now()) : undefined)} onPointerMove={(event: Grab) => grab(event.y, event.pressed)} onPointerUp={letGo} />
        </div>
      )}
    </div>
  );
}
