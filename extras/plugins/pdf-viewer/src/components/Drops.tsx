import { Icon } from "ardia/widgets";
import { fileNameOf, fileUrlOf } from "../detect.ts";
import { insertionBar, insertionLabel } from "../drops.ts";
import { pageRect } from "../layout.ts";
import type { Layout } from "../layout.ts";
import { box, middleTruncate, px } from "../look.ts";
import type { DocumentStore } from "../store.ts";
import type { FileDrop } from "../types.ts";
import { GlassPopover, MenuRow, MenuRule, Plate, TEXT } from "../ui/index.ts";

const PROMPT = 208;
const MENU = 268;
const MENU_HEIGHT = 164;
const GHOST = { w: 132, h: 96 };

export type DropChoice = "insert" | "end" | "compare" | "open";

function Target(props: { doc: DocumentStore; layout: Layout; shift: number; drop: Extract<FileDrop, { phase: "over" }> }) {
  const { doc, layout, shift, drop } = props;
  const many = drop.count > 1;
  const label =
    drop.kind === "image" ? (many ? `Drop to place ${drop.count} images` : "Drop to place image") : drop.kind === "pdf" ? (many ? `Drop to add ${drop.count} PDFs` : "Drop to add this PDF") : many ? "Drop to open in new tabs" : "Drop to open in a new tab";
  const page = pageRect(layout, drop.page);
  const bar = drop.kind === "pdf" ? insertionBar(layout, drop.slot) : null;
  const left = Math.max(doc.scroll.x + 8, Math.min(doc.scroll.x + doc.viewport.width - PROMPT - 8, drop.at.x - PROMPT / 2));
  const below = drop.kind === "image" ? GHOST.h / 2 + 12 : 22;
  return (
    <div class="absolute left-0 top-0">
      {drop.kind === "image" ? <div class={`${box({ x: page.x - 3, y: page.y + shift - 3, w: page.w + 6, h: page.h + 6 })} rounded-md border-2 border-accent/60`} /> : null}
      {drop.kind === "image" ? (
        <div class={`${box({ x: drop.at.x - GHOST.w / 2, y: drop.at.y + shift - GHOST.h / 2, w: GHOST.w, h: GHOST.h })} flex flex-row items-center justify-center rounded-lg border-2 border-accent bg-accent/14`}>
          <Icon name="photo" size={26} color="accent" />
        </div>
      ) : null}
      {bar ? <div class={`${box({ ...bar, y: bar.y + shift })} rounded-full bg-accent`} /> : null}
      <div class={`absolute left-[${px(left)}] top-[${px(drop.at.y + shift + below)}] w-[${px(PROMPT)}] flex flex-row justify-center`}>
        <Plate round class="h-8 px-3.5">
          <div class={`whitespace-nowrap ${TEXT.strong}`}>{label}</div>
        </Plate>
      </div>
    </div>
  );
}

function Menu(props: { doc: DocumentStore; shift: number; drop: Extract<FileDrop, { phase: "choose" }>; onChoose: (choice: DropChoice, paths: string[], slot: number) => void }) {
  const { doc, shift, drop } = props;
  const count = doc.sizes.length;
  const many = drop.paths.length > 1;
  const joins = doc.skills.methods.has("insertPdf");
  const name = many ? `${drop.paths.length} PDFs` : middleTruncate(fileNameOf(fileUrlOf(drop.paths[0])), 32);
  const { scroll, viewport } = doc;
  const x = Math.max(scroll.x + 8, Math.min(scroll.x + viewport.width - MENU - 8, drop.at.x - 24));
  const y = Math.max(scroll.y + 64, Math.min(scroll.y + viewport.height - MENU_HEIGHT - 8, drop.at.y + 8));
  const choose = (choice: DropChoice) => () => {
    doc.blockCanvasPointer();
    doc.closeDrop();
    props.onChoose(choice, drop.paths, drop.slot);
  };
  return (
    <div class={`absolute left-[${px(x)}] top-[${px(y + shift)}]`} onMouseDown={() => doc.blockCanvasPointer()}>
      <GlassPopover width={MENU}>
        <div class="flex flex-row items-center gap-2.5 h-7 px-2">
          <Icon name="doc.text" size={13} color="accent" />
          <div class={`flex-1 min-w-0 truncate ${TEXT.strong}`}>{name}</div>
        </div>
        <MenuRule />
        {joins ? <MenuRow id="drop-insert" icon="plus" label="Insert Pages Here" detail={insertionLabel(drop.slot, count)} onClick={choose("insert")} /> : null}
        {joins ? <MenuRow id="drop-end" icon="arrow.down.doc" label="Merge at End" onClick={choose("end")} /> : null}
        {many ? null : <MenuRow id="drop-compare" icon="rectangle.split.2x1" label="Compare with This PDF" onClick={choose("compare")} />}
        <MenuRow id="drop-open" icon="plus.square.on.square" label={many ? "Open in New Tabs" : "Open in New Tab"} onClick={choose("open")} />
      </GlassPopover>
    </div>
  );
}

export function DropLayer(props: { doc: DocumentStore; layout: Layout; shift: number; onChoose: (choice: DropChoice, paths: string[], slot: number) => void }) {
  const { doc } = props;
  if (!doc.drop) return null;
  if (doc.drop.phase === "over") return <Target doc={doc} layout={props.layout} shift={props.shift} drop={doc.drop} />;
  return <Menu doc={doc} shift={props.shift} drop={doc.drop} onChoose={props.onChoose} />;
}
