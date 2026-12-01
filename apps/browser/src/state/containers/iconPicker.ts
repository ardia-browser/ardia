import { create } from "zustand";

type PickerSymbol = { name: string; title?: string };

export type ContainerIconPicker = {
  windowId: string;
  anchor: { x: number; y: number; width: number; height: number } | null;
  current: string;
  symbols: PickerSymbol[];
  onChoose: (symbol: string) => void;
  restoreFocus?: () => void;
};

type State = { picker: ContainerIconPicker | null };
const store = create<State>()(() => ({ picker: null }));

export const useContainerIconPicker = store;

export function showContainerIconPicker(picker: ContainerIconPicker) {
  store.setState({ picker });
}

export function hideContainerIconPicker(windowId?: string, restoreFocus = true) {
  const picker = store.getState().picker;
  if (!picker || (windowId && picker.windowId !== windowId)) return;
  store.setState({ picker: null });
  if (restoreFocus) picker.restoreFocus?.();
}
