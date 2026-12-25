import { Icon } from "ardia/widgets";
import { px } from "../look.ts";
import { Glide } from "./motion.tsx";
import { Press } from "./Press.tsx";
import { CORNER, MOTION } from "./tokens.ts";

export type Choice<T> = { id: T; label: string; icon?: string };

const INSET = 2;
const EDGES = 2 * INSET + 2;

export function SegmentedControl<T extends string | number>(props: { id: string; value: T; choices: ReadonlyArray<Choice<T>>; width: number; size?: "bar" | "form"; dense?: boolean; onSelect: (value: T) => void }) {
  const bar = props.size === "bar";
  const height = bar ? 30 : 28;
  const cell = Math.floor((props.width - EDGES) / props.choices.length);
  const width = cell * props.choices.length + EDGES;
  const at = props.choices.findIndex((choice) => choice.id === props.value);
  const outer = bar ? CORNER.capsule : CORNER.control;
  const inner = bar ? CORNER.capsule : CORNER.row;
  return (
    <div key={props.id} class={`relative flex flex-row items-center shrink-0 w-[${px(width)}] h-[${px(height)}] p-[${px(INSET)}] border border-border bg-foreground/5 ${outer}`}>
      <Glide id={`${props.id}-picked`} to={{ x: INSET + Math.max(0, at) * cell, width: cell, height: height - EDGES, opacity: at < 0 ? 0 : 1 }} motion={MOTION.slide} class={`absolute top-[${px(INSET)}] bg-foreground/14 ${inner}`} />
      {props.choices.map((choice) => {
        const active = choice.id === props.value;
        return (
          <Press id={`${props.id}-${choice.id}`} class={`relative flex flex-row items-center justify-center gap-1.5 shrink-0 w-[${px(cell)}] h-[${px(height - EDGES)}] ${inner}`} wash="none" onPress={() => props.onSelect(choice.id)}>
            {choice.icon ? <Icon name={choice.icon} size={12} color={active ? "foreground" : "muted"} /> : null}
            {choice.label ? <div class={`font-medium whitespace-nowrap ${props.dense ? "text-[11px]" : "text-[12px]"} ${active ? "text-foreground" : "text-muted"}`}>{choice.label}</div> : null}
          </Press>
        );
      })}
    </div>
  );
}
