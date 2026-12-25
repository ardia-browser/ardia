import { LiquidGlass } from "ardia/widgets";
import type { ViewContext } from "ardia/ui";
import { claimPress, frameOf, freeDraws, freshPress, holdDraws, pressIsClaimed, wasDragged } from "../press.ts";
import { WASH } from "./tokens.ts";

export type Hover = { hovered: boolean };
export type PressProps = {
  id: string;
  class?: string;
  wash?: keyof typeof WASH;
  disabled?: boolean;
  claims?: boolean;
  yields?: boolean;
  instant?: boolean;
  onHover?: (hovered: boolean) => void;
  onPress: () => void;
  children?: unknown;
};

const keepsPresses = (LiquidGlass as { acceptsChildren?: boolean }).acceptsChildren === true;

export function Press(props: PressProps, cx?: ViewContext<unknown>) {
  const drawn = frameOf(cx);
  const press = () => {
    if (wasDragged() || (props.yields && pressIsClaimed())) return;
    if (props.claims) claimPress();
    if (props.disabled || (!props.instant && drawn !== frameOf(cx))) return;
    props.onPress();
  };
  return (
    <div
      key={props.id}
      class={`${props.class ?? ""} ${WASH[props.disabled ? "off" : props.wash ?? "rest"]}`}
      onMouseDown={() => {
        freshPress();
        if (!props.instant || !keepsPresses) holdDraws();
      }}
      onClick={() => {
        press();
        freeDraws();
      }}
      {...(props.onHover ? { onHover: (event: Hover) => (event.hovered && drawn !== frameOf(cx) ? undefined : props.onHover?.(event.hovered)) } : {})}
    >
      {props.children}
    </div>
  );
}
