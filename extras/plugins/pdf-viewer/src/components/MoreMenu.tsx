import { Icon, ScrollView } from "ardia/widgets";
import { PAPER, TOOL_FACE, keysLabel, percent } from "../look.ts";
import type { Edge } from "../dock.ts";
import { labelFor } from "../shortcuts.ts";
import type { DocumentStore } from "../store.ts";
import { hasScale, hiddenTools, menuHeight } from "../toolbar.ts";
import type { Density } from "../toolbar.ts";
import type { Paper, RowSetting, Tool } from "../types.ts";
import { GlassPopover, IconButton, MenuRow, MenuRule, Press, SectionLabel, SegmentedControl, TEXT } from "../ui/index.ts";

export const PAPERS: Paper[] = ["theme", "light", "sepia", "dark"];
export const PAPER_NAME: Record<Paper, string> = { theme: "Theme", light: "Paper", sepia: "Sepia", dark: "Dark" };

const MENU_WIDTH = 268;
const ROWS: Array<{ id: RowSetting; label: string }> = [
  { id: "auto", label: "Auto" },
  { id: 1, label: "1" },
  { id: 2, label: "2" },
  { id: 4, label: "4" },
  { id: 8, label: "8" },
];

const EDGES: Array<{ id: Edge; label: string }> = [
  { id: "top", label: "Top" },
  { id: "bottom", label: "Bottom" },
];

export function PaperDot(props: { paper: Paper; active: boolean }) {
  if (props.paper === "theme") return <Icon name="circle.lefthalf.filled" size={15} color={props.active ? "accent" : "foreground"} />;
  return <div class={`size-[14px] rounded-full border border-foreground/25 bg-[${PAPER[props.paper].page}]`} />;
}

function Papers(props: { value: Paper; onSelect: (paper: Paper) => void }) {
  return (
    <div class="flex flex-row gap-1 px-1 pb-0.5">
      {PAPERS.map((paper) => {
        const active = props.value === paper;
        return (
          <Press id={`menu-paper-${paper}`} class="flex flex-col items-center justify-center gap-1 flex-1 h-11 rounded-md" wash={active ? "on" : "rest"} onPress={() => props.onSelect(paper)}>
            <PaperDot paper={paper} active={active} />
            <div class={active ? "text-[11px] font-medium text-foreground" : TEXT.caption}>{PAPER_NAME[paper]}</div>
          </Press>
        );
      })}
    </div>
  );
}

function Zoom(props: { doc: DocumentStore }) {
  const { doc } = props;
  const zoom = doc.sizes.length ? doc.layout().zoom : doc.zoom;
  const { least, most } = doc.zoomEnds();
  return (
    <div class="flex flex-row items-center gap-0.5 h-8 pl-2 pr-1">
      <div class={`flex-1 ${TEXT.body}`}>Zoom</div>
      <IconButton instant id="menu-zoom-out" icon="minus" disabled={least} onClick={() => doc.zoomStep(-1)} />
      <div class={`w-11 text-center ${TEXT.label}`}>{percent(zoom)}</div>
      <IconButton instant id="menu-zoom-in" icon="plus" disabled={most} onClick={() => doc.zoomStep(1)} />
    </div>
  );
}

export function MoreMenu(props: { doc: DocumentStore; density: Density; mac: boolean; onTools: () => void; onOpen: () => void; onNew: () => void; onOriginal: () => void; onShortcuts: () => void; onTool: (tool: Tool) => void; onClose: () => void; room: number }) {
  const { doc, mac, density } = props;
  const leave = (run: () => void) => () => {
    props.onClose();
    run();
  };
  const keys = (id: string) => labelFor(id, doc.registry.bindings, mac);
  const reading = doc.mode === "read";
  const tools = reading ? [] : hiddenTools(density);
  const creates = doc.skills.methods.has("newPdf");
  const scrolls = menuHeight(density, reading, creates) > props.room;
  const items = (
    <div class="flex flex-col shrink-0">
      {density === "mini" ? <MenuRow id="menu-sidebar" icon="sidebar.left" label="Sidebar" detail={keys("toggleSidebar")} checked={doc.sidebarOpen} onClick={leave(() => doc.toggleSidebar())} /> : null}
      {density === "mini" ? <MenuRow id="menu-tools" icon="square.grid.2x2" label="Tools…" onClick={props.onTools} /> : null}
      {density === "mini" ? <MenuRule /> : null}
      {tools.map((tool) => (
        <MenuRow id={`menu-tool-${tool}`} icon={TOOL_FACE[tool].icon} label={TOOL_FACE[tool].label} detail={keys(`tool.${tool}`)} checked={doc.tool === tool} onClick={leave(() => props.onTool(tool))} />
      ))}
      {tools.length ? <MenuRule /> : null}
      {density === "roomy" ? null : <MenuRow id="menu-undo" icon="arrow.uturn.backward" label="Undo" detail={keys("undo")} disabled={!doc.canUndo} onClick={() => void doc.undo()} />}
      {density === "roomy" ? null : <MenuRow id="menu-redo" icon="arrow.uturn.forward" label="Redo" detail={keys("redo")} disabled={!doc.canRedo} onClick={() => void doc.redo()} />}
      {density === "roomy" ? null : <MenuRule />}
      <MenuRow id="menu-open" icon="folder" label="Open PDF…" detail={keysLabel("⌥⌘O", mac)} onClick={leave(props.onOpen)} />
      {creates ? <MenuRow id="menu-new" icon="doc" label="New Blank PDF" onClick={leave(props.onNew)} /> : null}
      {density === "mini" ? <MenuRow id="menu-save" icon="square.and.arrow.down" label="Save" detail={keys("save")} onClick={leave(() => void doc.save(false))} /> : null}
      <MenuRow id="menu-save-as" icon="square.and.arrow.down.on.square" label="Save a Copy…" detail={keys("saveAs")} onClick={leave(() => void doc.save(true))} />
      <MenuRow id="menu-print" icon="printer" label="Print…" detail={keys("print")} onClick={leave(() => void doc.print())} />
      <MenuRule />
      {reading || hasScale(density) ? null : <Zoom doc={doc} />}
      {reading ? null : <SectionLabel text="Pages per row" />}
      {reading ? null : (
        <div class="px-1 pb-1.5">
          <SegmentedControl id="menu-rows" value={doc.perRow} choices={ROWS} width={MENU_WIDTH - 20} onSelect={(row) => doc.setPerRow(row)} />
        </div>
      )}
      {reading ? null : <MenuRow id="menu-cover" icon="book.closed" label="Show Cover Alone" checked={doc.cover} onClick={() => doc.toggleCover()} />}
      {reading ? null : <MenuRow id="menu-r2l" icon="arrow.left" label="Right to Left" checked={doc.r2l} onClick={() => doc.toggleR2l()} />}
      {reading ? null : <MenuRule />}
      <SectionLabel text={reading ? "Background" : "Page color"} />
      {reading ? <Papers value={doc.readPaper} onSelect={(paper) => doc.setReadPaper(paper)} /> : <Papers value={doc.paper} onSelect={(paper) => doc.setPaper(paper)} />}
      <MenuRule />
      {reading ? null : <MenuRow id="menu-insert-blank" icon="doc.badge.plus" label="Insert Blank Page" onClick={leave(() => void doc.insertBlank(doc.page))} />}
      <MenuRow id="menu-ocr" icon="text.viewfinder" label="Recognize Text on This Page" onClick={leave(() => void doc.runOcr(doc.page))} />
      <MenuRow id="menu-export" icon="doc.plaintext" label="Export as Markdown…" onClick={leave(() => void doc.exportMarkdown())} />
      <div class="flex flex-row items-center shrink-0 h-[34px] pl-2 pr-1">
        <div class={`flex-1 ${TEXT.body}`}>Toolbar</div>
        <SegmentedControl id="menu-toolbar" value={doc.toolbarEdge} choices={EDGES} width={128} onSelect={(edge) => leave(() => doc.registry.placeToolbar(edge))()} />
      </div>
      <MenuRow id="menu-shortcuts" icon="keyboard" label="Keyboard Shortcuts" detail={keys("shortcuts")} onClick={leave(props.onShortcuts)} />
      <MenuRow id="menu-original" icon="doc.on.doc" label="Use the Original Viewer" onClick={leave(props.onOriginal)} />
    </div>
  );
  return (
    <GlassPopover width={MENU_WIDTH} height={scrolls ? props.room : undefined}>
      {scrolls ? (
        <ScrollView key="menu-items" direction="vertical" class="flex-1 min-h-0">
          {items}
        </ScrollView>
      ) : (
        items
      )}
    </GlassPopover>
  );
}
