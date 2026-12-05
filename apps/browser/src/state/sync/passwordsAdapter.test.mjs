import assert from "node:assert/strict";
import { afterEach, test } from "node:test";

const stored = new Map();
const removed = [];
let onSave = null;

const loginKey = (origin, username) => `${origin}\n${username}`;
const recordKey = (origin, username) => `pws:${loginKey(origin, username)}`;

globalThis.acTestNativeModules = {
  ArdiaSync: {
    readPasswords: async () => [...stored.values()].map(({ origin, username, sealed, created }) => ({ origin, username, sealed, created })),
    savePassword: async (_profile, origin, username, sealed) => {
      if (onSave) await onSave(origin, username);
      stored.set(loginKey(origin, username), { origin, username, sealed, created: 1 });
      return true;
    },
  },
  ArdiaPasswords: {
    call: async (name, _profile, args) => {
      if (name === "remove") {
        const { origin, username } = JSON.parse(args);
        removed.push(loginKey(origin, username));
        stored.delete(loginKey(origin, username));
      }
      return JSON.stringify({ ok: true });
    },
    addListener: () => ({ remove() {} }),
  },
};

const { passwordsAdapter } = await import("./adapters.ts");

const PROFILE = "work";
const BANK = { origin: "https://bank.example", username: "ada" };
const MAIL = { origin: "https://mail.example", username: "grace" };

afterEach(() => {
  stored.clear();
  removed.length = 0;
  onSave = null;
});

function records(landed) {
  return { held: () => false, landed: (key) => landed.add(key), defer: () => {} };
}

test("a synced deletion keeps a login whose password was edited after the sync read", async () => {
  const gone = recordKey(BANK.origin, BANK.username);
  const added = recordKey(MAIL.origin, MAIL.username);
  stored.set(loginKey(BANK.origin, BANK.username), { ...BANK, sealed: "sealed-before-edit", created: 1 });
  onSave = () => {
    stored.set(loginKey(BANK.origin, BANK.username), { ...BANK, sealed: "sealed-after-edit", created: 2 });
  };
  const base = new Map([[gone, { o: BANK.origin, u: BANK.username, s: "sealed-before-edit" }]]);
  const visible = new Map([[added, { o: MAIL.origin, u: MAIL.username, s: "sealed-new-login" }]]);
  const landed = new Set();
  const adapter = passwordsAdapter(PROFILE)(true);
  await adapter.apply(visible, new Set([added, gone]), (key) => base.get(key), records(landed));
  assert.deepEqual(removed, []);
  assert.equal(stored.get(loginKey(BANK.origin, BANK.username))?.sealed, "sealed-after-edit");
  assert.equal(landed.has(gone), false);
});

test("a synced deletion still removes a login unchanged since the sync read", async () => {
  const gone = recordKey(BANK.origin, BANK.username);
  stored.set(loginKey(BANK.origin, BANK.username), { ...BANK, sealed: "sealed-before-edit", created: 1 });
  const base = new Map([[gone, { o: BANK.origin, u: BANK.username, s: "sealed-before-edit" }]]);
  const landed = new Set();
  const adapter = passwordsAdapter(PROFILE)(true);
  await adapter.apply(new Map(), new Set([gone]), (key) => base.get(key), records(landed));
  assert.deepEqual(removed, [loginKey(BANK.origin, BANK.username)]);
  assert.equal(stored.has(loginKey(BANK.origin, BANK.username)), false);
  assert.equal(landed.has(gone), true);
});
