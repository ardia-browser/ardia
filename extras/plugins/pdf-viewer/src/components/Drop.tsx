import type { Edge } from "../dock.ts";
import { px } from "../look.ts";
import { BAR, Presence } from "../ui/index.ts";

export function Drop(props: { id: string; open: boolean; edge: Edge; lift?: number; slide?: number; class: string; children?: unknown }) {
  const { id, open, edge } = props;
  const away = props.slide ?? 8;
  const offset = BAR.drop + (props.lift ?? 0);
  if (edge === "top") {
    return (
      <Presence id={id} open={open} at={{ y: offset }} away={{ y: offset - away }} class={`absolute ${props.class}`}>
        {props.children}
      </Presence>
    );
  }
  return (
    <div class={`absolute bottom-[${px(offset)}] ${props.class}`}>
      <Presence id={`${id}-up`} open={open} at={{ y: 0 }} away={{ y: away }} class="relative">
        {props.children}
      </Presence>
    </div>
  );
}
