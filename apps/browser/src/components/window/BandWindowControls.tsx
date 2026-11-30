import { TintInk } from "../ui/TintInk";
import { WindowControls } from "./WindowControls";

export type BandWindowControlsProps = { windowId: string; centerY: number; size: number; leading: boolean; inset: number; onMenu: () => void };

export function BandWindowControls({ windowId, centerY, size, leading, inset, onMenu }: BandWindowControlsProps) {
  return (
    <TintInk>
      <WindowControls windowId={windowId} onMenu={onMenu} centerY={centerY} size={size} leading={leading} inset={inset} />
    </TintInk>
  );
}
