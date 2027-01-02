import { test } from "node:test";
import assert from "node:assert/strict";

import { DarklineClient } from "../src/client.ts";
import type { Exited, Output } from "../src/client.ts";

const settle = () => new Promise((done) => setImmediate(done));

test("each engine stop is reported with its own reason, not an earlier one", async () => {
  let output: (event: Output) => void = () => {};
  let exit: (event: Exited) => void = () => {};
  let id = 0;
  const engine = new DarklineClient({
    port: {
      spawn: async () => ({ id: ++id }),
      write: async () => {},
      kill: async () => {},
      onOutput: (listener) => (output = listener),
      onExit: (listener) => (exit = listener),
    },
    launch: async () => ({ command: "ardia-darkline", args: [] }),
    timers: { set: () => 1, clear: () => {} },
    now: () => 0,
  });
  const stops = async (reason: string) => {
    const asked = engine.request("ping").catch((error: Error) => error.message);
    await settle();
    if (reason) output({ id, stream: "stderr", data: `${reason}\n` });
    exit({ id, code: 1, signal: null });
    const message = await asked;
    await settle();
    return message;
  };
  assert.equal(await stops("bad font table"), "The PDF engine stopped: bad font table");
  assert.equal(await stops(""), "The PDF engine stopped.");
  assert.equal(await stops("out of memory"), "The PDF engine stopped: out of memory");
});
