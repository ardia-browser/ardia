export const CLAIM_MS = 250;
export const HOLD_MS = 300;
export const NEAR_MS = 700;
export const NEAR_GAP = 80;

let claimedAt = Number.NEGATIVE_INFINITY;
let heldUntil = Number.NEGATIVE_INFINITY;
let draggedAt = Number.NEGATIVE_INFINITY;
let nearUntil = Number.NEGATIVE_INFINITY;
const waiting = new Set<() => void>();
const frames = new WeakMap<object, number>();

export function claimPress(now: number = Date.now()): void {
  claimedAt = now;
}

export function pressIsClaimed(now: number = Date.now()): boolean {
  const claimed = now >= claimedAt && now - claimedAt < CLAIM_MS;
  claimedAt = Number.NEGATIVE_INFINITY;
  return claimed;
}

export function layerPress(take: () => boolean): void {
  if (pressIsClaimed() || take()) claimPress();
}

export function dragPress(now: number = Date.now()): void {
  draggedAt = now;
}

export function freshPress(): void {
  draggedAt = Number.NEGATIVE_INFINITY;
}

export function wasDragged(now: number = Date.now()): boolean {
  return now >= draggedAt && now - draggedAt < CLAIM_MS;
}

export function holdDraws(now: number = Date.now()): void {
  heldUntil = now + HOLD_MS;
}

export function overControls(now: number = Date.now()): void {
  nearUntil = now + NEAR_MS;
}

export function drawsHeldFor(drawnAt = Number.NEGATIVE_INFINITY, now: number = Date.now()): number {
  const press = Math.min(HOLD_MS, heldUntil - now);
  const near = now < nearUntil ? Math.min(NEAR_GAP, NEAR_GAP - (now - drawnAt)) : 0;
  return Math.max(0, press, near);
}

export function afterPress(run: () => void): () => void {
  waiting.add(run);
  return () => void waiting.delete(run);
}

export function freeDraws(): void {
  heldUntil = Number.NEGATIVE_INFINITY;
  const due = [...waiting];
  waiting.clear();
  for (const run of due) run();
}

export function beginFrame(view: object): void {
  frames.set(view, frameOf(view) + 1);
}

export function frameOf(view: object | undefined): number {
  return view ? frames.get(view) ?? 0 : 0;
}
