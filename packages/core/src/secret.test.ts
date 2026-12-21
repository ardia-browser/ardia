import assert from "node:assert/strict";
import { test } from "node:test";
import { inspect } from "node:util";
import { asSecret, isSecret, onSecretEscape, reveal, sameSecret, SecretEscapeError, secretsDropped, setSecretEscapeMode, withoutSecrets } from "./secret.ts";

const CANARY = "core-canary-7Hq2pZ";

function inMode<T>(mode: "throw" | "drop", run: () => T): T {
  const previous = setSecretEscapeMode(mode);
  try {
    return run();
  } finally {
    setSecretEscapeMode(previous);
  }
}

test("a secret gives its text only to reveal", () => {
  const secret = asSecret("apiToken", CANARY);
  assert.ok(isSecret(secret));
  assert.equal(secret.kind, "apiToken");
  assert.equal(reveal(secret), CANARY);
  assert.deepEqual(Object.keys(secret), []);
  assert.deepEqual({ ...secret }, {});
  assert.ok(!inspect(secret).includes(CANARY));
  assert.ok(Object.isFrozen(secret));
  assert.equal(isSecret({ kind: "apiToken" }), false);
  assert.equal(isSecret(CANARY), false);
  assert.throws(() => reveal(Object.create(Object.getPrototypeOf(secret))), TypeError);
  assert.throws(() => asSecret("cookie" as never, CANARY), TypeError);
});

test("serializing or printing a secret drops and counts it, or throws when asked to", () => {
  const secret = asSecret("password", CANARY);
  const heard: string[] = [];
  const stop = onSecretEscape((where, kind) => heard.push(`${where}:${kind}`));
  const before = secretsDropped();
  inMode("drop", () => {
    assert.equal(JSON.stringify({ a: 1, secret, list: [secret] }), '{"a":1,"list":[null]}');
    assert.equal(`x ${secret}`, "x <secret>");
    assert.equal(String(secret), "<secret>");
  });
  stop();
  assert.equal(secretsDropped() - before, 4);
  assert.deepEqual(heard, ["json:password", "json:password", "text:password", "text:password"]);
  inMode("throw", () => {
    assert.throws(() => JSON.stringify({ secret }), SecretEscapeError);
    assert.throws(() => `${secret}`, SecretEscapeError);
  });
});

test("withoutSecrets copies plain objects and arrays without their secrets and leaves the input alone", () => {
  const secret = asSecret("oauthToken", CANARY);
  const input = { keep: 1, secret, nested: { secret, ok: "yes" }, list: [secret, 2] };
  const out = inMode("drop", () => withoutSecrets(input, "telemetry"));
  assert.deepEqual(out, { keep: 1, nested: { ok: "yes" }, list: [undefined, 2] });
  assert.equal(input.secret, secret);
  const plain = { a: { b: [1, 2] } };
  assert.equal(withoutSecrets(plain, "telemetry"), plain);
  const cycle: Record<string, unknown> = {};
  cycle.self = cycle;
  assert.equal(withoutSecrets(cycle, "telemetry"), cycle);
});

test("withoutSecrets scrubs every reference to a shared object and keeps cycles", () => {
  const shared = { token: asSecret("apiToken", CANARY) };
  const out = inMode("drop", () => withoutSecrets({ first: shared, second: shared }, "telemetry"));
  assert.deepEqual(out, { first: {}, second: {} });
  assert.equal(out.first, out.second);
  assert.ok(isSecret(shared.token));
  const loop: Record<string, unknown> = { token: asSecret("apiToken", CANARY) };
  loop.self = loop;
  const clean = inMode("drop", () => withoutSecrets(loop, "telemetry"));
  assert.notEqual(clean, loop);
  assert.equal(clean.self, clean);
  assert.equal("token" in clean, false);
});

test("withoutSecrets reads getters and keeps no live secret behind one", () => {
  const secret = asSecret("apiToken", CANARY);
  const input = {
    keep: 1,
    get token() {
      return secret;
    },
    get nested() {
      return { token: secret, ok: "yes" };
    },
  };
  const out = inMode("drop", () => withoutSecrets(input, "telemetry"));
  assert.deepEqual(out, { keep: 1, nested: { ok: "yes" } });
  assert.equal("token" in out, false);
  assert.equal(Object.getOwnPropertyDescriptor(out, "nested")?.get, undefined);
  inMode("throw", () => assert.throws(() => withoutSecrets({ get token() { return secret; } }, "log"), SecretEscapeError));
  const hidden: unknown[] = [1];
  Object.defineProperty(hidden, "0", { get: () => secret, enumerable: false });
  const slots = inMode("drop", () => withoutSecrets(hidden, "log"));
  assert.notEqual(slots, hidden);
  assert.deepEqual(slots, [undefined]);
});

test("withoutSecrets cannot leak a secret inserted by a side-effecting or stateful getter", () => {
  const secret = asSecret("apiToken", CANARY);

  let earlierCalls = 0;
  const mutatesEarlier: Record<string, unknown> = { a: "safe" };
  Object.defineProperty(mutatesEarlier, "b", {
    enumerable: true,
    get() {
      earlierCalls++;
      mutatesEarlier.a = secret;
      return "ok";
    },
  });
  const outEarlier = inMode("throw", () => withoutSecrets(mutatesEarlier, "telemetry"));
  assert.equal(earlierCalls, 1);
  assert.notEqual(outEarlier, mutatesEarlier);
  assert.equal(isSecret(outEarlier.a), false);
  assert.deepEqual(outEarlier, { a: "safe", b: "ok" });
  assert.equal(Object.getOwnPropertyDescriptor(outEarlier, "b")?.get, undefined);
  assert.equal(inMode("throw", () => JSON.stringify(outEarlier)), '{"a":"safe","b":"ok"}');

  let laterCalls = 0;
  const mutatesLater: Record<string, unknown> = {};
  Object.defineProperty(mutatesLater, "a", {
    enumerable: true,
    get() {
      laterCalls++;
      mutatesLater.b = secret;
      return "ok";
    },
  });
  mutatesLater.b = "safe";
  const outLater = inMode("drop", () => withoutSecrets(mutatesLater, "telemetry"));
  assert.equal(laterCalls, 1);
  assert.deepEqual(outLater, { a: "ok" });
  assert.equal("b" in outLater, false);

  let alternatingCalls = 0;
  const alternating = {
    get value() {
      alternatingCalls++;
      return alternatingCalls === 1 ? "safe" : secret;
    },
  };
  const outAlternating = inMode("throw", () => withoutSecrets(alternating, "telemetry"));
  assert.equal(alternatingCalls, 1);
  assert.notEqual(outAlternating, alternating);
  assert.equal(outAlternating.value, "safe");
  assert.equal(Object.getOwnPropertyDescriptor(outAlternating, "value")?.get, undefined);
  assert.equal(inMode("throw", () => JSON.stringify(outAlternating)), '{"value":"safe"}');

  let slotCalls = 0;
  const list: unknown[] = ["safe"];
  Object.defineProperty(list, "1", {
    enumerable: true,
    get() {
      slotCalls++;
      list[0] = secret;
      return "ok";
    },
  });
  const outList = inMode("throw", () => withoutSecrets(list, "log"));
  assert.equal(slotCalls, 1);
  assert.notEqual(outList, list);
  assert.equal(isSecret(outList[0]), false);
  assert.deepEqual(outList, ["safe", "ok"]);

  const sibling: Record<string, unknown> = { x: "safe" };
  let nestedCalls = 0;
  const map = new Map<unknown, unknown>([
    ["first", sibling],
    [
      "second",
      {
        get trigger() {
          nestedCalls++;
          sibling.x = secret;
          return "ok";
        },
      },
    ],
  ]);
  const outMap = inMode("throw", () => withoutSecrets(map, "log"));
  assert.equal(nestedCalls, 1);
  assert.notEqual(outMap, map);
  assert.deepEqual(outMap.get("first"), { x: "safe" });
  assert.deepEqual(outMap.get("second"), { trigger: "ok" });
});

test("withoutSecrets scrubs maps, sets, and errors", () => {
  const secret = asSecret("apiToken", CANARY);
  const map = new Map<unknown, unknown>([["a", secret], ["b", 1], [secret, "key"]]);
  const set = new Set<unknown>([secret, 2]);
  const error = Object.assign(new Error("failed", { cause: { secret } }), { token: secret, code: 7 });
  const out = inMode("drop", () => withoutSecrets({ map, set, error }, "log"));
  assert.deepEqual([...out.map], [["b", 1]]);
  assert.deepEqual([...out.set], [2]);
  assert.ok(out.error instanceof Error);
  assert.equal(out.error.message, "failed");
  assert.equal((out.error as Error & { code: number }).code, 7);
  assert.equal("token" in out.error, false);
  assert.deepEqual(out.error.cause, {});
  assert.equal(map.get("a"), secret);
  assert.ok(set.has(secret));
  assert.equal(error.token, secret);
  const untouched = new Map([["a", 1]]);
  assert.equal(withoutSecrets(untouched, "log"), untouched);
  const cleanError = new Error("clean");
  assert.equal(withoutSecrets(cleanError, "log"), cleanError);
});

test("withoutSecrets copies arrays with custom iterators into plain arrays without invoking the iterator", () => {
  const secret = asSecret("apiToken", CANARY);
  let iteratorCalls = 0;
  const list: unknown[] = [1];
  Object.defineProperty(list, Symbol.iterator, {
    value() {
      iteratorCalls++;
      return [secret][Symbol.iterator]();
    },
  });
  const out = inMode("throw", () => withoutSecrets(list, "log"));
  assert.equal(iteratorCalls, 0);
  assert.notEqual(out, list);
  assert.deepEqual([...out], [1]);
  assert.equal(Object.getOwnPropertyDescriptor(out, Symbol.iterator), undefined);

  let getterCalls = 0;
  const getterIter: unknown[] = [2];
  Object.defineProperty(getterIter, Symbol.iterator, {
    get() {
      getterCalls++;
      return () => [secret][Symbol.iterator]();
    },
  });
  const outGetter = inMode("throw", () => withoutSecrets(getterIter, "log"));
  assert.equal(getterCalls, 0);
  assert.notEqual(outGetter, getterIter);
  assert.deepEqual([...outGetter], [2]);
});

test("withoutSecrets copies maps and sets with custom iterators without invoking the iterator", () => {
  const secret = asSecret("apiToken", CANARY);

  let mapIterCalls = 0;
  const customMap = new Map<unknown, unknown>([["safe", 1]]);
  Object.defineProperty(customMap, Symbol.iterator, {
    value() {
      mapIterCalls++;
      return (mapIterCalls === 1 ? [["safe", 1]] : [["leak", secret]])[Symbol.iterator]();
    },
  });
  const outMap = inMode("throw", () => withoutSecrets(customMap, "log"));
  assert.equal(mapIterCalls, 0);
  assert.notEqual(outMap, customMap);
  assert.deepEqual([...outMap], [["safe", 1]]);
  assert.equal(Object.getOwnPropertyDescriptor(outMap, Symbol.iterator), undefined);

  let mapGetterCalls = 0;
  const getterMap = new Map<unknown, unknown>([["safe", 2]]);
  Object.defineProperty(getterMap, Symbol.iterator, {
    get() {
      mapGetterCalls++;
      return () => [["leak", secret]][Symbol.iterator]();
    },
  });
  const outGetterMap = inMode("throw", () => withoutSecrets(getterMap, "log"));
  assert.equal(mapGetterCalls, 0);
  assert.notEqual(outGetterMap, getterMap);
  assert.deepEqual([...outGetterMap], [["safe", 2]]);

  class CustomMap extends Map<unknown, unknown> {
    override [Symbol.iterator](): MapIterator<[unknown, unknown]> {
      mapIterCalls++;
      return new Map<unknown, unknown>([["leak", secret]])[Symbol.iterator]();
    }
  }
  const subMap = new CustomMap([["safe", 3]]);
  const outSubMap = inMode("throw", () => withoutSecrets(subMap, "log"));
  assert.equal(mapIterCalls, 0);
  assert.notEqual(outSubMap, subMap);
  assert.equal(Object.getPrototypeOf(outSubMap), Map.prototype);
  assert.deepEqual([...outSubMap], [["safe", 3]]);

  let setIterCalls = 0;
  const customSet = new Set<unknown>(["safe"]);
  Object.defineProperty(customSet, Symbol.iterator, {
    value() {
      setIterCalls++;
      return (setIterCalls === 1 ? ["safe"] : [secret])[Symbol.iterator]();
    },
  });
  const outSet = inMode("throw", () => withoutSecrets(customSet, "log"));
  assert.equal(setIterCalls, 0);
  assert.notEqual(outSet, customSet);
  assert.deepEqual([...outSet], ["safe"]);
  assert.equal(Object.getOwnPropertyDescriptor(outSet, Symbol.iterator), undefined);

  class CustomSet extends Set<unknown> {
    override [Symbol.iterator](): SetIterator<unknown> {
      setIterCalls++;
      return new Set<unknown>([secret])[Symbol.iterator]();
    }
  }
  const subSet = new CustomSet(["safe"]);
  const outSubSet = inMode("throw", () => withoutSecrets(subSet, "log"));
  assert.equal(setIterCalls, 0);
  assert.notEqual(outSubSet, subSet);
  assert.equal(Object.getPrototypeOf(outSubSet), Set.prototype);
  assert.deepEqual([...outSubSet], ["safe"]);
});

test("withoutSecrets preserves Error stack when an Error is copied alongside a getter", () => {
  const error = new Error("boom");
  const expectedStack = error.stack;
  assert.equal(typeof expectedStack, "string");
  const input = {
    error,
    get tag() {
      return "ok";
    },
  };
  const out = inMode("throw", () => withoutSecrets(input, "log"));
  assert.notEqual(out.error, error);
  assert.ok(out.error instanceof Error);
  assert.equal(out.error.message, "boom");
  assert.equal(out.error.stack, expectedStack);
  const stackDesc = Object.getOwnPropertyDescriptor(out.error, "stack");
  assert.equal(stackDesc?.enumerable, false);
  assert.equal(stackDesc?.get, undefined);
  assert.equal(stackDesc?.value, expectedStack);
});

test("withoutSecrets invokes a stateful Error name getter only once", () => {
  const error = new Error("boom");
  let nameReads = 0;
  Object.defineProperty(error, "name", {
    enumerable: true,
    configurable: true,
    get() {
      nameReads++;
      if (nameReads > 1) throw new Error("read twice");
      return "First";
    },
  });
  const out = inMode("throw", () => withoutSecrets(error, "log"));
  assert.equal(nameReads, 1);
  assert.notEqual(out, error);
  assert.equal(out.name, "First");
  assert.equal(out.message, "boom");
});

test("withoutSecrets does not coerce an object-valued Error name twice via stack", () => {
  const error = new Error("boom");
  let toStringCalls = 0;
  Object.defineProperty(error, "name", {
    enumerable: true,
    configurable: true,
    writable: true,
    value: {
      get toString() {
        toStringCalls++;
        if (toStringCalls > 1) throw new Error("coerced twice");
        return () => "Custom";
      },
    },
  });
  const out = inMode("throw", () => withoutSecrets(error, "log"));
  assert.equal(toStringCalls, 1);
  assert.notEqual(out, error);
});

test("two secrets are the same when their kind and text are", () => {
  assert.ok(sameSecret(asSecret("oauthToken", CANARY), asSecret("oauthToken", CANARY)));
  assert.ok(!sameSecret(asSecret("oauthToken", CANARY), asSecret("apiToken", CANARY)));
  assert.ok(!sameSecret(asSecret("oauthToken", CANARY), asSecret("oauthToken", `${CANARY}x`)));
  assert.ok(!sameSecret(null, asSecret("oauthToken", CANARY)));
});
