import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const SCRIPT = read("../assets/webkit/live_connections.js");
const WORLD = read("../assets/webkit/world.js");

function relay() {
  const from = WORLD.indexOf("  let connected = false;\n");
  const end = 'connected && post("liveConnection", { open: true }));\n';
  const to = WORLD.indexOf(end, from);
  assert.ok(from > 0 && to > from, "world.js relays live connections in one block");
  return WORLD.slice(from, to + end.length);
}

function page() {
  class WebSocket extends EventTarget {
    static OPEN = 1;
    constructor(url) {
      super();
      if (!url) throw new SyntaxError("no address");
      this.url = url;
    }
  }
  class WebTransport {
    #closed = Promise.withResolvers();
    get closed() {
      return this.#closed.promise;
    }
    end(problem) {
      if (problem) this.#closed.reject(problem);
      else this.#closed.resolve();
      return this.#closed.promise.catch(() => {});
    }
  }
  class RTCPeerConnection extends EventTarget {
    #state = "new";
    get connectionState() {
      return this.#state;
    }
    move(state) {
      this.#state = state;
      this.dispatchEvent(new Event("connectionstatechange"));
    }
    close() {
      this.#state = "closed";
      return undefined;
    }
  }
  const document = new EventTarget();
  const posted = [];
  const listeners = {};
  const context = vm.createContext({ document, EventTarget, Event, CustomEvent, WebSocket, WebTransport, RTCPeerConnection });
  context.window = context;
  vm.runInNewContext(`(() => {${relay()}})()`, {
    document,
    addEventListener: (type, run) => (listeners[type] = run),
    post: (kind, data) => posted.push([kind, data.open]),
  });
  vm.runInContext(SCRIPT, context);
  const take = () => posted.splice(0).map(([kind, open]) => (assert.equal(kind, "liveConnection"), open));
  const lifecycle = (type, persisted) => listeners[type]({ isTrusted: true, persisted });
  return { context, native: { WebSocket, WebTransport, RTCPeerConnection }, take, document, lifecycle };
}

test("a page reports a socket from the moment it connects until it closes or fails", () => {
  const { context, take } = page();
  const [first, second] = [new context.WebSocket("wss://a.test"), new context.WebSocket("wss://b.test")];
  assert.deepEqual(take(), [true]);
  first.dispatchEvent(new Event("close"));
  assert.deepEqual(take(), [], "one connection is still open");
  second.dispatchEvent(new Event("close"));
  second.dispatchEvent(new Event("close"));
  assert.deepEqual(take(), [false]);
  assert.throws(() => new context.WebSocket(), /no address/);
  assert.deepEqual(take(), []);
});

test("a peer counts only while it is connected, and its own close ends it without an event", () => {
  const { context, take } = page();
  const peer = new context.RTCPeerConnection();
  assert.deepEqual(take(), [], "a peer made only to read its settings holds nothing");
  for (const [state, expected] of [["connecting", [true]], ["connected", []], ["disconnected", []], ["failed", [false]], ["connected", [true]]]) {
    peer.move(state);
    assert.deepEqual(take(), expected, state);
  }
  assert.equal(peer.close(), undefined);
  assert.deepEqual(take(), [false]);
});

test("a transport ends when it closes cleanly or breaks", async () => {
  const { context, take } = page();
  for (const problem of [null, new Error("lost")]) {
    const transport = new context.WebTransport();
    assert.deepEqual(take(), [true]);
    await transport.end(problem);
    await new Promise(setImmediate);
    assert.deepEqual(take(), [false]);
  }
});

test("pages see the same classes, statics, subclasses and prototypes as without the script", () => {
  const { context, native } = page();
  for (const name of Object.keys(native)) {
    assert.equal(context[name].name, name);
    assert.equal(context[name].prototype, native[name].prototype);
    assert.equal(context[name].prototype.constructor, context[name]);
    assert.match(Function.prototype.toString.call(context[name]), /native code/);
  }
  assert.equal(context.WebSocket.OPEN, 1);
  class Mine extends context.WebSocket {}
  const mine = new Mine("wss://a.test");
  assert.ok(mine instanceof Mine && mine instanceof context.WebSocket);
  assert.equal(mine.url, "wss://a.test");
  assert.equal(Object.getPrototypeOf(new context.WebSocket("wss://a.test")), native.WebSocket.prototype);
});

test("leaving a page ends its hold, coming back restores it, and odd details are ignored", () => {
  const { context, take, document, lifecycle } = page();
  const socket = new context.WebSocket("wss://a.test");
  assert.deepEqual(take(), [true]);
  lifecycle("pagehide", true);
  assert.deepEqual(take(), [false]);
  lifecycle("pageshow", true);
  assert.deepEqual(take(), [true]);
  for (const detail of [1, null, "x".repeat(99), "open"]) document.dispatchEvent(new CustomEvent("ardia:live-connection", { detail }));
  assert.deepEqual(take(), []);
  socket.dispatchEvent(new Event("close"));
  assert.deepEqual(take(), [false]);
  lifecycle("pagehide", true);
  lifecycle("pageshow", true);
  assert.deepEqual(take(), []);
});
