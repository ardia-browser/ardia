import { useEffect } from "react";
import { AccessibilityInfo, findNodeHandle, type View } from "react-native";
import { iconSymbol, symbolIcon } from "../../lib/customIcon";
import { IconPickerLayer, nearAnchor } from "../iconPicker/IconPickerPanel";
import type { PickerSymbol } from "../iconPicker/IconPickerPanel";
import { hideContainerIconPicker, showContainerIconPicker, useContainerIconPicker } from "../../state/containers/iconPicker";

type Anchor = { x: number; y: number; width: number; height: number };

const measure = (view: View | null): Promise<Anchor | null> =>
  new Promise((resolve) => (view ? view.measureInWindow((x, y, width, height) => resolve(width ? { x, y, width, height } : null)) : resolve(null)));

export async function openContainerIconPicker(windowId: string, focusTarget: View | null, current: string, symbols: PickerSymbol[], onChoose: (symbol: string) => void) {
  showContainerIconPicker({
    windowId,
    anchor: await measure(focusTarget),
    current,
    symbols,
    onChoose,
    restoreFocus: focusTarget ? () => requestAnimationFrame(() => {
      const node = findNodeHandle(focusTarget);
      if (node !== null) AccessibilityInfo.setAccessibilityFocus(node);
    }) : undefined,
  });
}

export function closeContainerIconPicker(windowId?: string, restoreFocus = true) {
  hideContainerIconPicker(windowId, restoreFocus);
}

export function ContainerIconPicker({ windowId }: { windowId: string }) {
  const picker = useContainerIconPicker((state) => (state.picker?.windowId === windowId ? state.picker : null));
  useEffect(() => () => closeContainerIconPicker(windowId, false), [windowId]);
  if (!picker) return null;
  return (
    <IconPickerLayer
      current={symbolIcon(picker.current)}
      symbols={picker.symbols}
      actions={[]}
      symbolsOnly
      onChoose={(symbol) => {
        picker.onChoose(iconSymbol(symbol) ?? symbol);
        closeContainerIconPicker(windowId);
      }}
      onClose={() => closeContainerIconPicker(windowId)}
      placeIn={nearAnchor(picker.anchor)}
    />
  );
}
