import { chordOf, commandFor, isBareKey, normalizeKey } from "./shortcuts.ts";
import type { Bindings, KeyEvent, ViewerAction } from "./shortcuts.ts";
import type { Tool } from "./types.ts";

export { normalizeKey };
export type { KeyEvent };
export type KeyAction = ViewerAction | "escape" | { tool: Tool };
export type KeyContext = { typing: boolean; mac: boolean; bindings?: Bindings };

const LEFT_TO_FIELDS = new Set<ViewerAction>(["copy", "selectAll", "deleteSelection"]);

export function keyAction(event: KeyEvent, context: KeyContext): KeyAction | null {
  if (normalizeKey(event.key) === "escape") return "escape";
  const chord = chordOf(event, context.mac);
  const command = chord ? commandFor(chord, context.bindings ?? {}) : null;
  if (!chord || !command) return null;
  const { action } = command;
  if (context.typing && (isBareKey(chord) || typeof action === "object" || LEFT_TO_FIELDS.has(action))) return null;
  return action;
}

export const MASK = "•";

export function maskEdit(secret: string, next: string): string {
  let kept = 0;
  while (kept < next.length && next[kept] === MASK) kept++;
  let end = next.length;
  while (end > kept && next[end - 1] === MASK) end--;
  const before = Math.min(kept, secret.length);
  const after = Math.min(next.length - end, secret.length - before);
  return secret.slice(0, before) + next.slice(kept, end) + secret.slice(secret.length - after);
}

export function masked(secret: string): string {
  return MASK.repeat(secret.length);
}

export function parsePageInput(value: string, count: number): number | null {
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const page = Number(trimmed);
  if (page < 1 || page > count) return null;
  return page - 1;
}
