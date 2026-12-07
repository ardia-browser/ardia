export const SPACE_PAGING = { activation: 12, verticalFail: 14, projection: 0.2, rubber: 0.55, rubberReach: 0.18, dotsHoldMs: 700 } as const;

export function spacePageOffset(dx: number, index: number, count: number, width: number): number {
  "worklet";
  const page = Math.max(width, 1);
  const leadsBack = dx > 0 && index <= 0;
  const leadsOn = dx < 0 && index >= count - 1;
  if (!leadsBack && !leadsOn) return Math.max(Math.min(dx, page), -page);
  const reach = page * SPACE_PAGING.rubberReach;
  const pulled = Math.abs(dx);
  return Math.sign(dx) * reach * (1 - Math.exp(-(pulled * SPACE_PAGING.rubber) / reach));
}

export function spacePageTarget(dx: number, velocity: number, index: number, count: number, width: number): number {
  "worklet";
  if (count <= 1) return index;
  const projected = dx + velocity * SPACE_PAGING.projection;
  const half = Math.max(width, 1) / 2;
  const step = projected <= -half ? 1 : projected >= half ? -1 : 0;
  return Math.min(Math.max(index + step, 0), count - 1);
}

export function spaceAimedAt(dx: number, index: number, count: number, width: number): number {
  "worklet";
  return spacePageTarget(dx, 0, index, count, width);
}

export function spaceNeighbourShown(shift: number, width: number, side: -1 | 1): number {
  "worklet";
  const seen = (-side * shift) / Math.max(width, 1);
  return Math.min(Math.max(seen, 0), 1);
}

export function spaceShiftAfterEntering(shift: number, width: number, from: number, to: number): number {
  "worklet";
  if (from === to || from < 0 || to < 0) return 0;
  return shift + (to > from ? width : -width);
}
