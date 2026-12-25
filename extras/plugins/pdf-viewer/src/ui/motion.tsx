import { Animated, Canvas, LiquidGlass } from "ardia/widgets";
import type { ViewContext } from "ardia/ui";
import { px } from "../look.ts";
import { drawsHeldFor } from "../press.ts";
import { hostGlassHoldsChildren } from "./Surface.tsx";
import { BAR, CORNER, MOTION } from "./tokens.ts";

type Kept = { node: unknown; leaving: ReturnType<typeof setTimeout> | null };
type Kind = "enter" | "morph" | "panel" | "unfold";

const TRAY_SHADOW = 24;

export const LEAVE_MS: Record<Kind, number> = { enter: MOTION.leave.durationMs, morph: MOTION.swap.durationMs, panel: 220, unfold: MOTION.unfold.durationMs };

type Turn = { from: number; to: number; at: number; timer: ReturnType<typeof setTimeout> | null };
type Place = { x?: number; y?: number; width?: number; height?: number; opacity?: number };
type Motion = { easing: "ease-out" | "spring"; durationMs?: number; stiffness?: number; damping?: number };
type Memory = {
  kept: Map<string, Kept>;
  spots: Map<string, number>;
  turns: Map<string, Turn>;
  glides: Map<string, { to: string; primed: boolean }>;
  priming: ReturnType<typeof setTimeout> | null;
  probe: { tries: number; timer: ReturnType<typeof setTimeout> | null };
  moves: boolean;
};

const views = new WeakMap<object, Memory>();
const FRAME_MS = 16;
export const TURN_MS = 240;

function memoryOf(cx: object): Memory {
  let memory = views.get(cx);
  if (!memory) {
    memory = { kept: new Map(), spots: new Map(), turns: new Map(), glides: new Map(), priming: null, probe: { tries: 0, timer: null }, moves: false };
    views.set(cx, memory);
  }
  return memory;
}

export function settleMotion(cx: object): void {
  const memory = memoryOf(cx);
  const { kept, turns } = memory;
  if (memory.priming !== null) clearTimeout(memory.priming);
  memory.priming = null;
  for (const glide of memory.glides.values()) glide.primed = false;
  for (const turn of turns.values()) {
    if (turn.timer !== null) clearTimeout(turn.timer);
    turn.timer = null;
    turn.from = turn.to;
  }
  for (const [id, entry] of kept) {
    if (entry.leaving === null) continue;
    clearTimeout(entry.leaving);
    kept.delete(id);
  }
}

const PRIME: Motion = { easing: "ease-out", durationMs: 5000 };
const NUDGE = 0.02;

function nudged(to: Place): Place {
  return Object.fromEntries(Object.entries(to).map(([name, value]) => [name, name === "opacity" ? Math.max(NUDGE, Math.min(1 - NUDGE, value)) : value + NUDGE]));
}

export function Glide(props: { id: string; to: Place; motion: Motion; class?: string; children?: unknown }, cx?: ViewContext<unknown>) {
  const memory = cx ? memoryOf(cx) : null;
  const to = JSON.stringify(props.to);
  const before = memory?.glides.get(props.id);
  if (!before) memory?.glides.set(props.id, { to, primed: false });
  else if (before.to !== to) {
    before.to = to;
    before.primed = !!memory?.moves && !hostGlassHoldsChildren(LiquidGlass);
    if (memory && before.primed && memory.priming === null) {
      memory.priming = setTimeout(() => {
        memory.priming = null;
        for (const glide of memory.glides.values()) glide.primed = false;
        cx?.notify();
      }, 0);
    }
  }
  const primed = before?.primed === true;
  return (
    <Animated key={props.id} {...(primed ? nudged(props.to) : props.to)} {...(primed ? PRIME : props.motion)} class={props.class ?? "absolute"}>
      {props.children}
    </Animated>
  );
}

export function Presence(props: { id: string; open: boolean; kind?: Kind; at?: { x?: number; y?: number }; away?: { x?: number; y?: number }; motion?: Motion; class?: string; children?: unknown }, cx?: ViewContext<unknown>) {
  const { id, open } = props;
  const kind = props.kind ?? "enter";
  const kept = cx ? memoryOf(cx).kept : new Map<string, Kept>();
  const before = kept.get(id);
  if (open) {
    if (before && before.leaving !== null) clearTimeout(before.leaving);
    kept.set(id, { node: props.children, leaving: null });
  } else if (before && before.leaving === null) {
    const leave = () => {
      if (kept.get(id) !== before) return;
      const held = drawsHeldFor();
      if (held > 0) {
        before.leaving = setTimeout(leave, held);
        return;
      }
      kept.delete(id);
      cx?.notify();
    };
    before.leaving = setTimeout(leave, LEAVE_MS[kind]);
  }
  const place = { ...props.at, ...(open ? {} : props.away) };
  const motion = props.motion ?? (open ? MOTION[kind] : { enter: MOTION.leave, morph: MOTION.swap, panel: MOTION.panel, unfold: MOTION.unfold }[kind]);
  return (
    <Glide id={id} to={{ ...place, opacity: open ? 1 : 0 }} motion={motion} class={props.class}>
      {open ? props.children : kept.get(id)?.node ?? null}
    </Glide>
  );
}

export function ActivePill(props: { id: string; center: number | null }, cx?: ViewContext<unknown>) {
  const spots = cx ? memoryOf(cx).spots : new Map<string, number>();
  const x = (props.center ?? spots.get(props.id) ?? BAR.button) - BAR.pad - BAR.button / 2;
  if (props.center !== null) spots.set(props.id, props.center);
  return <Glide id={props.id} to={{ x, opacity: props.center === null ? 0 : 1 }} motion={MOTION.slide} class={`absolute top-[${px((BAR.height - 2 - BAR.button) / 2)}] size-[${px(BAR.button)}] bg-accent/16 ${CORNER.capsule}`} />;
}

export function angleAt(turn: Pick<Turn, "from" | "to" | "at">, now: number): number {
  const share = Math.max(0, Math.min(1, (now - turn.at) / TURN_MS));
  return turn.from + (turn.to - turn.from) * (1 - (1 - share) ** 3);
}

const PROBE_MS = 160;
const PROBE_TRIES = 8;

export function MotionProbe(_: object, cx?: ViewContext<unknown>) {
  const memory = cx ? memoryOf(cx) : null;
  if (!memory || memory.moves) return null;
  const { probe } = memory;
  if (probe.timer === null && probe.tries < PROBE_TRIES) {
    probe.timer = setTimeout(() => {
      probe.timer = null;
      probe.tries++;
      cx?.notify();
    }, PROBE_MS * 2);
  }
  return (
    <Animated
      key="motion-probe"
      x={probe.tries % 2}
      durationMs={PROBE_MS}
      class="absolute size-0"
      onSettle={() => {
        memory.moves = true;
      }}
    />
  );
}

export function Chevron(props: { id: string; up: boolean; size: number }, cx?: ViewContext<unknown>) {
  const to = props.up ? 180 : 0;
  const memory = cx ? memoryOf(cx) : null;
  const now = Date.now();
  let turn = memory?.turns.get(props.id);
  if (!turn) {
    turn = { from: to, to, at: now, timer: null };
    memory?.turns.set(props.id, turn);
  }
  if (turn.to !== to) {
    turn.from = memory?.moves ? angleAt(turn, now) : to;
    turn.to = to;
    turn.at = now;
  }
  const angle = angleAt(turn, now);
  if (angle !== to && turn.timer === null) {
    const turning = turn;
    const tick = () => {
      turning.timer = null;
      const held = drawsHeldFor();
      if (held > 0) turning.timer = setTimeout(tick, held);
      else cx?.notify();
    };
    turning.timer = setTimeout(tick, FRAME_MS);
  }
  const { size } = props;
  const [sin, cos] = [Math.sin((angle * Math.PI) / 180), Math.cos((angle * Math.PI) / 180)];
  const spot = (x: number, y: number) => [size / 2 + (x * cos - y * sin) * size, size / 2 + (x * sin + y * cos) * size];
  return <Canvas class={`shrink-0 size-[${px(size)}]`} commands={[{ type: "polyline", points: [spot(-0.36, -0.18), spot(0, 0.18), spot(0.36, -0.18)], stroke: "foreground", width: 1.6 }]} />;
}

export function Tray(props: { id: string; open: boolean; up: boolean; width: number; children?: unknown }) {
  const { open, up } = props;
  const at = up ? { y: TRAY_SHADOW } : { y: BAR.drop - BAR.height };
  return (
    <div class={`absolute ${up ? "bottom" : "top"}-[${px(BAR.height)}] left-0 right-0 flex flex-row justify-center`}>
      <Glide id={`${props.id}-fold`} to={{ height: open ? BAR.drop + TRAY_SHADOW : 0 }} motion={MOTION.unfold} class={`relative shrink-0 overflow-hidden w-[${px(props.width)}]`}>
        <Presence id={props.id} open={open} kind="unfold" at={at} away={up ? at : { y: -BAR.height }} class="absolute left-0 right-0 flex flex-row justify-center">
          {props.children}
        </Presence>
      </Glide>
    </div>
  );
}
