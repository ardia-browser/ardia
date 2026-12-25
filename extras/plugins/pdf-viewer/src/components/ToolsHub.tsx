import { ScrollView } from "ardia/widgets";
import { px } from "../look.ts";
import { HUB_COLUMN, hubColumns, hubWidth, toolDetail } from "../tools.ts";
import type { ToolGroup, ToolTarget } from "../tools.ts";
import type { SetUi, Ui } from "../view-state.ts";
import { GlassPopover, ListRow, Rule, SectionLabel, TEXT } from "../ui/index.ts";
import type { Room } from "../ui/index.ts";

const ROW = 32;
const HEADING = 28;
const SECTION_GAP = 10;
const FOOTER = 33;
const PAD = 5;

function columnHeight(groups: ToolGroup[]): number {
  return groups.reduce((sum, group) => sum + HEADING + group.tools.length * ROW, 0) + SECTION_GAP * (groups.length - 1);
}

export function ToolsHub(props: { room: Room; ui: Ui; setUi: SetUi; onSelect: (target: ToolTarget) => void }) {
  const { room, ui, setUi } = props;
  const columns = hubColumns(room.width);
  const wanted = Math.max(...columns.map(columnHeight)) + 2 * PAD + 2 + FOOTER;
  const height = room.height > 0 ? Math.max(180, Math.min(wanted, room.height - 76)) : wanted;
  return (
    <GlassPopover width={hubWidth(room.width)} height={height} pad="none">
      <ScrollView direction="vertical" class="flex-1 min-h-0">
        <div class={`flex flex-row p-[${px(PAD)}]`}>
          {columns.map((groups, at) => (
            <div key={`hub-column-${at}`} class={`flex flex-col gap-[${px(SECTION_GAP)}] w-[${px(HUB_COLUMN)}]`}>
              {groups.map((group) => (
                <div key={`hub-${group.id}`} class="flex flex-col">
                  <SectionLabel text={group.title} />
                  {group.tools.map((tool) => (
                    <ListRow id={`hub-tool-${tool.id}`} icon={tool.icon} label={tool.label} onHover={(hovered) => setUi((current) => ({ hubTool: hovered ? tool.id : current.hubTool === tool.id ? null : current.hubTool }))} onClick={() => props.onSelect(tool.target)} />
                  ))}
                </div>
              ))}
            </div>
          ))}
        </div>
      </ScrollView>
      <Rule />
      <div class="flex flex-row items-center h-8 px-[13px] shrink-0">
        <div class={`flex-1 min-w-0 truncate ${TEXT.quiet}`}>{toolDetail(ui.hubTool) ?? "Every tool runs on this computer. Nothing is uploaded."}</div>
      </div>
    </GlassPopover>
  );
}
