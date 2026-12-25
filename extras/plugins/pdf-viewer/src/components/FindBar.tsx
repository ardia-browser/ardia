import { Icon } from "ardia/widgets";
import { restY } from "../dock.ts";
import { countLabel, px } from "../look.ts";
import type { DocumentStore } from "../store.ts";
import { BAR, Divider, Field, GlassBar, Presence, TEXT, ToolbarButton } from "../ui/index.ts";

export function FindBar(props: { doc: DocumentStore; covered: boolean; lowered: boolean }) {
  const { doc } = props;
  const find = doc.find;
  const missing = !!find.query.trim() && find.done && !find.matches.length;
  const none = !find.matches.length;
  const down = doc.toolbarEdge === "top" ? 1 : -1;
  const y = restY(doc.toolbarEdge, doc.viewport.height) + down * (BAR.drop + (props.lowered ? BAR.drop : 0));
  const option = (id: string, label: string, name: "caseSensitive" | "wholeWord" | "regex") => <ToolbarButton id={id} label={label} picked={find[name]} active={find[name]} onClick={() => doc.toggleFindOption(name)} />;
  return (
    <Presence id="find-bar" open={find.open && !props.covered} at={{ y }} away={{ y: y - 8 * down }} class="absolute right-3">
      <div onMouseDown={() => doc.blockCanvasPointer()}>
        <GlassBar>
          <div class={`flex flex-row items-center justify-center shrink-0 w-[${px(BAR.button)}]`}>
            <Icon name="magnifyingglass" size={13} color="muted" />
          </div>
          <div class="w-[168px] min-w-0">
            <Field face="bare" focusNonce={find.focusNonce} value={find.query} placeholder="Find in PDF" onChange={(value) => doc.setQuery(value)} onSubmit={() => doc.stepMatch(1)} onCancel={() => doc.closeFind()} />
          </div>
          <div class={`w-[68px] pr-1.5 text-right whitespace-nowrap ${missing ? "text-[11px] text-danger" : TEXT.caption}`}>{countLabel(find)}</div>
          <ToolbarButton id="find-previous" icon="chevron.up" glyph={12} disabled={none} onClick={() => doc.stepMatch(-1)} />
          <ToolbarButton id="find-next" icon="chevron.down" glyph={12} disabled={none} onClick={() => doc.stepMatch(1)} />
          <Divider />
          {option("find-case", "Aa", "caseSensitive")}
          {option("find-word", "W", "wholeWord")}
          {option("find-regex", ".*", "regex")}
          <Divider />
          <ToolbarButton id="find-close" icon="xmark" glyph={11} onClick={() => doc.closeFind()} />
        </GlassBar>
      </div>
    </Presence>
  );
}
