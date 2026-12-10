import { covered, isApplied, markApplied, raiseApplied } from "./applied.ts";
import type { Clock } from "./hlc.ts";
import { dropRecord, putRecord } from "./scopeKeys.ts";
import { has, own, putOwn, type LogFile, type ScopeState, type SnapshotFile, type SyncRecord } from "./scopeState.ts";

export function see(state: ScopeState, device: string, at: number) {
  const known = own(state.seen, device);
  if (known === undefined || at > known) putOwn(state.seen, device, at);
}

type Merged = "kept" | "unchanged" | "refused";

function mergeRemote(state: ScopeState, key: string, record: SyncRecord, clock: Clock): Merged {
  if (!clock.accepts(record.h)) return "refused";
  return mergeRecord(state, key, record, clock) ? "kept" : "unchanged";
}

export function mergeRecord(state: ScopeState, key: string, record: SyncRecord, clock: Clock): boolean {
  clock.observe(record.h);
  const current = own(state.records, key);
  if (current && current.h >= record.h) return false;
  putRecord(state, key, record);
  return true;
}

export function ingestLog(state: ScopeState, file: LogFile, clock: Clock, changed: Set<string>) {
  see(state, file.device, file.at);
  if (isApplied(state, [file.device, file.seq])) return;
  let refused = false;
  for (const op of file.ops) {
    const merged = mergeRemote(state, op.k, { h: op.h, v: op.v, o: [file.device, file.seq] }, clock);
    if (merged === "kept") changed.add(op.k);
    else if (merged === "refused") refused = true;
  }
  if (!refused) markApplied(state, file.device, file.seq);
}

export function ingestSnapshot(state: ScopeState, file: SnapshotFile, clock: Clock, changed: Set<string>) {
  for (const [device, at] of Object.entries(file.seen)) see(state, device, at);
  see(state, file.device, file.at);
  const heldBelow = new Map<string, number>();
  for (const [key, record] of Object.entries(file.records)) {
    if (isApplied(state, record.o)) continue;
    const merged = mergeRemote(state, key, record, clock);
    if (merged === "kept") changed.add(key);
    else if (merged === "refused") {
      const [origin, seq] = record.o;
      const below = Math.max(seq - 1, 0);
      heldBelow.set(origin, Math.min(heldBelow.get(origin) ?? below, below));
    }
  }
  const unsent = new Map(state.outbox.map((op) => [op.k, op.h]));
  for (const key in state.records) {
    const record = state.records[key]!;
    if (unsent.get(key) !== record.h && own(state.skippedOversized, key) !== record.h && !has(file.records, key) && covered(file.vv, record.o)) {
      dropRecord(state, key);
      changed.add(key);
    }
  }
  for (const [device, seq] of Object.entries(file.vv)) raiseApplied(state, device, Math.min(seq, heldBelow.get(device) ?? seq));
}
