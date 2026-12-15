import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { generateKeyPairSync } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServerApp } from "../src/app.ts";
import { anonymousIdentity } from "../../../packages/core/src/anonymousIdentity.ts";
import { backfillLegacyInstalls, legacyDisplayNameForInstall } from "../src/auth/anon-migration.ts";
import { createAuth, shouldRevokeOnOAuthLink } from "../src/auth/index.ts";
import { loadConfig } from "../src/config.ts";
import { createPgliteDatabase, type DatabaseHandle } from "../src/db/client.ts";
import { runMigrations } from "../src/db/migrate.ts";
import { createEmbeddedBotController, createBotRoutes } from "../src/routes/bot.ts";

const baseEnv = {
  PORT: "3000",
  PUBLIC_URL: "http://localhost:3000",
  BETTER_AUTH_SECRET: "test-secret-0123456789abcdef0123456789abcdef",
  INTERNAL_AUTH_SECRET: "internal-secret-0123456789abcdef0123456789",
  TRUSTED_ORIGINS: "https://dash.example.test",
  DASHBOARD_PUBLIC_URL: "https://dash.example.test/",
};

function pemPair() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  return {
    privateKeyPem: privateKey.export({ type: "pkcs8", format: "pem" }).toString(),
    publicKeyPem: publicKey.export({ type: "spki", format: "pem" }).toString(),
  };
}

describe("production config guards", () => {
  const official = pemPair();
  const community = pemPair();
  const productionEnv = {
    NODE_ENV: "production",
    BETTER_AUTH_SECRET: "prod-auth-secret-0123456789abcdef0123456789",
    INTERNAL_AUTH_SECRET: "prod-internal-secret-0123456789abcdef012345",
    DATABASE_URL: "postgres://ardia:pw@db:5432/ardia",
    MARKETPLACE_OFFICIAL_PRIVATE_KEY: official.privateKeyPem,
    MARKETPLACE_OFFICIAL_PUBLIC_KEY: official.publicKeyPem,
    MARKETPLACE_COMMUNITY_PRIVATE_KEY: community.privateKeyPem,
    MARKETPLACE_COMMUNITY_PUBLIC_KEY: community.publicKeyPem,
  };

  test("accepts a complete production environment", () => {
    const config = loadConfig(productionEnv);
    expect(config.officialKey.publicKeyPem).toBe(official.publicKeyPem.trim());
  });

  test("refuses missing secrets, database, or signing keys", () => {
    for (const name of [
      "BETTER_AUTH_SECRET",
      "INTERNAL_AUTH_SECRET",
      "DATABASE_URL",
      "MARKETPLACE_OFFICIAL_PRIVATE_KEY",
      "MARKETPLACE_COMMUNITY_PUBLIC_KEY",
    ]) {
      const env: Record<string, string | undefined> = { ...productionEnv, [name]: undefined };
      expect(() => loadConfig(env)).toThrow();
    }
  });

  test("refuses a reused internal secret and a mismatched key pair", () => {
    expect(() =>
      loadConfig({ ...productionEnv, INTERNAL_AUTH_SECRET: productionEnv.BETTER_AUTH_SECRET }),
    ).toThrow();
    expect(() =>
      loadConfig({ ...productionEnv, MARKETPLACE_OFFICIAL_PUBLIC_KEY: community.publicKeyPem }),
    ).toThrow();
  });

  test("development falls back to distinct local-only secrets", () => {
    const config = loadConfig({});
    expect(config.betterAuthSecret).not.toBe(config.internalAuthSecret);
  });
});

describe("platform routing, cors, and anon migration limits", () => {
  let dbHandle: DatabaseHandle;
  let auth: ReturnType<typeof createAuth>;
  let app: ReturnType<typeof createServerApp>;

  beforeAll(async () => {
    dbHandle = await createPgliteDatabase();
    await runMigrations(dbHandle.sql);
    const config = loadConfig(baseEnv);
    auth = createAuth(dbHandle.db, config);
    app = createServerApp({ db: dbHandle.db, auth, config });
  });

  afterAll(async () => {
    await dbHandle.close();
  });

  test("/admin redirects to the dashboard host", async () => {
    const root = await app.handle(new Request("http://localhost:3000/admin"));
    expect(root.status).toBe(302);
    expect(root.headers.get("location")).toBe("https://dash.example.test/");
    const nested = await app.handle(new Request("http://localhost:3000/admin/triage?x=1"));
    expect(nested.status).toBe(302);
    expect(nested.headers.get("location")).toBe("https://dash.example.test/triage?x=1");
  });

  test("credentialed cors only for trusted origins on auth paths", async () => {
    const preflight = await app.handle(
      new Request("http://localhost:3000/api/auth/sign-in/email", {
        method: "OPTIONS",
        headers: { origin: "https://dash.example.test", "access-control-request-method": "POST" },
      }),
    );
    expect(preflight.status).toBe(204);
    expect(preflight.headers.get("access-control-allow-origin")).toBe("https://dash.example.test");
    expect(preflight.headers.get("access-control-allow-credentials")).toBe("true");

    const me = await app.handle(
      new Request("http://localhost:3000/api/me", { headers: { origin: "https://dash.example.test" } }),
    );
    expect(me.headers.get("access-control-allow-origin")).toBe("https://dash.example.test");

    const untrusted = await app.handle(
      new Request("http://localhost:3000/api/me", { headers: { origin: "https://evil.example" } }),
    );
    expect(untrusted.headers.get("access-control-allow-origin")).toBeNull();

    const nonAuthPath = await app.handle(
      new Request("http://localhost:3000/api/admin/users", { headers: { origin: "https://dash.example.test" } }),
    );
    expect(nonAuthPath.headers.get("access-control-allow-origin")).toBeNull();
  });

  test("unauthenticated anon migration is rate limited per client address", async () => {
    const statuses: number[] = [];
    for (let i = 0; i < 12; i++) {
      const response = await app.handle(
        new Request("http://localhost:3000/api/auth/migrate-anon", {
          method: "POST",
          headers: { "content-type": "application/json", "x-real-ip": "203.0.113.7" },
          body: JSON.stringify({ installId: `rate-limit-install-${i}`, platform: "macos" }),
        }),
      );
      statuses.push(response.status);
    }
    expect(statuses.slice(0, 10).every((status) => status === 201)).toBe(true);
    expect(statuses.slice(10)).toEqual([429, 429]);

    const otherClient = await app.handle(
      new Request("http://localhost:3000/api/auth/migrate-anon", {
        method: "POST",
        headers: { "content-type": "application/json", "x-real-ip": "198.51.100.4" },
        body: JSON.stringify({ installId: "rate-limit-other-client", platform: "macos" }),
      }),
    );
    expect(otherClient.status).toBe(201);
  });

  test("failed backfilled install claim stays retryable until session creation succeeds", async () => {
    const adminSignUp = await app.handle(
      new Request("http://localhost:3000/api/auth/sign-up/email", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name: "Backfill Actor", email: "backfill-actor@example.test", password: "StrongPassword123!" }),
      }),
    );
    expect(adminSignUp.status).toBe(200);
    const actorUserId = ((await adminSignUp.json()) as { user: { id: string } }).user.id;
    const installId = "22222222-3333-4444-8555-666666666666";
    const result = await backfillLegacyInstalls(dbHandle.db, actorUserId, [
      { installId, platform: "desktop", analyticsOptIn: false },
    ]);
    expect(result.migrated).toBe(1);

    const context = await auth.$context;
    const realCreateSession = context.internalAdapter.createSession.bind(context.internalAdapter);
    context.internalAdapter.createSession = (async () => {
      throw new Error("transient session store failure");
    }) as typeof context.internalAdapter.createSession;
    try {
      const failed = await app.handle(
        new Request("http://localhost:3000/api/auth/migrate-anon", {
          method: "POST",
          headers: { "content-type": "application/json", "x-real-ip": "198.51.100.9" },
          body: JSON.stringify({ installId, platform: "desktop" }),
        }),
      );
      expect(failed.status).toBe(500);
    } finally {
      context.internalAdapter.createSession = realCreateSession;
    }

    const retried = await app.handle(
      new Request("http://localhost:3000/api/auth/migrate-anon", {
        method: "POST",
        headers: { "content-type": "application/json", "x-real-ip": "198.51.100.9" },
        body: JSON.stringify({ installId, platform: "desktop" }),
      }),
    );
    expect(retried.status).toBe(201);
    const body = (await retried.json()) as { migrated: boolean; token: string | null; analyticsOptIn: boolean };
    expect(body.migrated).toBe(true);
    expect(typeof body.token).toBe("string");
    expect(body.analyticsOptIn).toBe(false);

    const secondClaim = await app.handle(
      new Request("http://localhost:3000/api/auth/migrate-anon", {
        method: "POST",
        headers: { "content-type": "application/json", "x-real-ip": "198.51.100.9" },
        body: JSON.stringify({ installId, platform: "desktop" }),
      }),
    );
    expect(secondClaim.status).toBe(409);
  });
});

describe("oauth account linking revokes a pre-registered password", () => {
  test("linking google removes the credential account and earlier sessions", async () => {
    const handle = await createPgliteDatabase();
    await runMigrations(handle.sql);
    const config = loadConfig(baseEnv);
    const auth = createAuth(handle.db, config);
    const local = createServerApp({ db: handle.db, auth, config });
    const signUp = await local.handle(
      new Request("http://localhost:3000/api/auth/sign-up/email", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name: "Squatter", email: "victim@example.test", password: "SquatPassword123!" }),
      }),
    );
    expect(signUp.status).toBe(200);
    const squatterCookie = (signUp.headers.getSetCookie?.() ?? []).map((line) => line.split(";")[0]).join("; ");
    const userId = ((await signUp.json()) as { user: { id: string } }).user.id;

    const context = await auth.$context;
    await context.internalAdapter.linkAccount({
      userId,
      providerId: "google",
      accountId: "google-sub-1",
      createdAt: new Date(Date.now() + 60_000),
    });

    const stillSignedIn = await local.handle(
      new Request("http://localhost:3000/api/me", { headers: { cookie: squatterCookie } }),
    );
    expect(((await stillSignedIn.json()) as { authenticated: boolean }).authenticated).toBe(false);

    const passwordSignIn = await local.handle(
      new Request("http://localhost:3000/api/auth/sign-in/email", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email: "victim@example.test", password: "SquatPassword123!" }),
      }),
    );
    expect(passwordSignIn.status).toBeGreaterThanOrEqual(400);
    await handle.close();
  }, 30_000);
});

describe("oauth linking policy", () => {
  test("implicit linking works for unverified local accounts only when the provider verified the email", () => {
    const config = loadConfig(baseEnv);
    const options = createAuth({} as never, config).options as {
      account: { accountLinking: { enabled: boolean; trustedProviders: string[]; requireLocalEmailVerified: boolean } };
    };
    expect(options.account.accountLinking.enabled).toBe(true);
    expect(options.account.accountLinking.trustedProviders).toEqual([]);
    expect(options.account.accountLinking.requireLocalEmailVerified).toBe(false);
  });

  test("revocation only hits unverified accounts linked without their own session", () => {
    const base = { providerId: "google", userId: "u1", localEmailVerified: false, linkingSessionUserId: null };
    expect(shouldRevokeOnOAuthLink(base)).toBe(true);
    expect(shouldRevokeOnOAuthLink({ ...base, linkingSessionUserId: "someone-else" })).toBe(true);
    expect(shouldRevokeOnOAuthLink({ ...base, linkingSessionUserId: "u1" })).toBe(false);
    expect(shouldRevokeOnOAuthLink({ ...base, localEmailVerified: true })).toBe(false);
    expect(shouldRevokeOnOAuthLink({ ...base, providerId: "credential" })).toBe(false);
  });
});

describe("legacy display names", () => {
  test("match the anonymous identity names the apps show for the same install", () => {
    const ids = [
      "11111111-2222-4333-8444-555555555555",
      "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
      "AbCdEf-install_01",
      "zzzzzz",
    ];
    for (let i = 0; i < 200; i++) ids.push(`install-${i.toString(36)}-${(i * 7919).toString(16)}`);
    for (const id of ids) {
      expect(legacyDisplayNameForInstall(id)).toBe(anonymousIdentity(id).name);
    }
  });
});

describe("embedded bot controller lifecycle", () => {
  test("a failed start retries with backoff until it succeeds", async () => {
    const moduleDir = mkdtempSync(join(tmpdir(), "ardia-bot-retry-"));
    const modulePath = join(moduleDir, "runtime.mjs");
    writeFileSync(
      modulePath,
      "export async function startDiscordBotRuntime(){globalThis.__retryCalls=(globalThis.__retryCalls??0)+1;if(globalThis.__retryCalls<3)throw new Error('gateway down');return{modelId:'m',isReady:()=>true,async stop(){}};}",
    );
    const globals = globalThis as unknown as { __retryCalls?: number };
    globals.__retryCalls = 0;
    const previous = process.env.DISCORD_BOT_RUNTIME_MODULE;
    process.env.DISCORD_BOT_RUNTIME_MODULE = modulePath;
    try {
      const pending: { run: () => void; delayMs: number }[] = [];
      const bot = createEmbeddedBotController(loadConfig({ ...baseEnv, DISCORD_BOT_TOKEN: "token" }), {
        initialMs: 5,
        maxMs: 8,
        schedule: (run, delayMs) => {
          pending.push({ run, delayMs });
          return () => undefined;
        },
      });
      await bot.start();
      expect(bot.status().error).toBe("gateway down");
      const delays: number[] = [];
      while (pending.length > 0 && !bot.status().ready) {
        const next = pending.shift()!;
        delays.push(next.delayMs);
        next.run();
        await bot.start();
      }
      expect(delays).toEqual([5, 8]);
      expect(bot.status().ready).toBe(true);
      expect(globals.__retryCalls).toBe(3);
      await bot.stop();
    } finally {
      if (previous === undefined) delete process.env.DISCORD_BOT_RUNTIME_MODULE;
      else process.env.DISCORD_BOT_RUNTIME_MODULE = previous;
      rmSync(moduleDir, { recursive: true, force: true });
    }
  });


  test("concurrent starts share one runtime and stop during start tears it down", async () => {
    let launches = 0;
    let stops = 0;
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const moduleDir = mkdtempSync(join(tmpdir(), "ardia-bot-runtime-"));
    const moduleUrl = join(moduleDir, "runtime.mjs");
    writeFileSync(
      moduleUrl,
      "export async function startDiscordBotRuntime(){globalThis.__botLaunches=(globalThis.__botLaunches??0)+1;await globalThis.__botGate;return{modelId:'m',isReady:()=>true,async stop(){globalThis.__botStops=(globalThis.__botStops??0)+1;}};}",
    );
    const globals = globalThis as unknown as {
      __botGate?: Promise<void>;
      __botLaunches?: number;
      __botStops?: number;
    };
    globals.__botGate = gate;
    globals.__botLaunches = 0;
    globals.__botStops = 0;
    const previous = process.env.DISCORD_BOT_RUNTIME_MODULE;
    process.env.DISCORD_BOT_RUNTIME_MODULE = moduleUrl;
    try {
      const config = loadConfig({ ...baseEnv, DISCORD_BOT_TOKEN: "token" });
      const bot = createEmbeddedBotController(config);
      const first = bot.start();
      const second = bot.start();
      const stopping = bot.stop();
      release();
      await Promise.all([first, second, stopping]);
      launches = globals.__botLaunches ?? 0;
      stops = globals.__botStops ?? 0;
      expect(launches).toBe(1);
      expect(stops).toBe(1);
      expect(bot.status().ready).toBe(false);

      const health = await createBotRoutes({ auth: {} as never, bot }).handle(
        new Request("http://localhost/api/bot/health"),
      );
      expect(((await health.json()) as { ok: boolean }).ok).toBe(false);
    } finally {
      if (previous === undefined) delete process.env.DISCORD_BOT_RUNTIME_MODULE;
      else process.env.DISCORD_BOT_RUNTIME_MODULE = previous;
      rmSync(moduleDir, { recursive: true, force: true });
    }
  });
});
