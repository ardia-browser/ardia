import { dropBase, dropRecord, putRecord } from "./scopeKeys.ts";
import { markApplied } from "./applied.ts";
import { own, putOwn, see, type LogFile, type ScopeOptions, type ScopeState, type Transport } from "./scopeState.ts";

const settling = new WeakMap<ScopeState, (() => void)[]>();

export function settleWhenDurable(state: ScopeState, settle: () => void) {
  const queue = settling.get(state);
  if (queue) queue.push(settle);
  else settling.set(state, [settle]);
}

export function settleDurable(state: ScopeState) {
  const queue = settling.get(state);
  if (!queue) return;
  settling.delete(state);
  for (const settle of queue) settle();
}

function appendOutgoing(state: ScopeState, device: string, now: number, ops: LogFile["ops"], updateOrigins: boolean) {
  const seq = ++state.seq;
  if (updateOrigins) {
    for (const op of ops) {
      const record = own(state.records, op.k);
      if (record?.h === op.h) putRecord(state, op.k, { ...record, o: [device, seq] });
    }
  }
  (state.journal ??= []).push({ v: 1, kind: "log", device, seq, at: now, ops });
}

export function utf8Size(text: string): number {
  if (!/[^\x00-\x7f]/.test(text)) return text.length;
  let bytes = 0;
  for (const char of text) {
    const code = char.codePointAt(0)!;
    if (code <= 0x7f) bytes += 1;
    else if (code <= 0x7ff) bytes += 2;
    else bytes += char.length === 2 ? 4 : 3;
  }
  return bytes;
}

export function discardUnsent(state: ScopeState, ops: LogFile["ops"]) {
  for (const op of ops) {
    if (own(state.records, op.k)?.h !== op.h) continue;
    dropRecord(state, op.k);
    dropBase(state, op.k);
  }
}

function queueOutgoing(state: ScopeState, device: string, now: number, options: ScopeOptions) {
  const { maxPayloadBytes, writeDeadline } = options;
  if (writeDeadline) {
    const expired = new Set(state.outbox.filter((op) => (writeDeadline(op.k, op.v) ?? Infinity) <= now));
    discardUnsent(state, [...expired]);
    state.outbox = state.outbox.filter((op) => !expired.has(op));
  }
  if (!state.outbox.length) return 0;
  if (maxPayloadBytes === undefined) {
    appendOutgoing(state, device, now, state.outbox, false);
    state.outbox = [];
    return 0;
  }
  const budget = maxPayloadBytes - 1024;
  const sizes = state.outbox.map((op) => utf8Size(JSON.stringify(op)) + 1);
  let ops: LogFile["ops"] = [];
  let bytes = 0;
  let skipped = 0;
  for (const [index, op] of state.outbox.entries()) {
    const size = sizes[index]!;
    if (size > budget) {
      if (own(state.records, op.k)?.h === op.h) {
        putOwn((state.skippedOversized ??= Object.create(null)), op.k, op.h);
        skipped++;
      }
      continue;
    }
    if (bytes + size > budget) {
      appendOutgoing(state, device, now, ops, true);
      ops = [];
      bytes = 0;
    }
    ops.push(op);
    bytes += size;
  }
  if (ops.length) appendOutgoing(state, device, now, ops, true);
  state.outbox = [];
  return skipped;
}

async function findOutgoing(state: ScopeState, transport: Transport, scope: string, file: LogFile, payload: string) {
  const known = Object.entries(state.files).filter(([, entry]) => entry.k !== "bad");
  const landed = known.find(([, entry]) => entry.k === "log" && entry.d === file.device && entry.s === file.seq);
  if (landed) return landed[0];
  const listing = await transport.read(scope, known.map(([id]) => id));
  const match = listing.files.find((entry) => entry.payload === payload);
  if (match) return match.id;
  return listing.pending.length || listing.damaged.length ? null : undefined;
}

function finishOutgoing(state: ScopeState, file: LogFile, payload: string, id: string, now: number) {
  state.files[id] = { d: file.device, k: "log", s: file.seq, at: file.at, b: payload.length };
  markApplied(state, file.device, file.seq);
  see(state, file.device, now);
}

export async function recoverRemovedOutgoing(state: ScopeState, transport: Transport, scope: string, now: number, discard: (key: string) => boolean) {
  const remaining: LogFile[] = [];
  const absent: LogFile["ops"] = [];
  const landed: { file: LogFile; payload: string; id: string }[] = [];
  let pending = false;
  for (const file of state.journal ?? []) {
    const dropped = file.ops.filter((op) => discard(op.k));
    if (!dropped.length) {
      remaining.push(file);
      continue;
    }
    const payload = JSON.stringify(file);
    const id = await findOutgoing(state, transport, scope, file, payload);
    if (id === null) {
      pending = true;
      remaining.push(file);
      continue;
    }
    if (id === undefined) {
      absent.push(...dropped);
      const ops = file.ops.filter((op) => !discard(op.k));
      if (ops.length) remaining.push({ ...file, ops });
    } else landed.push({ file, payload, id });
  }
  const settled = absent.length > 0 || landed.length > 0;
  if (settled) {
    discardUnsent(state, absent);
    for (const { file, payload, id } of landed) finishOutgoing(state, file, payload, id, now);
    if (remaining.length) state.journal = remaining;
    else delete state.journal;
  }
  return { pending, settled };
}

export async function flush(state: ScopeState, transport: Transport, scope: string, device: string, time: number | (() => number), options: ScopeOptions = {}) {
  const now = typeof time === "number" ? () => time : time;
  const previousSeq = state.seq;
  const skipped = queueOutgoing(state, device, now(), options);
  if (skipped) options.countOversized?.(skipped);
  if (!state.journal?.length) return;
  if (options.persist) {
    await options.persist(state.journal);
    settleDurable(state);
  }
  const { writeDeadline } = options;
  for (let index = 0; index < state.journal.length;) {
    let file = state.journal[index]!;
    let payload = JSON.stringify(file);
    let id: string | null = null;
    let checkedCarrier = file.seq > previousSeq;
    let rejectedAt = -Infinity;
    while (id === null) {
      const at = Math.max(now(), rejectedAt);
      const expired = new Set<LogFile["ops"][number]>();
      let notAfter = Infinity;
      if (writeDeadline) {
        for (const op of file.ops) {
          const deadline = writeDeadline(op.k, op.v);
          if (deadline === undefined) continue;
          if (deadline <= at) expired.add(op);
          else if (deadline < notAfter) notAfter = deadline;
        }
      }
      if (expired.size) {
        if (!checkedCarrier) {
          const landed = await findOutgoing(state, transport, scope, file, payload);
          if (landed === null) break;
          id = landed ?? null;
          checkedCarrier = true;
          continue;
        }
        file = { ...file, ops: file.ops.filter((op) => !expired.has(op)) };
        state.journal[index] = file;
        discardUnsent(state, [...expired]);
        await options.persist?.(state.journal);
        payload = JSON.stringify(file);
        continue;
      }
      id = await transport.write(scope, payload, Number.isFinite(notAfter) ? notAfter : undefined);
      if (id === null) {
        if (!Number.isFinite(notAfter)) throw new Error("[sync] carrier write returned no file ID");
        rejectedAt = notAfter;
      }
    }
    if (id === null) {
      index++;
      continue;
    }
    finishOutgoing(state, file, payload, id, now());
    state.journal.splice(index, 1);
    if (state.journal.length) options.checkpointOutgoing?.();
  }
  if (state.journal.length) return;
  delete state.journal;
  settleDurable(state);
}
