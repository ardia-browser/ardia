import assert from "node:assert/strict";
import test from "node:test";
import { createHostDocuments } from "./hostDocuments.ts";
import { createHostDocumentTransactions } from "./hostDocumentTransactions.ts";
import { createTypedRedirectsStore, TYPED_REDIRECTS_DOCUMENT } from "../../browser/src/state/omnibox/typedRedirectsStore.ts";
import { HOSTILE_VALUES } from "../../../scripts/security/hostile-inputs.mjs";
import { createCachedDocumentTransactions } from "../../browser/src/platform/documentTransactions.ts";

const GMAIL = "https://gmail.com/";
const INBOX = "https://mail.google.com/mail/u/0/#inbox";
const FB = "https://fb.com/";
const FACEBOOK = "https://www.facebook.com/";
let channels = 0;

function sharedDisk(initial) {
  const files = new Map(initial === undefined ? [] : [[TYPED_REDIRECTS_DOCUMENT, initial]]);
  const faults = { read: new Set(), write: new Set(), held: new Set(), waiting: [] };
  return { files, faults, text: () => files.get(TYPED_REDIRECTS_DOCUMENT) ?? null };
}

function openWindow(disk, channelName, windowId) {
  const failures = [];
  const host = {
    bootstrap: { windowId, profileId: "default", documents: Object.fromEntries(disk.files) },
    async invoke(method, { args: [name, contents] }) {
      if (method === "ArdiaShell.readDocument") {
        if (disk.faults.read.has(windowId)) throw Object.assign(new Error("The document could not be read"), { code: "ERR_DOCUMENT_READ" });
        return disk.files.get(name) ?? null;
      }
      if (method === "ArdiaShell.writeDocument") {
        if (disk.faults.write.has(windowId)) throw new Error("disk full");
        if (disk.faults.held.has(windowId)) await new Promise((resolve) => disk.faults.waiting.push(resolve));
        disk.files.set(name, contents);
        return null;
      }
      throw new Error(`Unexpected ${method}`);
    },
    onEvent: () => () => {},
  };
  const documents = createHostDocuments(host);
  const channel = new BroadcastChannel(channelName);
  const transactions = createHostDocumentTransactions({ locks: navigator.locks, channel, refresh: documents.refresh, read: documents.read, save: documents.write });
  const store = createTypedRedirectsStore({ read: documents.read, update: transactions.update, watch: transactions.watch }, () => failures.push(windowId));
  return { store, transactions, failures, rows: (engine = "") => store.forEngine(engine).map((row) => row.url), close: () => { store.reset(); channel.close(); } };
}

function twoWindows(initial = JSON.stringify({ version: 1, profiles: {} })) {
  const disk = sharedDisk(initial);
  const name = `typed-redirects-test-${++channels}`;
  const a = openWindow(disk, name, "window-a");
  const b = openWindow(disk, name, "window-b");
  const settled = async () => {
    for (let round = 0; round < 20; round++) {
      await new Promise(setImmediate);
      await Promise.all([a.transactions.flush(), b.transactions.flush()]);
    }
  };
  return { disk, a, b, settled, saved: (engine = "") => JSON.parse(disk.text()).profiles[engine]?.map((row) => row.url) ?? [] };
}

const visit = (url, targetUrl, at, title = "") => ({ url, targetUrl, title, favicon: null, at, visitId: `visit-${at}` });

async function withWindows(run, initial) {
  const windows = twoWindows(initial);
  try {
    windows.a.rows();
    windows.b.rows();
    await windows.settled();
    await run(windows);
  } finally {
    windows.a.close();
    windows.b.close();
  }
}

test("two windows that each learn an address from the same document both keep it, on disk and on screen (#5544)", () => withWindows(async ({ a, b, settled, saved }) => {
  assert.equal(a.store.recordVisit("", visit(GMAIL, INBOX, 100)), true);
  assert.equal(b.store.recordVisit("", visit(FB, FACEBOOK, 200)), true);
  await settled();
  assert.deepEqual(saved(), [FB, GMAIL]);
  assert.deepEqual(a.rows(), [FB, GMAIL]);
  assert.deepEqual(b.rows(), [FB, GMAIL]);
}));

test("the same address learned in two windows counts both visits", () => withWindows(async ({ a, b, settled, disk }) => {
  a.store.recordVisit("", visit(GMAIL, INBOX, 100));
  b.store.recordVisit("", visit(GMAIL, INBOX, 200));
  await settled();
  const [row] = JSON.parse(disk.text()).profiles[""];
  assert.deepEqual([row.visits, row.lastVisit], [2, 200]);
  assert.equal(a.store.forEngine("")[0].visits, 2);
  assert.equal(b.store.forEngine("")[0].visits, 2);
}));

test("a removal runs against the stored rows even when this window hasn't seen the row yet", () => withWindows(async ({ a, b, settled, saved }) => {
  b.store.recordVisit("", visit(GMAIL, INBOX, 100));
  assert.deepEqual(a.rows(), [], "the removing window has not heard of the row");
  a.store.remove("", [GMAIL]);
  await settled();
  assert.deepEqual(saved(), []);
  assert.deepEqual(a.rows(), []);
  assert.deepEqual(b.rows(), []);
  b.store.recordVisit("", visit(FB, FACEBOOK, 300));
  a.store.clear("", 0, 1_000);
  await settled();
  assert.deepEqual(saved(), []);
  b.store.recordVisit("Profile 1", visit(FB, FACEBOOK, 400));
  a.store.forget("Profile 1");
  await settled();
  assert.deepEqual(saved("Profile 1"), []);
  assert.deepEqual(b.rows("Profile 1"), []);
}));

test("a late title from another window never brings back a row a removal took out", () => withWindows(async ({ a, b, settled, saved, disk }) => {
  a.store.recordVisit("", visit(GMAIL, INBOX, 100));
  await settled();
  assert.deepEqual(b.rows(), [GMAIL]);
  a.store.remove("", [GMAIL]);
  assert.equal(b.store.updateLanding("", GMAIL, INBOX, { title: "Inbox - Gmail", favicon: null, visitAt: 100, visitId: "visit-100" }), true, "the stale window still shows the row");
  await settled();
  assert.deepEqual(saved(), []);
  assert.deepEqual(b.rows(), []);
  assert.ok(!disk.text().includes("Inbox - Gmail"));
}));

test("a title right after its visit lands in order, and a visit in another profile keeps both profiles", () => withWindows(async ({ a, b, settled, disk }) => {
  a.store.recordVisit("", visit(GMAIL, INBOX, 100));
  a.store.updateLanding("", GMAIL, INBOX, { title: "Inbox - Gmail", favicon: "https://ssl.gstatic.com/gmail.ico", visitAt: 100, visitId: "visit-100" });
  b.store.recordVisit("Profile 1", visit(FB, FACEBOOK, 200));
  await settled();
  const { profiles } = JSON.parse(disk.text());
  assert.deepEqual([profiles[""][0].title, profiles[""][0].favicon], ["Inbox - Gmail", "https://ssl.gstatic.com/gmail.ico"]);
  assert.deepEqual(profiles["Profile 1"].map((row) => row.url), [FB]);
  assert.deepEqual([a.rows("Profile 1"), b.rows("")], [[FB], [GMAIL]]);
}));

test("a window that can't read the stored document writes nothing and drops its unsaved row", () => withWindows(async ({ a, b, settled, saved, disk }) => {
  a.store.recordVisit("", visit(GMAIL, INBOX, 100));
  await settled();
  const before = disk.text();
  disk.faults.read.add("window-b");
  assert.equal(b.store.recordVisit("", visit(FB, FACEBOOK, 200)), true);
  await settled();
  assert.equal(disk.text(), before);
  assert.deepEqual(saved(), [GMAIL]);
  assert.deepEqual(b.rows(), [GMAIL]);
  assert.deepEqual(b.failures, ["window-b"]);
}));

test("a failed save leaves the stored bytes alone and is counted once, never retried", () => withWindows(async ({ a, b, settled, disk }) => {
  a.store.recordVisit("", visit(GMAIL, INBOX, 100));
  await settled();
  const before = disk.text();
  disk.faults.write.add("window-b");
  b.store.recordVisit("", visit(GMAIL, INBOX, 200));
  await settled();
  assert.equal(disk.text(), before);
  assert.equal(b.store.forEngine("")[0].visits, 1);
  assert.deepEqual(b.failures, ["window-b"]);
  disk.faults.write.clear();
  await settled();
  assert.equal(disk.text(), before);
}));

test("a newer document version written after both windows opened is never written over", () => withWindows(async ({ a, settled, disk }) => {
  const newer = JSON.stringify({ version: 2, profiles: { "": [{ url: GMAIL, targetUrl: INBOX }] } });
  disk.files.set(TYPED_REDIRECTS_DOCUMENT, newer);
  assert.equal(a.store.recordVisit("", visit(FB, FACEBOOK, 100)), true, "this window still holds the version it opened with");
  a.store.remove("", [GMAIL]);
  await settled();
  assert.equal(disk.text(), newer);
  assert.deepEqual(a.rows(), []);
  assert.equal(a.store.recordVisit("", visit(FB, FACEBOOK, 200)), false);
}));

test("a window whose bootstrap predates the stored rows shows them once it reads the store", async () => {
  const disk = sharedDisk(undefined);
  const late = openWindow(disk, `typed-redirects-test-${++channels}`, "window-late");
  try {
    disk.files.set(TYPED_REDIRECTS_DOCUMENT, JSON.stringify({ version: 1, profiles: { "": [{ url: FB, targetUrl: FACEBOOK, visits: 1, lastVisit: 2 }] } }));
    assert.deepEqual(late.rows(), [], "its bootstrap had no document");
    for (let round = 0; round < 20; round++) await new Promise(setImmediate);
    assert.deepEqual(late.rows(), [FB]);
  } finally {
    late.close();
  }
});

test("the document producer flush waits for its redirect saves to land", () => withWindows(async ({ a, disk, saved }) => {
  disk.faults.held.add("window-a");
  a.store.recordVisit("", visit(GMAIL, INBOX, 100));
  let flushed = false;
  const flush = a.transactions.flush().then(() => { flushed = true; });
  for (let round = 0; round < 10 && !disk.faults.waiting.length; round++) await new Promise(setImmediate);
  assert.equal(disk.faults.waiting.length, 1);
  assert.equal(flushed, false);
  disk.faults.held.clear();
  disk.faults.waiting.shift()();
  await flush;
  assert.deepEqual(saved(), [GMAIL]);
}));

test("a stale landing cannot overwrite a newer visit or a removed and relearned row", () => withWindows(async ({ a, b, settled, disk }) => {
  for (const [remove, at] of [[false, 200], [true, 200], [false, 100], [true, 100]]) {
    a.store.recordVisit("", visit(GMAIL, INBOX, 100));
    await settled();
    if (remove) a.store.remove("", [GMAIL]);
    a.store.recordVisit("", { ...visit(GMAIL, INBOX, at, "Newer inbox"), visitId: "new-visit" });
    assert.equal(b.store.updateLanding("", GMAIL, INBOX, { title: "Older inbox", favicon: null, visitAt: 100, visitId: "visit-100" }), true);
    await settled();
    assert.equal(JSON.parse(disk.text()).profiles[""][0].title, "Newer inbox");
    a.store.clear("");
    await settled();
  }
}));

function transactionFixture({ locks = navigator.locks, throwsOnPost = false } = {}) {
  const listeners = new Set();
  const reads = [];
  const writes = [];
  let contents = null;
  let releaseRead;
  let holdReads = false;
  const transactions = createHostDocumentTransactions({
    locks,
    channel: {
      addEventListener: (_type, listener) => listeners.add(listener),
      removeEventListener: (_type, listener) => listeners.delete(listener),
      postMessage: () => { if (throwsOnPost) throw new Error("channel closed"); },
    },
    refresh: async (name) => {
      reads.push(name);
      if (holdReads) await new Promise((resolve) => { releaseRead = resolve; });
      return contents !== null;
    },
    read: () => contents,
    save: async (name, next) => { writes.push([name, next]); contents = next; },
  });
  return { transactions, reads, writes, emit: (data) => { for (const listener of listeners) listener({ data }); }, hold: () => { holdReads = true; }, release: () => { holdReads = false; releaseRead?.(); } };
}

test("missing Web Locks refuses writes without reading or saving a stale document", async () => {
  const { transactions, reads, writes } = transactionFixture({ locks: null });
  await assert.rejects(transactions.update(TYPED_REDIRECTS_DOCUMENT, () => "changed"));
  assert.deepEqual([reads, writes], [[], []]);
});

test("a broadcast failure after a successful save still commits the saved result", async () => {
  const { transactions, writes } = transactionFixture({ throwsOnPost: true });
  assert.equal(await transactions.update(TYPED_REDIRECTS_DOCUMENT, () => "saved"), "saved");
  assert.deepEqual(writes, [[TYPED_REDIRECTS_DOCUMENT, "saved"]]);
});

test("quiesce rejects new writes and ignores peer reloads, flush drains owned writes, and resume refreshes watchers", async () => {
  const fixture = transactionFixture();
  const { transactions, reads, emit } = fixture;
  const adopted = [];
  const stop = transactions.watch(TYPED_REDIRECTS_DOCUMENT, (stored) => adopted.push(stored));
  await new Promise(setImmediate);
  fixture.hold();
  emit({ name: TYPED_REDIRECTS_DOCUMENT });
  await new Promise(setImmediate);
  assert.equal(await Promise.race([transactions.flush().then(() => "flushed"), new Promise((resolve) => setImmediate(() => resolve("blocked")))]), "flushed");
  transactions.quiesce("closing");
  const before = reads.length;
  emit({ name: TYPED_REDIRECTS_DOCUMENT });
  await assert.rejects(transactions.update(TYPED_REDIRECTS_DOCUMENT, () => "closed"));
  fixture.release();
  await new Promise(setImmediate);
  assert.equal(reads.length, before);
  assert.deepEqual(adopted, [null], "a reload started before quiesce cannot adopt after it");
  transactions.resume("unrelated");
  assert.equal(reads.length, before);
  transactions.resume("closing");
  await new Promise(setImmediate);
  assert.equal(reads.length, before + 1);
  assert.deepEqual(adopted, [null, null]);
  stop();
});

test("broadcast input can only refresh the watched document at the read sink", async () => {
  const { transactions, reads, emit } = transactionFixture();
  const stop = transactions.watch(TYPED_REDIRECTS_DOCUMENT, () => {});
  await new Promise(setImmediate);
  reads.length = 0;
  for (const { value } of HOSTILE_VALUES) {
    emit(value);
    emit({ name: value });
  }
  emit({ name: "other.json" });
  await new Promise(setImmediate);
  assert.deepEqual(reads, []);
  emit({ name: TYPED_REDIRECTS_DOCUMENT });
  await new Promise(setImmediate);
  assert.deepEqual(reads, [TYPED_REDIRECTS_DOCUMENT]);
  stop();
});

test("the Mac cached adapter stages consecutive visits and removals before asynchronous host writes", async () => {
  const disk = sharedDisk();
  const documents = createHostDocuments({
    bootstrap: { documents: {} },
    invoke: async (method, { args: [name, contents] }) => {
      assert.equal(method, "ArdiaShell.writeDocument", "cached transactions never perform a fresh native read");
      await new Promise(setImmediate);
      disk.files.set(name, contents);
    },
  });
  const update = createCachedDocumentTransactions({ read: documents.read, write: (name, contents) => { void documents.write(name, contents); }, saved: documents.saved });
  const store = createTypedRedirectsStore({ read: documents.read, update, watch: () => () => {} });
  store.recordVisit("", visit(GMAIL, INBOX, 100));
  store.recordVisit("", visit(FB, FACEBOOK, 200));
  store.remove("", [GMAIL]);
  await documents.saved(TYPED_REDIRECTS_DOCUMENT);
  assert.deepEqual(JSON.parse(disk.text()).profiles[""].map((row) => row.url), [FB]);
  store.reset();
});
