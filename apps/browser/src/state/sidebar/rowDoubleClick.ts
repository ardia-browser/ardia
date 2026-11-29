import type { GestureResponderEvent } from "react-native";
import type { RowRunMouse } from "./rowCloseRun";

export const ROW_RENAMES_BY_PRESS = false;

export const rowBodyClick = (_release: GestureResponderEvent): number | null => null;

export const pressesButtonInside = (_press: GestureResponderEvent) => false;

export const rowRunMouse: RowRunMouse | null = null;
