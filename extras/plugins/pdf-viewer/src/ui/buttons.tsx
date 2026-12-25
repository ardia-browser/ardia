import { Icon } from "ardia/widgets";
import { imageSrc, px } from "../look.ts";
import { Press } from "./Press.tsx";
import { BAR, CORNER, TEXT } from "./tokens.ts";

type Hinted = { onHint?: (hovered: boolean) => void };

export const ICON_SIZE = { s: { box: 24, glyph: 11 }, m: { box: 28, glyph: 13 }, bar: { box: BAR.button, glyph: BAR.glyph } };

export function IconButton(props: Hinted & { id: string; icon: string; size?: keyof typeof ICON_SIZE; glyph?: number; active?: boolean; danger?: boolean; disabled?: boolean; claims?: boolean; instant?: boolean; onClick: () => void; children?: unknown }) {
  const { box, glyph } = ICON_SIZE[props.size ?? "m"];
  return (
    <Press id={props.id} class={`relative flex flex-row items-center justify-center shrink-0 size-[${px(box)}] ${CORNER.capsule}`} wash={props.active ? "on" : "rest"} disabled={props.disabled} claims={props.claims} instant={props.instant} onHover={props.onHint} onPress={props.onClick}>
      <Icon name={props.icon} size={props.glyph ?? glyph} color={props.danger ? "danger" : props.active ? "accent" : "foreground"} />
      {props.children ?? null}
    </Press>
  );
}

export function ToolbarButton(props: Hinted & { id: string; icon?: string; glyph?: number; face?: unknown; label?: string; width?: number; active?: boolean; picked?: boolean; disabled?: boolean; badge?: string; instant?: boolean; onClick: () => void }) {
  const lit = props.active || props.picked;
  return (
    <Press
      id={props.id}
      class={`relative flex flex-row items-center justify-center gap-1.5 shrink-0 h-[${px(BAR.button)}] w-[${px(props.width ?? BAR.button)}] ${CORNER.capsule}`}
      wash={props.active ? "on" : props.picked ? "lit" : "rest"}
      disabled={props.disabled}
      instant={props.instant}
      onHover={props.onHint}
      onPress={props.onClick}
    >
      {props.icon ? <Icon name={props.icon} size={props.glyph ?? BAR.glyph} color={lit ? "accent" : "foreground"} /> : null}
      {props.face ?? null}
      {props.label ? <div class={lit ? "text-[12px] font-medium text-accent whitespace-nowrap" : TEXT.label}>{props.label}</div> : null}
      {props.badge ? <Dot color={props.badge} place="absolute bottom-[4px] right-[4px]" /> : null}
    </Press>
  );
}

const KIND = {
  primary: { plate: "bg-accent hover:bg-accent/88 active:bg-accent/78", text: "text-accent-foreground", ink: "accent-foreground" },
  plain: { plate: "bg-foreground/8 hover:bg-foreground/12 active:bg-foreground/16", text: "text-foreground", ink: "foreground" },
  quiet: { plate: "hover:bg-foreground/8 active:bg-foreground/12", text: "text-foreground", ink: "foreground" },
  link: { plate: "hover:bg-accent/12 active:bg-accent/18", text: "text-accent", ink: "accent" },
  danger: { plate: "hover:bg-danger/12 active:bg-danger/18", text: "text-danger", ink: "danger" },
};

export function Button(props: { id: string; label: string; kind?: keyof typeof KIND; small?: boolean; icon?: string; swatch?: string; width?: number; disabled?: boolean; onClick: () => void }) {
  const kind = KIND[props.kind ?? "plain"];
  const shape = props.small ? "h-7 px-2.5 text-[12px]" : "h-8 px-3.5 text-[13px]";
  return (
    <Press id={props.id} class={`flex flex-row items-center justify-center gap-1.5 shrink-0 font-medium whitespace-nowrap ${CORNER.capsule} ${shape} ${kind.text} ${kind.plate} ${props.width === undefined ? "" : `w-[${px(props.width)}]`}`} wash="none" disabled={props.disabled} onPress={props.onClick}>
      {props.swatch ? <Dot color={props.swatch} size={10} /> : null}
      {props.icon ? <Icon name={props.icon} size={props.small ? 12 : 13} color={kind.ink} /> : null}
      <div>{props.label}</div>
    </Press>
  );
}

export function Chip(props: { id: string; label: string; active: boolean; outlined?: boolean; onClick: () => void }) {
  const edge = props.outlined ? `border ${props.active ? "border-accent" : "border-border"}` : "";
  return (
    <Press id={props.id} class={`flex flex-row items-center justify-center shrink-0 h-7 px-3 ${CORNER.capsule} ${edge}`} wash={props.active ? "on" : "rest"} onPress={props.onClick}>
      <div class={`text-[12px] font-medium whitespace-nowrap ${props.active ? "text-accent" : "text-foreground"}`}>{props.label}</div>
    </Press>
  );
}

export function OptionButton(props: { id: string; active: boolean; face: unknown; onClick: () => void }) {
  return (
    <Press id={props.id} class={`flex flex-row items-center justify-center shrink-0 w-[38px] h-7 border ${CORNER.control} ${props.active ? "border-accent" : "border-border"}`} wash={props.active ? "on" : "rest"} onPress={props.onClick}>
      {props.face}
    </Press>
  );
}

export function Dot(props: { color: string; size?: number; place?: string }) {
  return <div class={`shrink-0 size-[${px(props.size ?? 7)}] ${CORNER.capsule} border border-foreground/15 ${/^#/.test(props.color) ? `bg-[${props.color}]` : `bg-${props.color}`} ${props.place ?? ""}`} />;
}

export function SwatchButton(props: { id: string; color?: string; image?: string; active: boolean; size?: number; onClick: () => void }) {
  const size = props.size ?? 24;
  const spot = `size-[${px(size - 8)}] ${CORNER.capsule}`;
  const face = props.image ? <img src={imageSrc(props.image)} class={spot} /> : props.color ? <div class={`${spot} border border-foreground/15 bg-[${props.color}]`} /> : (
    <div class={`flex flex-row items-center justify-center border border-foreground/25 ${spot}`}>
      <Icon name="line.diagonal" size={10} color="danger" />
    </div>
  );
  return (
    <Press id={props.id} class={`flex flex-row items-center justify-center shrink-0 size-[${px(size)}] ${CORNER.capsule} border-2 ${props.active ? "border-accent" : "border-transparent hover:border-border"}`} wash="none" onPress={props.onClick}>
      {face}
    </Press>
  );
}

export function Swatches(props: { id: string; colors: readonly string[]; value: string; size?: number; wheel?: { image: string; active: boolean; onClick: () => void }; onSelect: (color: string) => void }) {
  return (
    <div key={props.id} class="flex flex-row items-center gap-0.5 shrink-0">
      {props.colors.map((color) => (
        <SwatchButton id={`${props.id}-${color || "none"}`} color={color} size={props.size} active={props.value.toLowerCase() === color.toLowerCase()} onClick={() => props.onSelect(color)} />
      ))}
      {props.wheel ? <SwatchButton id={`${props.id}-wheel`} image={props.wheel.image} size={props.size} active={props.wheel.active} onClick={props.wheel.onClick} /> : null}
    </div>
  );
}
