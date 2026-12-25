import { Canvas } from "ardia/widgets";
import { hexOf, keptHsv, parseHex, wheelPick, wheelSpot } from "../color.ts";
import type { Hsv } from "../color.ts";
import { wheelImage } from "../host.ts";
import { imageSrc, px } from "../look.ts";
import { Field, GlassPopover, Swatches, TEXT, Track, holding } from "../ui/index.ts";

type Press = { x: number; y: number; pressed?: boolean };

export const PICKER_WIDTH = 196;
export const PICKER_HEIGHT = 262;
const WHEEL = 146;
const RIM = 9;

let held: Hsv | null = null;

export function ColorPicker(props: { value: string; swatches: readonly string[]; hexText: string | null; onText: (text: string | null) => void; onMove: (color: string) => void; onDone: (color: string) => void }) {
  const hsv = keptHsv(props.value, held);
  const show = (next: Hsv, done: boolean) => {
    held = next;
    if (props.hexText !== null) props.onText(null);
    (done ? props.onDone : props.onMove)(hexOf(next));
  };
  const spot = wheelSpot(hsv, WHEEL);
  const pick = (event: Press) => wheelPick({ x: event.x - RIM, y: event.y - RIM }, WHEEL, hsv.v);
  const bright = (v: number) => ({ ...hsv, v });
  return (
    <GlassPopover width={PICKER_WIDTH} pad="form">
      <div class={`relative shrink-0 ml-[4px] size-[${px(WHEEL + 2 * RIM)}]`}>
        <img src={imageSrc(wheelImage())} class={`absolute left-[${px(RIM)}] top-[${px(RIM)}] size-[${px(WHEEL)}]`} />
        <Canvas
          key="wheel"
          class="absolute inset-0 cursor-crosshair"
          commands={[
            { type: "circle", cx: RIM + WHEEL / 2, cy: RIM + WHEEL / 2, r: WHEEL / 2, fill: `#000000${Math.round((1 - hsv.v) * 255).toString(16).padStart(2, "0")}` },
            { type: "circle", cx: RIM + spot.x, cy: RIM + spot.y, r: 7, fill: props.value, stroke: "#ffffff", width: 2 },
            { type: "circle", cx: RIM + spot.x, cy: RIM + spot.y, r: 8.5, stroke: "#00000055", width: 1 },
          ]}
          onPointerDown={(event: Press) => (holding("wheel", event, "down") ? show(pick(event), false) : undefined)}
          onPointerMove={(event: Press) => {
            if (holding("wheel", event, "move")) show(pick(event), false);
          }}
          onPointerUp={(event: Press) => (holding("wheel", event, "up") ? show(pick(event), true) : undefined)}
        />
      </div>
      <Track id="brightness" at={hsv.v} ink={hexOf({ ...hsv, v: 1 })} onMove={(v) => show(bright(v), false)} onDone={(v) => show(bright(v), true)} />
      <div class="flex flex-row items-center gap-2 w-full">
        <div class={`shrink-0 size-6 rounded-full border border-foreground/15 bg-[${props.value}]`} />
        <div class="flex-1 min-w-0">
          <Field
            face="small"
            value={props.hexText ?? props.value.toUpperCase()}
            placeholder="#1971C2"
            onChange={(text) => {
              props.onText(text);
              const color = parseHex(text);
              if (color) props.onMove(color);
            }}
            onSubmit={(text) => {
              const color = parseHex(text);
              props.onText(null);
              if (color) props.onDone(color);
            }}
          />
        </div>
        <div class={TEXT.caption}>Hex</div>
      </div>
      <Swatches id="picker" size={26} colors={props.swatches} value={props.value} onSelect={(color: string) => {
          props.onText(null);
          props.onDone(color);
        }} />
    </GlassPopover>
  );
}
