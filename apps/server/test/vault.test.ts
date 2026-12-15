import { describe, expect, test } from "bun:test";
import { generateKeyPairSync } from "node:crypto";
import { Controller, VERIFY_EMAIL } from "../../../extras/plugins/cloud-vault/src/controller.ts";
import type { Login } from "../../../extras/plugins/cloud-vault/src/items.ts";
import {
  backend,
  clock as pluginClock,
  fromFetch,
  memoryClipboard,
  memorySecrets,
  memoryStorage,
} from "../../../extras/plugins/cloud-vault/test/helpers.ts";
import { SECRETS, SERVICES } from "../../../infra/shared.ts";
import { deploy as deployServer } from "../../../infra/server/hexclave.deploy.ts";
import { createServerApp, type VaultAppOptions } from "../src/app.ts";
import { createAuth } from "../src/auth/index.ts";
import { loadConfig, type ServerConfig } from "../src/config.ts";
import { createPgliteDatabase, type DatabaseHandle } from "../src/db/client.ts";
import { runMigrations } from "../src/db/migrate.ts";
import { PostgresVaultRepository } from "../src/vault/postgres.ts";
import { UNVERIFIED_RECLAIM_MS, type VerificationMessage, type VerificationSender } from "../src/vault/kdf.ts";
import { webhookSender } from "../src/vault/mail.ts";
import { MAX_RESPONSE_BYTES, overQuota } from "../src/vault/repository.ts";
import { BodyBudget, RateLimiter, bounded, clientIp, forwardedHeaders } from "../src/vault/security.ts";

const BASE = "http://localhost:3000";
const KDF = JSON.stringify({ algorithm: "pbkdf2-sha256", iterations: 600000, salt: "AAAAAAAAAAAAAAAAAAAAAA" });
const MASTER = "a long and unguessable master password";

function password(seed: string): string {
  return Buffer.from(seed.padEnd(32, "#").slice(0, 32)).toString("base64url");
}

function envelope(fill = 7, bytes = 64): string {
  const raw = Buffer.alloc(bytes, fill);
  raw[0] = 1;
  return raw.toString("base64url");
}

function itemId(n: number): string {
  return `item-${String(n).padStart(16, "0")}`;
}

type Harness = {
  dbHandle: DatabaseHandle;
  repo: PostgresVaultRepository;
  config: ServerConfig;
  clock: { now: number };
  fetch: (request: Request) => Promise<Response>;
  close: () => Promise<void>;
};

async function createVaultHarness(options: {
  publicUrl?: string;
  trustedOrigins?: string[];
  clientIpHeader?: string | null;
  requireEmailVerification?: boolean;
  sendVerificationEmail?: VerificationSender;
  vaultOptions?: Omit<VaultAppOptions, "now">;
} = {}): Promise<Harness> {
  const dbHandle = await createPgliteDatabase();
  await runMigrations(dbHandle.sql);
  const nowClock = { now: Date.parse("2026-12-07T12:00:00Z") };
  const baseConfig = loadConfig({
    PUBLIC_URL: options.publicUrl ?? BASE,
    TRUSTED_ORIGINS: (options.trustedOrigins ?? ["https://allowed.example"]).join(","),
    VAULT_CLIENT_IP_HEADER: options.clientIpHeader ?? undefined,
  });
  const config: ServerConfig = {
    ...baseConfig,
    vaultRequireEmailVerification: options.requireEmailVerification ?? false,
  };
  const auth = createAuth(dbHandle.db, config, {
    sendVerificationEmail: options.sendVerificationEmail,
  });
  const repo = new PostgresVaultRepository(dbHandle.sql);
  const app = createServerApp({
    db: dbHandle.db,
    sql: dbHandle.sql,
    vaultRepo: repo,
    vaultOptions: { ...options.vaultOptions, now: () => nowClock.now },
    auth,
    config,
  });
  return {
    dbHandle,
    repo,
    config,
    clock: nowClock,
    fetch: (request: Request) => app.handle(request),
    close: () => dbHandle.close(),
  };
}

async function call(
  h: Harness,
  method: string,
  path: string,
  body?: unknown,
  token?: string,
  headers: Record<string, string> = {},
  ip?: string,
) {
  const init: RequestInit = { method, headers: { ...headers } };
  if (body !== undefined) {
    (init.headers as Record<string, string>)["content-type"] = "application/json";
    init.body = typeof body === "string" ? body : JSON.stringify(body);
  }
  if (token) (init.headers as Record<string, string>).authorization = `Bearer ${token}`;
  const req = Object.assign(new Request(`${h.config.publicUrl}${path}`, init), { ip });
  const response = await h.fetch(req);
  const text = await response.text();
  let parsed: any = null;
  try {
    parsed = text ? JSON.parse(text) : null;
  } catch {
    parsed = text;
  }
  return { status: response.status, body: parsed, headers: response.headers };
}

async function signUpVault(h: Harness, email: string): Promise<{ token: string; userId: string }> {
  const answer = await call(h, "POST", "/api/auth/sign-up/email", {
    email,
    password: password(email),
    name: email,
    kdf: KDF,
  });
  if (answer.status !== 200) {
    throw new Error(`sign up failed: ${answer.status} ${JSON.stringify(answer.body)}`);
  }
  return {
    token: answer.headers.get("set-auth-token") ?? answer.body.token,
    userId: answer.body.user.id,
  };
}

function makeDevice(h: Harness, disk = { secrets: memorySecrets(), storage: memoryStorage() }) {
  const time = pluginClock();
  const controller = new Controller({
    http: fromFetch(h.fetch),
    backend,
    secrets: disk.secrets,
    storage: disk.storage,
    clipboard: memoryClipboard(),
    activeUrl: () => "https://github.com/login",
    now: time.now,
  });
  return { controller, time, disk };
}

async function connectDevice(h: Harness, create: boolean) {
  const made = makeDevice(h);
  await made.controller.start();
  await made.controller.configure(BASE);
  await (create ? made.controller.signUp("e2e@example.com", MASTER) : made.controller.signIn("e2e@example.com", MASTER));
  expect(made.controller.error).toBeNull();
  expect(made.controller.phase).toBe("unlocked");
  return made;
}

describe("unified server Cloud Vault schema and constraints", () => {
  test("vault tables enforce check constraints, cascades, audit bounds, and write-once kdf", async () => {
    const h = await createVaultHarness();
    const sql = h.dbHandle.sql;
    try {
      await sql.query(`INSERT INTO "user" (id, name, email, kdf) VALUES ($1, $1, $2, $3)`, ["u1", "u1@example.com", KDF]);
      await sql.query(`INSERT INTO "user" (id, name, email) VALUES ($1, $1, $2)`, ["u2", "u2@example.com"]);

      await sql.query(
        "INSERT INTO vault_items (user_id, item_id, kind, version, revision, deleted, data) VALUES ('u1', $1, 'login', 1, 1, false, $2)",
        [itemId(1), envelope()],
      );
      await expect(
        sql.query(
          "INSERT INTO vault_items (user_id, item_id, kind, version, revision, deleted, data) VALUES ('u1', $1, 'wallet', 1, 2, false, $2)",
          [itemId(2), envelope()],
        ),
      ).rejects.toThrow(/check/i);
      await expect(
        sql.query(
          "INSERT INTO vault_items (user_id, item_id, kind, version, revision, deleted, data) VALUES ('u1', 'short', 'login', 1, 3, false, $1)",
          [envelope()],
        ),
      ).rejects.toThrow(/check/i);
      await expect(
        sql.query(
          "INSERT INTO vault_items (user_id, item_id, kind, version, revision, deleted, data) VALUES ('u1', $1, 'login', 1, 4, true, NULL)",
          [itemId(4)],
        ),
      ).rejects.toThrow(/null|check/i);
      await expect(
        sql.query(
          "INSERT INTO vault_items (user_id, item_id, kind, version, revision, deleted, data) VALUES ('u1', $1, 'login', 1, 5, false, $2)",
          [itemId(5), "A".repeat(98305)],
        ),
      ).rejects.toThrow(/check/i);
      await expect(
        sql.query(
          "INSERT INTO vault_items (user_id, item_id, kind, version, revision, deleted, data) VALUES ('u1', $1, 'login', 1, 1, false, $2)",
          [itemId(6), envelope()],
        ),
      ).rejects.toThrow(/unique|duplicate/i);
      await expect(
        sql.query("INSERT INTO vault_keys (user_id, key_version, wrapped_key) VALUES ('u1', 0, $1)", [envelope(1, 60)]),
      ).rejects.toThrow(/check/i);
      await expect(
        sql.query("INSERT INTO vault_audit_events (user_id, event) VALUES ('u1', 'password.seen')"),
      ).rejects.toThrow(/check/i);
      await expect(
        sql.query("INSERT INTO vault_audit_events (user_id, event, item_count) VALUES ('u1', 'items.synced', -1)"),
      ).rejects.toThrow(/check/i);

      await expect(
        sql.query(
          `UPDATE "user" SET kdf = '{"algorithm":"pbkdf2-sha256","iterations":600000,"salt":"BBBBBBBBBBBBBBBBBBBBBB"}' WHERE id = 'u1'`,
        ),
      ).rejects.toThrow(/kdf can't change/);
      await sql.query(`UPDATE "user" SET email_verified = true WHERE id = 'u1'`);
      await sql.query(`UPDATE "user" SET kdf = $1 WHERE id = 'u2'`, [KDF]);
      await expect(
        sql.query(
          `UPDATE "user" SET kdf = '{"algorithm":"pbkdf2-sha256","iterations":600000,"salt":"CCCCCCCCCCCCCCCCCCCCCC"}' WHERE id = 'u2'`,
        ),
      ).rejects.toThrow(/kdf can't change/);

      for (const owner of ["u1", "u2"]) {
        await sql.query("INSERT INTO vault_keys (user_id, key_version, wrapped_key) VALUES ($1, 1, $2)", [owner, envelope(1, 60)]);
        await sql.query("INSERT INTO vault_cursors (user_id, revision) VALUES ($1, 1)", [owner]);
        await sql.query("INSERT INTO vault_audit_events (user_id, event, item_count) VALUES ($1, 'items.synced', 1)", [owner]);
      }
      await sql.query(`DELETE FROM "user" WHERE id = 'u1'`);
      for (const table of ["vault_keys", "vault_cursors", "vault_items", "vault_audit_events"]) {
        const rows = await sql.query<{ user_id: string }>(`SELECT user_id FROM ${table}`);
        expect(rows.rows.every((row) => row.user_id === "u2")).toBe(true);
      }
    } finally {
      await h.close();
    }
  });
});

describe("unified server Cloud Vault API, isolation, hardening, and verification", () => {
  test("prelogin decoy KDF, write-once key, user isolation, sync conflicts, devices, and anonymous block", async () => {
    const h = await createVaultHarness();
    try {
      const health = await call(h, "GET", "/healthz");
      expect(health.status).toBe(200);
      expect(health.body.ok).toBe(true);

      const unknown1 = await call(h, "POST", "/api/v1/prelogin", { email: "nobody@example.com" });
      const unknown2 = await call(h, "POST", "/api/v1/prelogin", { email: "nobody@example.com" });
      expect(unknown1.status).toBe(200);
      expect(unknown1.body.kdf).toEqual(unknown2.body.kdf);
      expect(unknown1.headers.get("cache-control")).toBe("no-store");
      expect(unknown1.headers.get("referrer-policy")).toBe("no-referrer");
      expect(unknown1.headers.get("content-security-policy")).toBe("default-src 'none'; frame-ancestors 'none'");

      const badKdf = await call(h, "POST", "/api/auth/sign-up/email", {
        email: "badkdf@example.com",
        password: password("badkdf"),
        name: "badkdf",
        kdf: JSON.stringify({ algorithm: "pbkdf2-sha256", iterations: 100, salt: "AAAAAAAAAAAAAAAAAAAAAA" }),
      });
      expect(badKdf.status).toBe(400);

      const anonRes = await call(h, "POST", "/api/auth/sign-in/anonymous", {});
      expect(anonRes.status).toBe(200);
      const anonToken = anonRes.headers.get("set-auth-token") ?? anonRes.body.token;
      const anonVault = await call(h, "GET", "/api/v1/vault/session", undefined, anonToken);
      expect(anonVault.status).toBe(401);

      const alice = await signUpVault(h, "alice@example.com");
      const bob = await signUpVault(h, "bob@example.com");

      const alicePrelogin = await call(h, "POST", "/api/v1/prelogin", { email: "Alice@Example.com" });
      expect(alicePrelogin.body.kdf).toEqual(JSON.parse(KDF));

      const noKey = await call(h, "GET", "/api/v1/vault/key", undefined, alice.token);
      expect(noKey.status).toBe(404);

      const wrapped = envelope(3, 64);
      const createdKey = await call(h, "PUT", "/api/v1/vault/key", { expectedKeyVersion: 0, wrappedKey: wrapped }, alice.token);
      expect(createdKey.status).toBe(200);
      expect(createdKey.body.keyVersion).toBe(1);

      const duplicateKey = await call(h, "PUT", "/api/v1/vault/key", { expectedKeyVersion: 0, wrappedKey: envelope(4, 64) }, alice.token);
      expect(duplicateKey.status).toBe(409);
      expect(duplicateKey.body.current.wrappedKey).toBe(wrapped);

      const putItem = await call(
        h,
        "PUT",
        `/api/v1/vault/items/${itemId(1)}`,
        { kind: "login", expectedVersion: 0, data: envelope(9, 80) },
        alice.token,
      );
      expect(putItem.status).toBe(200);
      expect(putItem.body.item.version).toBe(1);

      const bobItems = await call(h, "GET", "/api/v1/vault/items?since=0", undefined, bob.token);
      expect(bobItems.status).toBe(200);
      expect(bobItems.body.items).toEqual([]);

      const conflict = await call(
        h,
        "PUT",
        `/api/v1/vault/items/${itemId(1)}`,
        { kind: "login", expectedVersion: 0, data: envelope(10, 80) },
        alice.token,
      );
      expect(conflict.status).toBe(409);
      expect(conflict.body.conflicts.length).toBe(1);

      const deleted = await call(
        h,
        "DELETE",
        `/api/v1/vault/items/${itemId(1)}`,
        { version: 1, data: envelope(11, 80) },
        alice.token,
      );
      expect(deleted.status).toBe(200);
      expect(deleted.body.item.deleted).toBe(true);

      const secondSignIn = await call(h, "POST", "/api/auth/sign-in/email", {
        email: "alice@example.com",
        password: password("alice@example.com"),
      });
      expect(secondSignIn.status).toBe(200);
      const token2 = secondSignIn.headers.get("set-auth-token") ?? secondSignIn.body.token;
      const devices = await call(h, "GET", "/api/v1/vault/devices", undefined, alice.token);
      expect(devices.status).toBe(200);
      expect(devices.body.devices.length).toBe(2);
      const other = devices.body.devices.find((d: { current: boolean }) => !d.current);
      const revoked = await call(h, "DELETE", `/api/v1/vault/devices/${other.id}`, undefined, alice.token);
      expect(revoked.status).toBe(200);
      expect(revoked.body.revoked).toBe(true);
      const revokedSession = await call(h, "GET", "/api/v1/vault/session", undefined, token2);
      expect(revokedSession.status).toBe(401);
    } finally {
      await h.close();
    }
  });

  test("email verification gates vault routes and expired unverified placeholders reclaim safely", async () => {
    const sent: VerificationMessage[] = [];
    const h = await createVaultHarness({
      requireEmailVerification: true,
      sendVerificationEmail: async (message) => void sent.push(message),
    });
    try {
      const squatter = await signUpVault(h, "owner@example.com");
      expect(sent.length).toBe(1);
      const refused = await call(
        h,
        "PUT",
        "/api/v1/vault/key",
        { expectedKeyVersion: 0, wrappedKey: envelope() },
        squatter.token,
      );
      expect(refused.status).toBe(403);
      expect(refused.body.error).toMatch(/verify your email/);

      const early = await call(h, "POST", "/api/auth/sign-up/email", {
        email: "Owner@Example.com",
        password: password("real owner"),
        name: "owner",
        kdf: KDF,
      });
      expect(early.status).not.toBe(200);

      h.clock.now = Date.now() + UNVERIFIED_RECLAIM_MS + 60_000;
      const reclaimed = await call(h, "POST", "/api/auth/sign-up/email", {
        email: "Owner@Example.com",
        password: password("real owner"),
        name: "owner",
        kdf: KDF,
      });
      expect(reclaimed.status).toBe(200);
      const ownerToken = reclaimed.headers.get("set-auth-token") ?? reclaimed.body.token;
      expect(reclaimed.body.user.id).not.toBe(squatter.userId);
      expect((await call(h, "GET", "/api/v1/vault/session", undefined, squatter.token)).status).toBe(401);

      const staleLink = new URL(sent[0].url);
      await call(h, "GET", staleLink.pathname + staleLink.search);
      expect(
        (await call(h, "PUT", "/api/v1/vault/key", { expectedKeyVersion: 0, wrappedKey: envelope() }, ownerToken)).status,
      ).toBe(403);

      const freshLink = new URL(sent[1].url);
      await call(h, "GET", freshLink.pathname + freshLink.search);
      const accepted = await call(
        h,
        "PUT",
        "/api/v1/vault/key",
        { expectedKeyVersion: 0, wrappedKey: envelope() },
        ownerToken,
      );
      expect(accepted.status).toBe(200);
      expect(accepted.body.keyVersion).toBe(1);

      for (let i = 0; i < 3; i++) {
        await call(h, "POST", "/api/auth/send-verification-email", { email: "owner@example.com" }, undefined, {}, "198.51.100.7");
      }
      const limitedResend = await call(
        h,
        "POST",
        "/api/auth/send-verification-email",
        { email: "owner@example.com" },
        undefined,
        {},
        "198.51.100.7",
      );
      expect(limitedResend.status).toBe(429);
    } finally {
      await h.close();
    }
  });

  test("clientIp, forwardedHeaders, RateLimiter cap, BodyBudget, quota, and webhookSender", async () => {
    const req = Object.assign(
      new Request("https://ardia.dev/api/v1/prelogin", {
        headers: { "fly-client-ip": "203.0.113.10", "x-forwarded-for": "1.2.3.4, 5.6.7.8" },
      }),
      { ip: "127.0.0.1" },
    );
    expect(clientIp(req, "fly-client-ip")).toBe("203.0.113.10");
    expect(clientIp(req, null)).toBe("127.0.0.1");
    const sanitized = forwardedHeaders(req.headers, "203.0.113.10");
    expect(sanitized.get("x-forwarded-for")).toBe("203.0.113.10");

    const limiter = new RateLimiter(2, 60_000, () => 1000, 2);
    expect(limiter.take("a").ok).toBe(true);
    expect(limiter.take("b").ok).toBe(true);
    expect(limiter.take("c").ok).toBe(true);
    expect(limiter.hits.size).toBeLessThanOrEqual(2);

    const budget = new BodyBudget({ maxBytes: 16, maxClientBytes: 16, maxActive: 1, maxPerClient: 1 });
    const tooBig = await bounded(
      new Request("http://localhost/test", { method: "POST", body: "x".repeat(32) }),
      undefined,
      { max: 16, budget, client: "198.51.100.1" },
    );
    expect(tooBig.ok).toBe(false);
    if (!tooBig.ok) expect(tooBig.status).toBe(413);

    expect(
      overQuota(
        { live: 2000, bytes: 1000 },
        [{ id: itemId(99), kind: "note", expectedVersion: 0, data: envelope(), deleted: false }],
        new Map(),
      ),
    ).toBe(true);

    const seen: { url: string; init: RequestInit }[] = [];
    let status = 202;
    const send = webhookSender("https://mail.example/send", "t".repeat(32), async (input, init = {}) => {
      seen.push({ url: String(input), init });
      return new Response(null, { status });
    });
    await send({ email: "me@example.com", url: "https://ardia.dev/api/auth/verify-email?token=abc" });
    expect(seen[0].url).toBe("https://mail.example/send");
    expect((seen[0].init.headers as Record<string, string>).authorization).toBe(`Bearer ${"t".repeat(32)}`);
    status = 500;
    await expect(send({ email: "me@example.com", url: "https://ardia.dev/x" })).rejects.toThrow(/mail relay answered 500/);
  });

  test("CORS exposes set-auth-token for trusted origins on vault routes and enforces HSTS on https", async () => {
    const h = await createVaultHarness({
      publicUrl: "https://ardia.dev",
      trustedOrigins: ["https://allowed.example"],
      vaultOptions: { perIpPerMinute: 2 },
    });
    try {
      const ok = await call(
        h,
        "POST",
        "/api/v1/prelogin",
        { email: "a@example.com" },
        undefined,
        { origin: "https://allowed.example" },
        "198.51.100.2",
      );
      expect(ok.status).toBe(200);
      expect(ok.headers.get("access-control-allow-origin")).toBe("https://allowed.example");
      expect(ok.headers.get("access-control-expose-headers")).toBe("set-auth-token");
      expect(ok.headers.get("strict-transport-security")).toContain("max-age=63072000");

      await call(h, "POST", "/api/v1/prelogin", { email: "b@example.com" }, undefined, {}, "198.51.100.2");
      const limited = await call(h, "POST", "/api/v1/prelogin", { email: "c@example.com" }, undefined, {}, "198.51.100.2");
      expect(limited.status).toBe(429);
    } finally {
      await h.close();
    }
  });
});

describe("Cloud Vault plugin end-to-end against unified server and PGlite", () => {
  test("syncs two devices without storing plaintext secrets and paginates large vaults within byte budget", async () => {
    const h = await createVaultHarness();
    try {
      const a = await connectDevice(h, true);
      const github = await a.controller.save("login", {
        title: "GitHub",
        username: "octo",
        password: "gh-very-secret",
        urls: ["https://github.com"],
        totp: "JBSWY3DPEHPK3PXP",
      });
      const card = await a.controller.save("card", {
        title: "Travel card",
        number: "4111111111111111",
        expiry: "12/29",
        code: "987",
      });
      expect(github).toBeTruthy();
      expect(card).toBeTruthy();

      const b = await connectDevice(h, false);
      expect(b.controller.list("").map((s) => s.title)).toEqual(["GitHub", "Travel card"]);
      const fill = await b.controller.broker.fill(
        { url: "https://github.com/login", frameId: 0, tabActive: true, document: "doc-0123456789abcdef" },
        github!.id,
      );
      expect(fill.ok).toBe(true);
      if (fill.ok) {
        expect(fill.password).toBe("gh-very-secret");
        expect(fill.totp).toMatch(/^\d{6}$/);
      }

      b.time.advance(5_000);
      await b.controller.save("login", { ...(b.controller.item(github!.id)!.data as Login), password: "rotated-from-b" }, github!.id);
      await b.controller.remove(card!.id);
      await a.controller.sync();
      expect((a.controller.item(github!.id)!.data as Login).password).toBe("rotated-from-b");
      expect(a.controller.item(card!.id)).toBeNull();

      const rows = await h.dbHandle.sql.query<{ data: string; deleted: boolean }>("SELECT data, deleted FROM vault_items");
      const keys = await h.dbHandle.sql.query<{ wrapped_key: string }>("SELECT wrapped_key FROM vault_keys");
      const accounts = await h.dbHandle.sql.query<{ password: string }>(`SELECT password FROM "account"`);
      const users = await h.dbHandle.sql.query<{ kdf: string }>(`SELECT kdf FROM "user"`);
      const stored = JSON.stringify([rows.rows, keys.rows, accounts.rows, users.rows]);
      for (const secret of ["gh-very-secret", "rotated-from-b", "4111111111111111", "GitHub", "octo", "JBSWY3DPEHPK3PXP", MASTER]) {
        expect(stored.includes(secret)).toBe(false);
      }

      const intruder = makeDevice(h);
      await intruder.controller.start();
      await intruder.controller.configure(BASE);
      await intruder.controller.signIn("e2e@example.com", "not the master password at all");
      expect(intruder.controller.phase).toBe("signedOut");
      expect(intruder.controller.error ?? "").toMatch(/email or master password is wrong/);

      const vault = a.controller.vault!;
      const bigBody = "x".repeat(32 * 1024);
      const saved = new Set<string>([github!.id]);
      for (let n = 0; n < 60; n++) {
        saved.add((await vault.save("note", { title: `Note ${n}`, body: bigBody })).id);
      }
      await a.controller.sync();
      expect(a.controller.error).toBeNull();

      const pages: { bytes: number; ids: string[] }[] = [];
      const recording: Harness = {
        ...h,
        fetch: async (request) => {
          const response = await h.fetch(request);
          if (new URL(request.url).pathname !== "/api/v1/vault/items") return response;
          const text = await response.clone().text();
          pages.push({
            bytes: Buffer.byteLength(text),
            ids: (JSON.parse(text).items as { id: string; deleted: boolean }[])
              .filter((item) => !item.deleted)
              .map((item) => item.id),
          });
          return response;
        },
      };
      const c = await connectDevice(recording, false);
      expect(pages.length).toBeGreaterThanOrEqual(2);
      for (const page of pages) expect(page.bytes).toBeLessThan(MAX_RESPONSE_BYTES);
      expect(new Set(c.controller.list("").map((s) => s.id))).toEqual(saved);
    } finally {
      await h.close();
    }
  });

  test("with email verification on, plugin holds no vault key until verified and second device shares it", async () => {
    const sent: VerificationMessage[] = [];
    const h = await createVaultHarness({
      requireEmailVerification: true,
      sendVerificationEmail: async (message) => void sent.push(message),
    });
    try {
      const a = makeDevice(h);
      await a.controller.start();
      await a.controller.configure(BASE);
      await a.controller.signUp("e2e@example.com", MASTER);
      expect(a.controller.error).toBe(VERIFY_EMAIL);
      expect(a.controller.phase).toBe("signedOut");
      expect((await h.dbHandle.sql.query("SELECT 1 FROM vault_keys")).rows.length).toBe(0);

      const restarted = makeDevice(h, a.disk);
      await restarted.controller.start();
      expect(restarted.controller.phase).toBe("signedOut");
      const link = new URL(sent[0].url);
      await h.fetch(new Request(`${BASE}${link.pathname}${link.search}`));
      await restarted.controller.configure(BASE);
      await restarted.controller.signIn("e2e@example.com", MASTER);
      expect(restarted.controller.error).toBeNull();
      expect(restarted.controller.phase).toBe("unlocked");

      const stored = await h.dbHandle.sql.query<{ wrapped_key: string }>("SELECT wrapped_key FROM vault_keys");
      expect(stored.rows.length).toBe(1);
      expect(restarted.controller.vault?.state.key?.wrappedKey).toBe(stored.rows[0].wrapped_key);

      const saved = await restarted.controller.save("login", {
        title: "Bank",
        username: "me",
        password: "verified-secret",
        urls: ["https://bank.example"],
      });
      expect(saved).toBeTruthy();

      const b = await connectDevice(h, false);
      expect(b.controller.vault?.state.key?.wrappedKey).toBe(stored.rows[0].wrapped_key);
      expect((b.controller.item(saved!.id)!.data as Login).password).toBe("verified-secret");
    } finally {
      await h.close();
    }
  });
});

describe("unified server Hexclave deploy config for Cloud Vault", () => {
  function generatePemPair() {
    const { publicKey, privateKey } = generateKeyPairSync("ed25519");
    return {
      privateKey: privateKey.export({ type: "pkcs8", format: "pem" }).toString(),
      publicKey: publicKey.export({ type: "spki", format: "pem" }).toString(),
    };
  }

  test("infra/server/hexclave.deploy.ts requires vault verification and passes loadConfig", () => {
    const official = generatePemPair();
    const community = generatePemPair();
    const sample: Record<string, string | undefined> = {
      [SECRETS.serverPostgresPassword]: "p".repeat(32),
      [SECRETS.betterAuthSecret]: "b".repeat(64),
      [SECRETS.internalAuthSecret]: "i".repeat(64),
      [SECRETS.ownerEmails]: "owner@ardia.dev",
      [SECRETS.googleClientId]: "gid",
      [SECRETS.googleClientSecret]: "gsec",
      [SECRETS.githubClientId]: "ghid",
      [SECRETS.githubClientSecret]: "ghsec",
      [SECRETS.dashboardGithubToken]: "ghtok",
      [SECRETS.marketplaceOfficialPrivateKey]: official.privateKey,
      [SECRETS.marketplaceOfficialPublicKey]: official.publicKey,
      [SECRETS.marketplaceCommunityPrivateKey]: community.privateKey,
      [SECRETS.marketplaceCommunityPublicKey]: community.publicKey,
      [SECRETS.marketplaceGithubWebhookSecret]: "w".repeat(32),
      [SECRETS.discordBotToken]: "",
      [SECRETS.discordBotCodexAuthJson]: "",
      [SECRETS.vaultVerificationWebhook]: "https://mail.internal.example/send",
      [SECRETS.vaultVerificationWebhookToken]: "t".repeat(48),
    };

    const deployed = deployServer({
      secret: (name: string) => ({ secret: name }),
      service: (name: string) => ({ hostname: () => `${name}.internal` }),
    });
    const rawEnv = deployed.services[SERVICES.server].env as Record<string, string | { secret: string }>;
    const envWith = (overrides: Record<string, string | undefined> = {}) => {
      const merged = { ...sample, ...overrides };
      return Object.fromEntries(
        Object.entries(rawEnv).map(([k, v]) => [k, typeof v === "object" ? merged[v.secret] : v]),
      );
    };

    expect(rawEnv.VAULT_REQUIRE_EMAIL_VERIFICATION).toBe("1");
    expect(rawEnv.VAULT_CLIENT_IP_HEADER).toBe("fly-client-ip");

    const parsed = loadConfig(envWith());
    expect(parsed.vaultRequireEmailVerification).toBe(true);
    expect(parsed.vaultVerificationWebhook).toBe("https://mail.internal.example/send");
    expect(parsed.vaultClientIpHeader).toBe("fly-client-ip");

    expect(() =>
      loadConfig(envWith({ [SECRETS.vaultVerificationWebhook]: undefined, [SECRETS.vaultVerificationWebhookToken]: undefined })),
    ).toThrow(/VAULT_VERIFICATION_WEBHOOK/);
    expect(() =>
      loadConfig(envWith({ [SECRETS.vaultVerificationWebhookToken]: "short" })),
    ).toThrow(/VAULT_VERIFICATION_WEBHOOK_TOKEN/);
  });
});
