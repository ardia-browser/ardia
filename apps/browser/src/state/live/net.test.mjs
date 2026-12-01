import assert from "node:assert/strict";
import { test } from "node:test";
import { request, REQUEST_TIMEOUT_MS } from "./net.ts";
import { LiveError } from "./types.ts";

const turn = () => new Promise(setImmediate);

for (const honoursAbort of [true, false]) {
  test(`a request the server never answers fails as a network error after its timeout, and is aborted (fetch ${honoursAbort ? "honours" : "ignores"} the abort)`, async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout"] });
    const real = globalThis.fetch;
    let signal;
    globalThis.fetch = (_url, init) => {
      signal = init.signal;
      return new Promise((_, reject) => honoursAbort && init.signal.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError"))));
    };
    try {
      let settled = false;
      const pending = request("https://example.test/slow");
      pending.catch(() => undefined).finally(() => (settled = true));
      t.mock.timers.tick(REQUEST_TIMEOUT_MS - 1);
      await turn();
      assert.equal(settled, false);
      t.mock.timers.tick(1);
      await assert.rejects(pending, (error) => error instanceof LiveError && error.kind === "network");
      assert.equal(signal.aborted, true);
    } finally {
      globalThis.fetch = real;
    }
  });
}

test("an answered request returns its body and isn't aborted later", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const real = globalThis.fetch;
  let signal;
  globalThis.fetch = async (_url, init) => ((signal = init.signal), new Response(JSON.stringify({ ok: 1 }), { status: 200 }));
  try {
    assert.deepEqual(await request("https://example.test/fast"), { ok: 1 });
    t.mock.timers.tick(REQUEST_TIMEOUT_MS);
    assert.equal(signal.aborted, false);
  } finally {
    globalThis.fetch = real;
  }
});
