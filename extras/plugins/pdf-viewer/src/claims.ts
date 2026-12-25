import { COMMANDS, keysFor } from "./shortcuts.ts";
import type { Bindings } from "./shortcuts.ts";

export type ClaimPorts = {
  register(command: string, keys: string): Promise<unknown>;
  unregister(command: string): Promise<unknown>;
};

export const CLAIMED = ["zoomIn", "zoomOut", "actualSize", "find", "findNext", "findPrevious", "save", "saveAs", "print", "duplicate"] as const;

const BY_KEY = ":key";

export const commandOf = (name: string): string => (name.endsWith(BY_KEY) ? name.slice(0, -BY_KEY.length) : name);

const nameOf = (id: string): string => `pdf-viewer.${id}${BY_KEY}`;

const ORDER = ["mod", "ctrl", "alt", "shift"];

export function hostKeys(chord: string): string | null {
  const parts = chord.split(/\+(?!$)/);
  const key = parts.pop() ?? "";
  if (!parts.includes("mod") || !key) return null;
  return [...ORDER.filter((name) => parts.includes(name)), key].join("+");
}

export function claimsFor(bindings: Bindings, marked: boolean): Array<[command: string, keys: string]> {
  return CLAIMED.flatMap((id) => {
    const command = COMMANDS.find((entry) => entry.id === id);
    if (!command || (id === "duplicate" && !marked)) return [];
    const keys = keysFor(command, bindings).flatMap((chord) => hostKeys(chord) ?? []);
    if (id === "zoomIn" && keys.includes("mod+=")) keys.push("mod+shift+=", "mod++");
    return keys.map((each): [string, string] => [nameOf(id), each]);
  });
}

export class Claims {
  private readonly ports: ClaimPorts;
  private held = "";
  private turn: Promise<unknown> = Promise.resolve();

  constructor(ports: ClaimPorts) {
    this.ports = ports;
  }

  sync(wanted: ReadonlyArray<readonly [string, string]>): Promise<unknown> {
    const next = JSON.stringify(wanted);
    if (next === this.held) return this.turn;
    this.held = next;
    this.turn = this.turn.then(async () => {
      if (next !== this.held) return;
      await Promise.all(CLAIMED.map((id) => this.ports.unregister(nameOf(id)).catch(() => {})));
      await Promise.all(wanted.map(([command, keys]) => this.ports.register(command, keys).catch(() => {})));
    });
    return this.turn;
  }
}
