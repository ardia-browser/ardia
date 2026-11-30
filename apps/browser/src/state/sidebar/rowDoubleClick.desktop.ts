import type { GestureResponderEvent } from "react-native";
import type { RowRunMouse } from "./rowCloseRun";

export const ROW_RENAMES_BY_PRESS = true;

const ROW_CONTROL = 'button, [role="button"], a[href], input, textarea, select, [contenteditable]:not([contenteditable="false"])';

type ReleaseTarget = { closest?: (selector: string) => unknown };
type Native = { type?: unknown; target?: ReleaseTarget | null } | null | undefined;
type MouseButtonEvent = { button?: number; pageX?: number; pageY?: number; ctrlKey?: boolean; altKey?: boolean; shiftKey?: boolean; metaKey?: boolean };
type PressSource = { addEventListener(type: "mousedown" | "mouseup", listener: (event: MouseButtonEvent) => void, options: AddEventListenerOptions): void };

const isPlain = (e: MouseButtonEvent) => !(e.ctrlKey || e.altKey || e.shiftKey || e.metaKey);
const nativeOf = (e: GestureResponderEvent) => (e as unknown as { nativeEvent?: Native } | null | undefined)?.nativeEvent;

export function pressesButtonInside({ target, currentTarget }: GestureResponderEvent) {
  const [from, view] = [target, currentTarget] as unknown as [Element | null, Element | null];
  const button = from?.closest?.('button, [role="button"]');
  return !!button && button !== view && !!view?.contains(button);
}

export function createRowClicks(source: PressSource | null) {
  let presses = 0;
  let primaryPress = 0;
  let releasedButton: number | undefined;
  let releasedPlain = false;
  const early = { capture: true, passive: true };
  source?.addEventListener("mousedown", (press) => {
    presses++;
    if (press.button === 0) primaryPress = presses;
    rowRunMouse.onPress?.({ plain: isPlain(press), button: press.button, pageX: press.pageX, pageY: press.pageY });
  }, early);
  source?.addEventListener("mouseup", (release) => {
    releasedButton = release.button;
    releasedPlain = isPlain(release);
  }, early);
  const onBody = (native: Native) => typeof native?.target?.closest === "function" && !native.target.closest(ROW_CONTROL);
  const released = (native: Native) => native?.type === "mouseup" && releasedButton === 0;
  const rowRunMouse: RowRunMouse = {
    bodyPress: (press) => (nativeOf(press)?.type === "mousedown" && onBody(nativeOf(press)) ? primaryPress : null),
    plainRelease: (release) => released(nativeOf(release)) && releasedPlain,
    inRow: (release) => (release.currentTarget as unknown as Node).contains(release.target as unknown as Node),
    endsPress: (click, press) => press === primaryPress && ((click.nativeEvent as { detail?: number }).detail ?? 0) > 0,
    onPress: null,
  };
  const rowBodyClick = (release: GestureResponderEvent): number | null => (released(nativeOf(release)) && onBody(nativeOf(release)) ? primaryPress : null);
  return { rowBodyClick, rowRunMouse };
}

export const { rowBodyClick, rowRunMouse } = createRowClicks(typeof window === "undefined" ? null : window);
