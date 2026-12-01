import type { Adapter, Extraction } from "./scopeState.ts";

export type LocalExtension = {
  id: string;
  syncable: boolean;
  version?: string;
  approved?: boolean;
  fingerprint?: string;
  userDisabled?: boolean;
  incognito?: boolean;
  pinned?: boolean;
};

export type LocalExtensions = { ready: boolean; extensions: LocalExtension[]; pending: string[]; settling?: string[]; queued?: string[] };

type ExtensionState = { on: boolean; inc: boolean; pin: boolean };
type ExtensionRemoval = { removed: true };

export type ExtensionIntent = { kind: "installed" | "uninstalled" | "held"; g: number };

export type ExtensionChange =
  | { kind: "install"; id: string; record: ExtensionState }
  | { kind: "reconcile"; id: string; record: ExtensionState }
  | { kind: "cancel"; id: string };

interface ExtensionsHost {
  read(): Promise<LocalExtensions | null>;
  change(change: ExtensionChange): Promise<boolean>;
  intents(): Record<string, ExtensionIntent>;
  settleIntents(published: Record<string, number>): void;
  keepInstalled(id: string): void;
  hold(id: string): boolean;
  release(id: string): void;
  countHeldInstall?(): void;
}

export type ExtensionsAdapter = Adapter & {
  reconcile(visible: Map<string, unknown>, now: number, held?: () => boolean): Promise<void>;
};

export const EXTENSION_PREFIX = "ext:";
const EXTENSION_APPROVAL_PREFIX = "ext:v:";
const EXTENSION_RETRY_MS = 3_600_000;

export const extensionKey = (id: string) => `${EXTENSION_PREFIX}${id}`;
export const extensionApprovalKey = (id: string) => `${EXTENSION_APPROVAL_PREFIX}${id}`;
const extensionIdOf = (key: string) =>
  key.startsWith(EXTENSION_APPROVAL_PREFIX) ? key.slice(EXTENSION_APPROVAL_PREFIX.length) : key.slice(EXTENSION_PREFIX.length);
const isStateKey = (key: string) => key.startsWith(EXTENSION_PREFIX) && !key.startsWith(EXTENSION_APPROVAL_PREFIX);

const isRemoval = (v: unknown): v is ExtensionRemoval => !!v && typeof v === "object" && (v as ExtensionRemoval).removed === true;

const isExtensionState = (v: unknown): v is ExtensionState =>
  !!v &&
  typeof v === "object" &&
  !isRemoval(v) &&
  typeof (v as ExtensionState).on === "boolean" &&
  typeof (v as ExtensionState).inc === "boolean" &&
  typeof (v as ExtensionState).pin === "boolean";

const localState = (e: LocalExtension): ExtensionState => ({ on: !e.userDisabled, inc: !!e.incognito, pin: !!e.pinned });

const sameState = (a: ExtensionState, b: ExtensionState) => a.on === b.on && a.inc === b.inc && a.pin === b.pin;

const arrivesOff = (record: ExtensionState): ExtensionState => ({ on: false, inc: false, pin: record.pin });

const neverTurnedOn = (record: ExtensionState, here: ExtensionState): ExtensionState => ({ on: record.on && here.on, inc: record.inc && here.inc, pin: record.pin });

export function extensionsAdapter(host: ExtensionsHost): ExtensionsAdapter {
  const tried = new Map<string, number>();
  const unsettled = new Set<string>();
  const run = async (change: ExtensionChange) => {
    const ok = await host.change(change);
    if (ok) unsettled.delete(change.id);
    else unsettled.add(change.id);
    return ok;
  };

  const reconcileOne = async (id: string, record: unknown, local: LocalExtensions, intents: Record<string, ExtensionIntent>, joined: boolean, held: () => boolean) => {
    if (held()) return false;
    const e = local.extensions.find((x) => x.id === id);
    const pending = local.pending.includes(id);
    const queued = !!local.queued?.includes(id);
    const heldHere = intents[id]?.kind === "held";
    if (isRemoval(record)) {
      if (intents[id]?.kind === "installed") return true;
      if (!e && (pending || queued)) return run({ kind: "cancel", id });
      if (!heldHere && !joined && e?.syncable) host.keepInstalled(id);
      return true;
    }
    if (!isExtensionState(record)) return true;
    if (e) {
      if (!e.syncable) return true;
      const wanted = heldHere || !joined ? neverTurnedOn(record, localState(e)) : record;
      if (!sameState(wanted, localState(e))) return run({ kind: "reconcile", id, record: wanted });
      return true;
    }
    if (intents[id]?.kind === "uninstalled") return true;
    if (!host.hold(id)) return false;
    if (!heldHere) host.countHeldInstall?.();
    return run({ kind: "install", id, record: arrivesOff(record) });
  };

  return {
    prefix: EXTENSION_PREFIX,
    adoptRemoteOnJoin: true,
    extract: async (base, queued, _now, known) => {
      const local = await host.read();
      if (!local?.ready) return null;
      const intents = host.intents();
      const values = new Map<string, unknown>();
      const captured: Record<string, number> = {};
      const installed = new Set<string>();
      const settling = new Set([...local.pending, ...(local.settling ?? []), ...unsettled]);
      for (const e of local.extensions) {
        if (!e.syncable || !e.version) continue;
        installed.add(e.id);
        if (settling.has(e.id)) continue;
        if (intents[e.id]?.kind === "held") {
          if (e.userDisabled) continue;
          host.release(e.id);
        }
        const key = extensionKey(e.id);
        const stored = base(key);
        const explicit = intents[e.id]?.kind === "installed";
        if (!explicit && ((known(key) && stored === undefined) || isRemoval(stored))) continue;
        values.set(key, localState(e));
        if (explicit) captured[e.id] = intents[e.id]!.g;
      }
      for (const [id, intent] of Object.entries(intents)) {
        if (intent.kind !== "uninstalled" || installed.has(id)) continue;
        values.set(extensionKey(id), { removed: true } satisfies ExtensionRemoval);
        captured[id] = intent.g;
      }
      return {
        values,
        ignore: (key) => !values.has(key),
        republish: (key) => isStateKey(key) && extensionIdOf(key) in captured && !queued(key),
        published: (keys) => {
          const settled = Object.fromEntries([...keys].filter(isStateKey).map(extensionIdOf).filter((id) => id in captured).map((id) => [id, captured[id]!]));
          if (Object.keys(settled).length) host.settleIntents(settled);
        },
      } satisfies Extraction;
    },
    apply: async (visible, changed, _base, records) => {
      const local = await host.read();
      if (!local?.ready) return false;
      const intents = host.intents();
      let ok = true;
      for (const id of new Set([...changed].map(extensionIdOf))) {
        ok = (await reconcileOne(id, visible.get(extensionKey(id)), local, intents, records.joined, records.held)) && ok;
      }
      return ok && !records.held();
    },
    reconcile: async (visible, now, held = () => false) => {
      const local = await host.read();
      if (!local?.ready) return;
      const intents = host.intents();
      for (const [key, record] of visible) {
        if (!isStateKey(key) || !isExtensionState(record)) continue;
        const id = extensionIdOf(key);
        if (local.extensions.some((x) => x.id === id)) continue;
        if (held()) return;
        if (local.pending.includes(id) || now - (tried.get(id) ?? -Infinity) < EXTENSION_RETRY_MS) continue;
        tried.set(id, now);
        await reconcileOne(id, record, local, intents, true, held);
      }
    },
  };
}
