import type { HostReply } from "./protocol";

export type Transport = { send(line: string, urgent?: boolean): void; onLine(listener: (line: string) => void): void };

export class PluginError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "PluginError";
    this.code = code;
  }
}

export type RequestOptions = { replyBytes?: number; protocol?: boolean; dropIf?: () => boolean; deadlineMs?: number };

type Timers = { setTimeout?: (task: () => void, ms: number) => unknown; clearTimeout?: (handle: unknown) => void };

export type Rpc = {
  request<T = unknown>(method: string, params?: Record<string, unknown>, options?: RequestOptions): Promise<T>;
  send(message: Record<string, unknown>): void;
  takeReply(message: Record<string, unknown>): boolean;
  pendingCount(): number;
  inFlightBytes(): number;
  close(reason: Error): void;
};

type Waiter = { resolve: (value: unknown) => void; reject: (error: unknown) => void };

export function unwrap(result: unknown, key: string): unknown {
  if (typeof result === "object" && result !== null && !Array.isArray(result) && key in result) return (result as Record<string, unknown>)[key];
  return result;
}

export function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error) ?? String(error);
  } catch {
    return String(error);
  }
}

class LocalEncodingError extends PluginError {}

export function isUnencodable(error: unknown): boolean {
  return error instanceof LocalEncodingError;
}

function replyError(error: HostReply["error"]): PluginError {
  if (typeof error === "string") return new PluginError("failed", error);
  const code = typeof error?.code === "string" ? error.code : "failed";
  const message = typeof error?.message === "string" ? error.message : "The host refused the request.";
  return new PluginError(code, message);
}

export const MAX_IN_FLIGHT = 16;
export const MAX_IN_FLIGHT_BYTES = 12 << 20;
export const PROTOCOL_IN_FLIGHT = 8;
export const PROTOCOL_IN_FLIGHT_BYTES = 8 << 20;
export const MAX_QUEUED = { bulk: 512, protocol: 128 } as const;
export const MAX_QUEUED_BYTES = { bulk: 64 << 20, protocol: 32 << 20 } as const;
export const SMALL_REPLY_BYTES = 4096;

export const MAX_READ_BYTES = 4 << 20;

export const readReplyBytes = (length: number | undefined) => {
  const wanted = typeof length === "number" && Number.isFinite(length) && length >= 0 ? Math.min(length, MAX_READ_BYTES) : MAX_READ_BYTES;
  return Math.ceil(wanted / 3) * 4 + 512;
};

const replyCost = (options: RequestOptions) =>
  typeof options.replyBytes === "number" && Number.isFinite(options.replyBytes) && options.replyBytes > 0 ? Math.ceil(options.replyBytes) : SMALL_REPLY_BYTES;

export function utf8Length(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length && (text.charCodeAt(i + 1) & 0xfc00) === 0xdc00) {
      bytes += 4;
      i++;
    } else bytes += 3;
  }
  return bytes;
}

export function createRpc(transport: Transport): Rpc {
  const waiting = new Map<number, Waiter>();
  let next = 0;
  let closedBy: Error | null = null;

  const send = (message: Record<string, unknown>) => transport.send(JSON.stringify(message));
  type Lane = {
    name: "bulk" | "protocol";
    queued: { id: number; line: string; size: number; cost: number; waiter: Waiter; dropIf?: () => boolean }[];
    queuedBytes: number;
    inFlight: Set<number>;
    bytes: number;
    slots: number;
    budget: number;
  };
  const bulk: Lane = { name: "bulk", queued: [], queuedBytes: 0, inFlight: new Set(), bytes: 0, slots: MAX_IN_FLIGHT, budget: MAX_IN_FLIGHT_BYTES };
  const protocol: Lane = { name: "protocol", queued: [], queuedBytes: 0, inFlight: new Set(), bytes: 0, slots: PROTOCOL_IN_FLIGHT, budget: PROTOCOL_IN_FLIGHT_BYTES };
  const costs = new Map<number, { lane: Lane; cost: number }>();
  const settle = (id: number) => {
    const spent = costs.get(id);
    if (spent) {
      spent.lane.bytes -= spent.cost;
      spent.lane.inFlight.delete(id);
    }
    costs.delete(id);
    waiting.delete(id);
  };
  const expire = (id: number, lane: Lane, method: string, ms: number) => {
    const timeout = new PluginError("timeout", `${method} had no answer from Ardia within ${ms} ms, so it was given up.`);
    const at = lane.queued.findIndex((q) => q.id === id);
    if (at >= 0) {
      const [dropped] = lane.queued.splice(at, 1);
      lane.queuedBytes -= dropped!.size;
      return dropped!.waiter.reject(timeout);
    }
    const waiter = waiting.get(id);
    if (!waiter) return;
    settle(id);
    waiter.reject(timeout);
    pump();
  };
  const fits = (lane: Lane, cost: number) => lane.inFlight.size === 0 || (lane.inFlight.size < lane.slots && lane.bytes + cost <= lane.budget);
  const pumpLane = (lane: Lane) => {
    while (lane.queued.length && !closedBy && fits(lane, lane.queued[0]!.cost)) {
      const { id, line, size, cost, waiter, dropIf } = lane.queued.shift()!;
      lane.queuedBytes -= size;
      if (dropIf?.()) {
        waiter.resolve(undefined);
        continue;
      }
      waiting.set(id, waiter);
      costs.set(id, { lane, cost });
      lane.inFlight.add(id);
      lane.bytes += cost;
      try {
        transport.send(line, lane === protocol);
      } catch (error) {
        settle(id);
        waiter.reject(error);
      }
    }
  };
  const pump = () => {
    pumpLane(protocol);
    pumpLane(bulk);
  };

  return {
    send,
    request<T>(method: string, params: Record<string, unknown> = {}, options: RequestOptions = {}): Promise<T> {
      if (closedBy) return Promise.reject(closedBy);
      const id = ++next;
      let line: string;
      try {
        line = JSON.stringify({ id, method, params });
      } catch (error) {
        return Promise.reject(new LocalEncodingError("unencodable", `The ${method} request couldn't be encoded: ${errorMessage(error)}`));
      }
      return new Promise<T>((resolved, rejected) => {
        const lane = options.protocol ? protocol : bulk;
        const timers = globalThis as Timers;
        let timer: unknown = null;
        const stop = () => {
          if (timer !== null) timers.clearTimeout?.(timer);
          timer = null;
        };
        const resolve = (value: T) => (stop(), resolved(value));
        const reject = (error: unknown) => (stop(), rejected(error));
        const size = utf8Length(line);
        const cost = size + replyCost(options);
        if (lane.queued.length >= MAX_QUEUED[lane.name] || (lane.queued.length > 0 && lane.queuedBytes + size > MAX_QUEUED_BYTES[lane.name])) {
          reject(new PluginError("busy", `Too many ${lane.name === "bulk" ? "requests" : "replies"} are waiting to go to Ardia (${lane.queued.length}, ${lane.queuedBytes} bytes); wait for some to finish.`));
          return;
        }
        lane.queuedBytes += size;
        lane.queued.push({ id, line, size, cost, waiter: { resolve: resolve as (value: unknown) => void, reject }, ...(options.dropIf ? { dropIf: options.dropIf } : {}) });
        const ms = options.deadlineMs;
        if (ms !== undefined && timers.setTimeout) timer = timers.setTimeout(() => expire(id, lane, method, ms), Math.max(0, ms));
        pump();
      });
    },
    takeReply(message) {
      if (typeof message.method === "string" || !("id" in message)) return false;
      if (!("result" in message) && !("error" in message)) return false;
      const id = message.id;
      const waiter = typeof id === "number" ? waiting.get(id) : undefined;
      if (!waiter) return true;
      settle(id as number);
      const reply = message as HostReply;
      if (reply.error !== undefined && reply.error !== null) waiter.reject(replyError(reply.error));
      else waiter.resolve(reply.result);
      pump();
      return true;
    },
    pendingCount: () => waiting.size + bulk.queued.length + protocol.queued.length,
    inFlightBytes: () => bulk.bytes + protocol.bytes,
    close(reason) {
      if (closedBy) return;
      closedBy = reason;
      const waiters = [...waiting.values(), ...bulk.queued.splice(0).map((q) => q.waiter), ...protocol.queued.splice(0).map((q) => q.waiter)];
      waiting.clear();
      costs.clear();
      for (const lane of [bulk, protocol]) {
        lane.bytes = 0;
        lane.queuedBytes = 0;
        lane.inFlight.clear();
      }
      for (const waiter of waiters) waiter.reject(reason);
    },
  };
}
