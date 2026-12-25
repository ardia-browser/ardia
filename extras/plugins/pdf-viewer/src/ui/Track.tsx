import { Canvas } from "ardia/widgets";
import { px } from "../look.ts";

type Point = { x: number; pressed?: boolean; button?: string };

export const TRACK = 172;
const KNOB = 8;
const RUN = TRACK - 2 * KNOB;
let held: string | null = null;

export function holding(id: string, event: { pressed?: boolean; button?: string }, phase: "down" | "move" | "up"): boolean {
  if (phase === "down") held = event.button === undefined || event.button === "left" ? id : null;
  const mine = held === id && (phase !== "move" || event.pressed === true);
  if (phase === "up") held = null;
  return mine;
}

export function Track(props: { id: string; at: number; ink?: string; onMove: (share: number) => void; onDone: (share: number) => void }) {
  const x = KNOB + Math.max(0, Math.min(1, props.at)) * RUN;
  const read = (event: Point) => Math.max(0, Math.min(1, (event.x - KNOB) / RUN));
  return (
    <Canvas
      key={props.id}
      class={`shrink-0 w-[${px(TRACK)}] h-5 cursor-pointer`}
      commands={[
        { type: "roundedRect", x: KNOB, y: 8, w: RUN, h: 4, radius: 2, fill: "border" },
        { type: "roundedRect", x: KNOB, y: 8, w: Math.max(4, x - KNOB), h: 4, radius: 2, fill: props.ink ?? "accent" },
        { type: "circle", cx: x, cy: 10, r: 7, fill: "#ffffff", stroke: "#00000033", width: 1 },
      ]}
      onPointerDown={(event: Point) => (holding(props.id, event, "down") ? props.onMove(read(event)) : undefined)}
      onPointerMove={(event: Point) => {
        if (holding(props.id, event, "move")) props.onMove(read(event));
      }}
      onPointerUp={(event: Point) => (holding(props.id, event, "up") ? props.onDone(read(event)) : undefined)}
    />
  );
}
