import { Icon } from "ardia/widgets";
import { Plate, Surface } from "./Surface.tsx";
import { CORNER, TEXT } from "./tokens.ts";

export function Badge(props: { text: string; tone?: "accent" | "plain"; place?: string }) {
  const tone = props.tone === "accent" ? "bg-accent text-accent-foreground" : "border border-border bg-elevated text-foreground";
  return <div class={`flex flex-row items-center justify-center shrink-0 h-[18px] min-w-[18px] px-1.5 text-[10px] font-semibold ${CORNER.capsule} ${tone} ${props.place ?? ""}`}>{props.text}</div>;
}

export function Tooltip(props: { text: string }) {
  return (
    <Plate class="h-6 px-2">
      <div class="text-[11px] font-medium text-foreground whitespace-nowrap">{props.text}</div>
    </Plate>
  );
}

export function KeyCap(props: { text: string }) {
  return <div class={`flex flex-row items-center justify-center h-5 min-w-[20px] px-1.5 bg-foreground/8 text-[11px] font-medium text-foreground whitespace-nowrap ${CORNER.row}`}>{props.text}</div>;
}

export function Toast(props: { icon: string; ink: string; title: string; detail?: string; children?: unknown }) {
  return (
    <Surface role="toast" class={`flex flex-row items-center gap-2 h-10 pl-3.5 ${props.children ? "pr-[5px]" : "pr-3.5"}`}>
      <Icon name={props.icon} size={14} color={props.ink} />
      <div class={`shrink-0 whitespace-nowrap ${TEXT.strong}`}>{props.title}</div>
      {props.detail ? <div class={`flex-1 min-w-0 truncate ${TEXT.quiet}`}>{props.detail}</div> : null}
      {props.children ?? null}
    </Surface>
  );
}

export function EmptyNote(props: { icon: string; title: string; detail?: string; children?: unknown }) {
  return (
    <div class="flex flex-col items-center justify-center flex-1 gap-1.5 px-6 py-8">
      <Icon name={props.icon} size={22} color="muted" />
      <div class={`pt-1 text-center ${TEXT.strong}`}>{props.title}</div>
      {props.detail ? <div class={`max-w-[280px] text-center leading-normal ${TEXT.quiet}`}>{props.detail}</div> : null}
      {props.children ? <div class="flex flex-row items-center gap-2 pt-2">{props.children}</div> : null}
    </div>
  );
}
