import assert from "node:assert/strict";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { Service } from "../../src/hooks/service.ts";
import { MethodError, type StreamConnection, Unreachable } from "../../src/stream.ts";

test("hooks wait longer each time Ardia refuses the subscription, and start over once it's accepted", async () => {
  const answers = ["refused", "refused", "refused", "refused on change", "refused", "accepted", "refused", "refused"];
  const waits: number[] = [];
  const connect = async (): Promise<StreamConnection> => {
    let answer = answers.shift();
    if (answer === undefined) void service.stop();
    return {
      info: new Map(),
      subscribe: async () => {
        if (answer === "refused") throw new MethodError("bad_request", "Unknown events: tab.new");
        if (answer === "refused on change") {
          answer = "refused";
          service.setHooks([]);
        }
        return new Map();
      },
      nextEvent: () => (answer === "accepted" ? Promise.reject(new Unreachable("Ardia quit")) : new Promise(() => {})),
      nextDecide: () => new Promise(() => {}),
      close: () => {},
    } as unknown as StreamConnection;
  };
  const service = new Service("", { write: () => {}, close: () => {} }, false, connect, 1, 4);
  service["pause"] = async (seconds: number) => void waits.push(seconds);
  await service.runForever();
  assert.deepEqual(waits, [1, 2, 4, 1, 2, 1, 2]);
});
