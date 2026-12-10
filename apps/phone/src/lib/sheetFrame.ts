const BOTTOM_SHEET_MAX_WIDTH = 640;
const MEDIUM_WINDOW_WIDTH = 600;
const DOCKED_SHEET_MARGIN = 16;

export type SheetFrame = { left: number; width: number };

export function centeredSheetFrame(windowWidth: number, leftInset: number, rightInset: number): SheetFrame {
  const available = Math.max(0, windowWidth - leftInset - rightInset);
  const width = Math.min(available, BOTTOM_SHEET_MAX_WIDTH);
  return { left: leftInset + (available - width) / 2, width };
}

export function materialSheetLayout(windowWidth: number, leftInset: number, rightInset: number, dockOnWideWindows: boolean) {
  const docked = dockOnWideWindows && windowWidth >= MEDIUM_WINDOW_WIDTH;
  const margin = docked ? DOCKED_SHEET_MARGIN : 0;
  return { docked, compactFrame: centeredSheetFrame(windowWidth, leftInset + margin, rightInset + margin) };
}

export function expandingSheetFrame(compact: SheetFrame, windowWidth: number, expansion: number): SheetFrame {
  "worklet";
  return { left: compact.left * (1 - expansion), width: compact.width + (windowWidth - compact.width) * expansion };
}
