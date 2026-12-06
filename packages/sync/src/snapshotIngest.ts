import type { Clock } from "./hlc.ts";
import { covered, isApplied, raiseApplied } from "./applied.ts";
import { dropRecord, putRecord } from "./scopeKeys.ts";
import { has, own, putOwn, type ScopeState, type SnapshotFile, type SyncRecord } from "./scopeState.ts";

export const newerPolicy = (incoming: NonNullable<SnapshotFile["disabledPolicy"]>, current: NonNullable<ScopeState["disabledPolicy"]>) =>
  incoming.at > current.at || incoming.at === current.at && (incoming.device === current.device ? incoming.seq > current.seq : incoming.device > current.device);

function see(state: ScopeState, device: string, at: number) {
  const known = own(state.seen, device);
  if (known === undefined || at > known) putOwn(state.seen, device, at);
}

function mergeRecord(state: ScopeState, key: string, record: SyncRecord, clock: Clock): boolean {
  clock.observe(record.h);
  const current = own(state.records, key);
  if (current && current.h >= record.h) return false;
  putRecord(state, key, record);
  return true;
}

export function ingestSnapshot(state: ScopeState, file: SnapshotFile, clock: Clock, changed: Set<string>, preservePrefixes: string[] = []) {
  for (const [device, at] of Object.entries(file.seen)) see(state, device, at);
  see(state, file.device, file.at);
  const policy = file.disabledPolicy ?? (file.disabledPrefixes === undefined ? undefined : { device: file.device, at: file.at, seq: file.vv[file.device] ?? 0, prefixes: file.disabledPrefixes });
  if (policy && (!state.disabledPolicy || newerPolicy(policy, state.disabledPolicy))) {
    state.disabledPolicy = { ...policy, prefixes: [...policy.prefixes] };
    state.disabledPrefixes = [...policy.prefixes];
  }
  const omittedPrefixes = new Set(file.omittedPrefixes ?? []);
  const completeCoverage = file.omittedPrefixes !== undefined;
  const sources = state.omittedPrefixSources ?? {};
  for (const [prefix, writers] of Object.entries(sources)) {
    if (completeCoverage && !omittedPrefixes.has(prefix) && writers.includes(file.device)) {
      const remaining = writers.filter((writer) => writer !== file.device);
      if (remaining.length) sources[prefix] = remaining;
      else delete sources[prefix];
    }
  }
  for (const prefix of omittedPrefixes) {
    const incoming = own(file.omittedPrefixSources, prefix) ?? [file.device];
    putOwn(sources, prefix, [...new Set([...(own(sources, prefix) ?? []), ...incoming])].sort());
  }
  if (Object.keys(sources).length) state.omittedPrefixSources = sources;
  else delete state.omittedPrefixSources;
  const legacyCoverage = file.omittedPrefixes === undefined && file.omittedKeys === undefined;
  const preserveLegacy = [...new Set([...(state.disabledPrefixes ?? []), ...preservePrefixes])];
  const omittedKeys = new Set(file.omittedKeys ?? []);
  for (const [key, record] of Object.entries(file.records)) {
    if (isApplied(state, record.o)) continue;
    if (mergeRecord(state, key, record, clock)) changed.add(key);
  }
  const unsent = new Map(state.outbox.map((op) => [op.k, op.h]));
  for (const key in state.records) {
    const record = state.records[key]!;
    const omitted = file.omittedPrefixes?.some((prefix) => key.startsWith(prefix)) || omittedKeys.has(key) || legacyCoverage && preserveLegacy.some((prefix) => key.startsWith(prefix));
    if (unsent.get(key) !== record.h && own(state.skippedOversized, key) !== record.h && !has(file.records, key) && !omitted && covered(file.vv, record.o)) {
      dropRecord(state, key);
      changed.add(key);
    }
  }
  for (const [device, seq] of Object.entries(file.vv)) raiseApplied(state, device, seq);
}
