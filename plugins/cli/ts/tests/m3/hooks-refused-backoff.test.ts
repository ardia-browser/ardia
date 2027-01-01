import assert from "node:assert/strict";
import { test } from "bun:test";
import type { LogSink } from "../../src/hooks/log.ts";
import { type Connect, Service } from "../../src/hooks/service.ts";
import { MethodError, type StreamConnection, Unreachable } from "../../src/stream.ts";

type Step =
  | "unreachable"
  | "refused"
  | "refused-on-change"
  | "drop-before-subscribe"
  | "accepted-then-drop";

async function runScenario(steps: readonly Step[], backoffStart = 1, backoffMax = 4): Promise<number[]> {
  const queue = [...steps];
  const waits: number[] = [];
  const log: LogSink = { write: () => {}, close: () => {} };
  let stopTask: Promise<void> | undefined;
  let service: Service;

  const connect: Connect = async () => {
    const step = queue.shift();
    if (step === undefined) {
      stopTask = service.stop();
      throw new Unreachable("stopped");
    }
    if (step === "unreachable") throw new Unreachable("not running");
    let changed = false;
    return {
      info: new Map(),
      subscribe: async () => {
        if (step === "refused") throw new MethodError("bad_request", "Unknown events: tab.new");
        if (step === "drop-before-subscribe") throw new Unreachable("closed before subscribe");
        if (step === "refused-on-change") {
          if (changed) throw new MethodError("bad_request", "Unknown events: tab.new");
          changed = true;
          service.setHooks([]);
        }
        return new Map();
      },
      nextEvent: () => (step === "accepted-then-drop" ? Promise.reject(new Unreachable("Ardia quit")) : new Promise(() => {})),
      nextDecide: () => new Promise(() => {}),
      close: () => {},
    } as unknown as StreamConnection;
  };

  service = new Service("", log, false, connect, backoffStart, backoffMax);
  service["pause"] = async (seconds: number) => {
    waits.push(seconds);
  };
  await service.runForever();
  await stopTask;
  return waits;
}

test("hooks back off exponentially across repeated subscription refusals up to backoffMax", async () => {
  const waits = await runScenario(["refused", "refused", "refused", "refused"], 1, 4);
  assert.deepEqual(waits, [1, 2, 4, 4]);
});

test("hooks reset backoff after an accepted subscription drops and back off again on later refusals", async () => {
  const waits = await runScenario(["refused", "refused", "accepted-then-drop", "refused", "refused", "refused"], 1, 4);
  assert.deepEqual(waits, [1, 2, 1, 2, 4]);
});

test("hooks reset backoff on refused re-subscription after acceptance and keep backoff across unaccepted failures", async () => {
  const waits = await runScenario(
    ["unreachable", "refused", "drop-before-subscribe", "refused", "refused-on-change", "refused", "accepted-then-drop", "unreachable", "refused"],
    1,
    4,
  );
  assert.deepEqual(waits, [1, 2, 4, 1, 2, 1, 2]);
});
