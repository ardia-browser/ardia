import { Icon } from "ardia/widgets";
import type { Gap } from "../gaps.ts";
import { box } from "../look.ts";
import type { DocumentStore } from "../store.ts";
import { Presence, Press } from "../ui/index.ts";

type Hover = { hovered: boolean };

function InsertGap(props: { doc: DocumentStore; gap: Gap; shift: number }) {
  const { doc, gap, shift } = props;
  const { id, at, zone, upright } = gap;
  const line = upright ? "left-[50%] top-0 w-px h-full" : "top-[50%] left-0 h-px w-full";
  return (
    <div key={id} class={box({ ...zone, y: zone.y + shift })} onHover={(event: Hover) => doc.hoverGap(id, event.hovered)}>
      <Presence id={`${id}-add`} open={doc.gap === id} class="absolute inset-0 flex flex-row items-center justify-center">
        <div class={`absolute ${line} bg-accent/50`} />
        <div class="rounded-full bg-elevated shadow-sm" onMouseDown={() => doc.blockCanvasPointer()}>
          <Press id={`${id}-press`} class="flex flex-row items-center justify-center size-[16px] rounded-full border border-accent/50" claims onPress={() => void doc.insertBlank(at - 1)}>
            <Icon name="plus" size={9} color="accent" />
          </Press>
        </div>
      </Presence>
    </div>
  );
}

export function InsertGaps(props: { doc: DocumentStore; gaps: Gap[]; shift?: number }) {
  if (!props.doc.takesPages()) return null;
  return (
    <div class="absolute left-0 top-0">
      {props.gaps.map((gap) => (
        <InsertGap key={gap.id} doc={props.doc} gap={gap} shift={props.shift ?? 0} />
      ))}
    </div>
  );
}
