import { BAR } from "./ui/tokens.ts";

export type Edge = "top" | "bottom";
type Placed = { shift: number; y: number; motion: { easing: "spring"; stiffness: number; damping: number } | { easing: "ease-out"; durationMs: number }; flying: boolean };
type Flight = { from: number; to: number; at: number; pace: number };

export const THROW_SPEED = 500;
export const DRAG_SLOP = 5;
const RECENT_MS = 90;
const STALE_MS = 60;
const PACE = { slow: 17, usual: 20, fast: 34 };
const STRETCH = 0.25;

export function restY(edge: Edge, height: number): number {
  return edge === "top" || height <= 0 ? BAR.top : Math.max(BAR.top, height - BAR.height - BAR.top);
}

export function landingEdge(y: number, speed: number, height: number): Edge {
  if (Math.abs(speed) >= THROW_SPEED) return speed > 0 ? "bottom" : "top";
  return y > (restY("top", height) + restY("bottom", height)) / 2 ? "bottom" : "top";
}

export function throwPace(speed: number, distance: number): number {
  if (Math.abs(speed) < THROW_SPEED || speed * distance <= 0) return PACE.usual;
  return Math.max(PACE.slow, Math.min(PACE.fast, (Math.E * speed) / distance));
}

export function flownTo(flight: Flight, now: number): number {
  const turns = (flight.pace * Math.max(0, now - flight.at)) / 1000;
  return flight.to + (flight.from - flight.to) * (1 + turns) * Math.exp(-turns);
}

export class BarDock {
  edge: Edge;
  height = 0;
  private shift = 0;
  private base = BAR.top;
  private held: { start: number; y: number; dragging: boolean } | null = null;
  private track: Array<{ y: number; at: number }> = [];
  private flight: Flight | null = null;

  constructor(edge: Edge) {
    this.edge = edge;
  }

  get dragging(): boolean {
    return this.held?.dragging === true;
  }

  place(edge: Edge, height: number, now: number, reduced = false): Placed {
    const resized = height !== this.height;
    if (resized) this.flight = null;
    else if (edge !== this.edge && !this.dragging) this.flight = { from: this.at(now), to: restY(edge, height), at: now, pace: PACE.usual };
    this.edge = edge;
    this.height = height;
    if (reduced) this.flight = null;
    if (this.flight && now - this.flight.at > 12_000 / this.flight.pace) this.flight = null;
    const pace = this.flight?.pace ?? PACE.usual;
    if (this.dragging) this.shift = (this.held?.y ?? 0) - this.base;
    else this.base = restY(edge, height) - this.shift;
    const still = resized || this.dragging;
    return { shift: this.shift, y: this.base, motion: still ? { easing: "ease-out", durationMs: 1 } : { easing: "spring", stiffness: pace * pace, damping: 2 * pace }, flying: !!this.flight };
  }

  slot(flying: boolean): { y: number; h: number } {
    return flying && this.height > 0 ? { y: 0, h: this.height } : { y: restY(this.edge, this.height), h: BAR.height };
  }

  private at(now: number): number {
    return this.flight ? flownTo(this.flight, now) : restY(this.edge, this.height);
  }

  press(pointer: number, now: number): void {
    const y = this.at(now);
    this.held = pointer >= y && pointer <= y + BAR.height ? { start: pointer - y, y, dragging: false } : null;
    this.track = [{ y: pointer, at: now }];
  }

  move(pointer: number, now: number): "started" | "moved" | null {
    const { held } = this;
    if (!held) return null;
    this.track = [...this.track.filter((spot) => now - spot.at <= RECENT_MS), { y: pointer, at: now }];
    const started = !held.dragging;
    if (started && Math.abs(pointer - held.start - held.y) < DRAG_SLOP) return null;
    const [low, high] = [restY("top", this.height), restY("bottom", this.height)];
    const y = pointer - held.start;
    held.y = y < low ? low + (y - low) * STRETCH : y > high ? high + (y - high) * STRETCH : y;
    if (started) this.base = this.at(now) - this.shift;
    held.dragging = true;
    this.flight = null;
    return started ? "started" : "moved";
  }

  release(now: number): Edge | null {
    const { held } = this;
    this.held = null;
    if (!held?.dragging) return null;
    const speed = this.speed(now);
    const edge = landingEdge(held.y, speed, this.height);
    const to = restY(edge, this.height);
    this.flight = { from: held.y, to, at: now, pace: throwPace(speed, to - held.y) };
    this.edge = edge;
    return edge;
  }

  private speed(now: number): number {
    const [first] = this.track;
    const last = this.track[this.track.length - 1];
    if (!first || !last || now - last.at > STALE_MS || last.at - first.at < 8) return 0;
    return ((last.y - first.y) * 1000) / (last.at - first.at);
  }
}
