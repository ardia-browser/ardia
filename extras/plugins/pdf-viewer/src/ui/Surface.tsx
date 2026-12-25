import { LiquidGlass } from "ardia/widgets";
import { glassShown } from "../glass.ts";
import { BACKDROP, px } from "../look.ts";
import { overControls } from "../press.ts";
import { BAR, CARD, CONTAIN, CORNER, SURFACE } from "./tokens.ts";
import type { SurfaceRole } from "./tokens.ts";

export function hostGlassHoldsChildren(widget: unknown): boolean {
  return (widget as { acceptsChildren?: unknown } | null)?.acceptsChildren === true;
}

export function paneLook(dark: boolean, hostPane: string | null): { corners: string; ground: string; fill: string } {
  if (hostPane !== null) return { corners: "", ground: "", fill: "" };
  return { corners: "rounded-[11px]", ground: BACKDROP[dark ? "dark" : "light"], fill: "bg-surface" };
}

export function Surface(props: { role: SurfaceRole; class?: string; children?: unknown }) {
  const { tint, under, radius, shadow } = SURFACE[props.role];
  const edge = `rounded-[${px(radius)}] border border-border ${props.class ?? ""}`;
  if (hostGlassHoldsChildren(LiquidGlass)) {
    return (
      <LiquidGlass radius={radius} tint={tint} class={edge}>
        {props.children}
      </LiquidGlass>
    );
  }
  const shell = `${edge} ${shadow}`;
  if (!glassShown()) return <div class={`relative bg-surface ${shell}`}>{props.children}</div>;
  return (
    <div class={`relative ${shell}`}>
      <LiquidGlass radius={radius} tint={under} class="absolute inset-0" />
      {props.children}
    </div>
  );
}

export function Nearness() {
  return <div class="absolute inset-0" onMouseMove={() => overControls()} />;
}

export function GlassBar(props: { role?: "bar" | "pill"; width?: number; class?: string; children?: unknown }) {
  const role = props.role ?? "bar";
  const size = role === "bar" ? `h-[${px(BAR.height)}] px-[${px(BAR.pad - 1)}]` : "h-9 px-[3px]";
  return (
    <Surface role={role} class={`flex flex-row items-center gap-0.5 shrink-0 ${size} ${props.width === undefined ? "" : `w-[${px(props.width)}]`} ${props.class ?? ""}`}>
      <Nearness />
      {props.children}
    </Surface>
  );
}

export function GlassPopover(props: { role?: "popover" | "panel"; width: number; height?: number; pad?: "rows" | "form" | "none"; children?: unknown }) {
  const pad = { rows: "p-[5px]", form: "gap-3 p-[11px]", none: "" }[props.pad ?? "rows"];
  return (
    <Surface role={props.role ?? "popover"} class={`${CONTAIN} flex flex-col w-[${px(props.width)}] ${props.height === undefined ? "" : `h-[${px(props.height)}]`} ${pad}`}>
      {props.children}
    </Surface>
  );
}

export function Card(props: { class?: string; children?: unknown }) {
  return <div class={`flex flex-col ${CARD} ${props.class ?? ""}`}>{props.children}</div>;
}

export function Plate(props: { round?: boolean; class?: string; children?: unknown }) {
  return <div class={`flex flex-row items-center border border-border bg-elevated shadow-md ${props.round ? CORNER.capsule : CORNER.row} ${props.class ?? ""}`}>{props.children}</div>;
}
