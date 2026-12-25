import { Icon } from "ardia/widgets";
import { px } from "../look.ts";
import { Press } from "./Press.tsx";
import { BAR, CORNER, TEXT } from "./tokens.ts";

export function Divider() {
  return <div class={`w-px h-4 shrink-0 bg-border mx-[${px((BAR.rule - 1) / 2)}]`} />;
}

export function Rule(props: { class?: string }) {
  return <div class={`h-px shrink-0 bg-border ${props.class ?? ""}`} />;
}

export function MenuRule() {
  return <Rule class="mx-2 my-1.5" />;
}

export function SectionLabel(props: { text: string; aside?: string }) {
  return (
    <div class="flex flex-row items-center justify-between gap-2 shrink-0 h-7 px-2">
      <div class={TEXT.heading}>{props.text}</div>
      {props.aside ? <div class={TEXT.caption}>{props.aside}</div> : null}
    </div>
  );
}

type RowProps = { id: string; icon?: string; swatch?: string; label: string; detail?: string; checked?: boolean; active?: boolean; muted?: boolean; disabled?: boolean; onHover?: (hovered: boolean) => void; onClick: () => void };

function Row(props: RowProps & { shape: string }) {
  return (
    <Press id={props.id} class={`flex flex-row items-center gap-2.5 shrink-0 px-2 ${props.shape}`} wash={props.active ? "on" : "rest"} disabled={props.disabled} onHover={props.onHover} onPress={props.onClick}>
      {props.swatch ? (
        <div class="flex flex-row items-center justify-center shrink-0 size-[13px]">
          <div class={`size-3 ${CORNER.capsule} border border-foreground/15 bg-[${props.swatch}]`} />
        </div>
      ) : props.icon ? (
        <Icon name={props.icon} size={13} color={props.active ? "accent" : "muted"} />
      ) : null}
      <div class={`flex-1 min-w-0 truncate ${props.muted ? "text-[13px] text-muted" : TEXT.body}`}>{props.label}</div>
      {props.detail ? <div class={`shrink-0 ${TEXT.caption}`}>{props.detail}</div> : null}
      {props.checked ? <Icon name="checkmark" size={11} color="accent" /> : null}
    </Press>
  );
}

export function MenuRow(props: RowProps) {
  return <Row {...props} shape={`h-7 ${CORNER.row}`} />;
}

export function ListRow(props: RowProps) {
  return <Row {...props} shape={`h-8 ${CORNER.control}`} />;
}

export function CheckMark(props: { checked: boolean; round?: boolean }) {
  return (
    <div class={`flex flex-row items-center justify-center shrink-0 size-4 ${props.round ? CORNER.capsule : CORNER.mark} ${props.checked ? "bg-accent" : "bg-background/50 border border-foreground/25"}`}>
      {props.checked ? props.round ? <div class={`size-1.5 bg-accent-foreground ${CORNER.capsule}`} /> : <Icon name="checkmark" size={10} color="accent-foreground" /> : null}
    </div>
  );
}
