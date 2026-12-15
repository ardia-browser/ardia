import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createHmac } from "node:crypto";
import { and, eq } from "drizzle-orm";
import { createServerApp } from "../src/app.ts";
import { createAuth } from "../src/auth/index.ts";
import {
  canKillPlugin,
  canManageOfficialPlugin,
  canManageRoles,
  canReviewCommunityPlugin,
  type AuthUser,
} from "../src/auth/rbac.ts";
import { loadConfig, type ServerConfig } from "../src/config.ts";
import { createPgliteDatabase, type DatabaseHandle } from "../src/db/client.ts";
import { runMigrations } from "../src/db/migrate.ts";
import { account as accountTable, pluginReleases, user as userTable } from "../src/db/schema.ts";
import { seedOfficialMarketplace } from "../src/db/seed.ts";
import { sha256Hex, verifyCatalogSignature } from "../src/marketplace/crypto.ts";
import { validateDownloadUrl } from "../src/marketplace/ingest.ts";
import { backgroundWebhookRunner } from "../src/marketplace/routes.ts";
import { compareVersions } from "../src/marketplace/semver.ts";
import type { BotController } from "../src/routes/bot.ts";
import { pluginTarball } from "./tarball.ts";

function extractCookies(response: Response): string {
  const getSetCookie = (response.headers as unknown as { getSetCookie?: () => string[] }).getSetCookie;
  const raw = getSetCookie ? getSetCookie.call(response.headers) : [response.headers.get("set-cookie") ?? ""];
  return raw
    .filter(Boolean)
    .map((line) => line.split(";")[0])
    .join("; ");
}

async function reqJson(
  app: ReturnType<typeof createServerApp>,
  path: string,
  opts: { method?: string; cookie?: string; headers?: Record<string, string>; body?: unknown } = {},
) {
  const headers: Record<string, string> = { origin: "http://localhost:3000", ...(opts.headers ?? {}) };
  if (opts.cookie) headers.cookie = opts.cookie;
  let body: string | undefined;
  if (opts.body !== undefined) {
    headers["content-type"] = "application/json";
    body = JSON.stringify(opts.body);
  }
  const response = await app.handle(
    new Request(`http://localhost:3000${path}`, {
      method: opts.method ?? (opts.body !== undefined ? "POST" : "GET"),
      headers,
      body,
    }),
  );
  const text = await response.text();
  let json: unknown = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = text;
  }
  return { response, status: response.status, json: json as Record<string, unknown>, text };
}

describe("ardia unified server (bun + elysia + postgres + better auth + marketplace)", () => {
  let dbHandle: DatabaseHandle;
  let config: ServerConfig;
  let app: ReturnType<typeof createServerApp>;

  const fakeTarballBytes = pluginTarball("linear-tabs", { manifest: 3, id: "linear-tabs", version: "1.0.0" });
  const fakeTarballSha = sha256Hex(fakeTarballBytes);
  const fakeTarballV2Bytes = pluginTarball("linear-tabs", { manifest: 3, id: "linear-tabs", version: "2.0.0" });
  const fakeTarballV2Sha = sha256Hex(fakeTarballV2Bytes);
  const fakeTarballV11Bytes = pluginTarball("linear-tabs", { manifest: 3, id: "linear-tabs", version: "1.1.0" });

  const mockFetcher: typeof fetch = (async (input: string | URL | Request) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    if (url === "https://api.github.com/repos/acme/linear-tabs/releases/tags/v1.0.0") {
      return new Response(
        JSON.stringify({
          tag_name: "v1.0.0",
          html_url: "https://github.com/acme/linear-tabs/releases/tag/v1.0.0",
          body: "Initial GitHub release",
          assets: [
            {
              name: "linear-tabs-1.0.0-macos-arm64.tar.gz",
              browser_download_url: "https://downloads.acme.example/linear-tabs-1.0.0-macos-arm64.tar.gz",
              size: fakeTarballBytes.byteLength,
            },
          ],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    }
    if (url === "https://api.github.com/repos/acme/linear-tabs") {
      return new Response(JSON.stringify({ full_name: "acme/linear-tabs", owner: { id: 4242 } }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    if (url === "https://downloads.acme.example/linear-tabs-1.1.0-plugin.json") {
      return new Response(JSON.stringify({ manifest: 3, id: "linear-tabs", version: "1.1.0" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    if (url === "https://downloads.acme.example/linear-tabs-1.0.0-macos-arm64.tar.gz") {
      return new Response(fakeTarballBytes, { status: 200 });
    }
    if (url === "https://downloads.acme.example/linear-tabs-2.0.0-macos-arm64.tar.gz") {
      return new Response(fakeTarballV2Bytes, { status: 200 });
    }
    if (url === "https://downloads.acme.example/linear-tabs-1.1.0-macos-arm64.tar.gz") {
      return new Response(fakeTarballV11Bytes, { status: 200 });
    }
    return new Response("not found", { status: 404 });
  }) as typeof fetch;

  const mockBot: BotController = {
    async start() {},
    async stop() {},
    status() {
      return {
        enabled: true,
        ready: true,
        startedAt: "2026-12-13T00:00:00.000Z",
        model: "gpt-6-luna",
        error: null,
      };
    },
  };

  const webhookTasks: Promise<void>[] = [];
  let ownerCookie = "";
  let memberCookie = "";
  let adminCookie = "";
  let anonCookie = "";
  let adminUserId = "";
  let memberUserId = "";

  beforeAll(async () => {
    dbHandle = await createPgliteDatabase();
    await runMigrations(dbHandle.sql);
    config = loadConfig({
      PORT: "3000",
      PUBLIC_URL: "http://localhost:3000",
      BETTER_AUTH_SECRET: "test-secret-0123456789abcdef0123456789abcdef",
      INTERNAL_AUTH_SECRET: "internal-secret-0123456789abcdef0123456789",
      OWNER_EMAILS: "owner@ardia.dev",
      MARKETPLACE_GITHUB_WEBHOOK_SECRET: "whsec-test-secret",
    });
    await seedOfficialMarketplace(dbHandle.db, {
      officialKey: config.officialKey,
      communityKey: config.communityKey,
    });
    const auth = createAuth(dbHandle.db, config);
    app = createServerApp({
      db: dbHandle.db,
      auth,
      config,
      bot: mockBot,
      fetcher: mockFetcher,
      resolveHost: async () => [{ address: "93.184.216.34", family: 4 }],
      runWebhookTask: backgroundWebhookRunner((task) => webhookTasks.push(task)),
    });
  });

  afterAll(async () => {
    await dbHandle.close();
  });

  test("semver ordering matches Ardia Rust compare_versions", () => {
    expect(compareVersions("1.2.0", "1.2.0-rc.1")).toBe(1);
    expect(compareVersions("1.2.0-beta.2", "1.2.0-beta.10")).toBe(-1);
    expect(compareVersions("0.10.0", "0.9.9")).toBe(1);
    expect(compareVersions("0.2.50", "0.2.50")).toBe(0);
  });

  test("SSRF guard blocks loopback, private IPs, and plain HTTP", () => {
    expect(() => validateDownloadUrl("http://example.com/a.tar.gz", false)).toThrow();
    expect(() => validateDownloadUrl("https://127.0.0.1/a.tar.gz", false)).toThrow();
    expect(() => validateDownloadUrl("https://169.254.169.254/latest", false)).toThrow();
    expect(() => validateDownloadUrl("https://localhost/a.tar.gz", false)).toThrow();
    expect(() => validateDownloadUrl("https://downloads.acme.example/a.tar.gz", false)).not.toThrow();
  });

  test("serves Ed25519-signed official catalog with ETag and 304", async () => {
    const res = await reqJson(app, "/api/plugins/v1/official/catalog.json");
    expect(res.status).toBe(200);
    const sig = res.response.headers.get("x-ardia-catalog-signature") ?? "";
    const etag = res.response.headers.get("etag") ?? "";
    expect(sig.length).toBeGreaterThan(20);
    expect(verifyCatalogSignature(res.text, sig, config.officialKey.publicKeyPem)).toBe(true);
    expect(verifyCatalogSignature(res.text, sig, config.communityKey.publicKeyPem)).toBe(false);

    const payload = res.json as {
      tier: string;
      seq: number;
      plugins: { name: string; version: string; manifest: number }[];
      comingSoon: { name: string }[];
    };
    expect(payload.tier).toBe("official");
    expect(payload.seq).toBe(1);
    expect(payload.plugins[0]?.name).toBe("cli");
    expect(payload.plugins[0]?.version).toBe("0.9.0");
    expect(payload.plugins[0]?.manifest).toBe(3);
    expect(payload.comingSoon[0]?.name).toBe("ai");

    const sigEndpoint = await reqJson(app, "/api/plugins/v1/official/catalog.json.sig");
    expect(sigEndpoint.status).toBe(200);
    expect(sigEndpoint.text.trim()).toBe(sig);

    const cached = await reqJson(app, "/api/plugins/v1/official/catalog.json", {
      headers: { "if-none-match": etag },
    });
    expect(cached.status).toBe(304);
  });

  test("Better Auth anonymous user, email sign-up, owner bootstrap, and RBAC gates", async () => {
    const anonRes = await reqJson(app, "/api/auth/sign-in/anonymous", { method: "POST", body: {} });
    expect(anonRes.status).toBe(200);
    anonCookie = extractCookies(anonRes.response);
    expect(anonCookie.length).toBeGreaterThan(0);

    const anonMe = await reqJson(app, "/api/me", { cookie: anonCookie });
    expect(anonMe.status).toBe(200);
    expect((anonMe.json.user as { isAnonymous: boolean }).isAnonymous).toBe(true);
    expect((anonMe.json.viewer as { state: string }).state).toBe("denied");

    const anonAdmin = await reqJson(app, "/api/admin/users", { cookie: anonCookie });
    expect(anonAdmin.status).toBe(403);

    const ownerSignup = await reqJson(app, "/api/auth/sign-up/email", {
      body: { name: "Ardia Owner", email: "owner@ardia.dev", password: "OwnerPassword123!" },
    });
    expect(ownerSignup.status).toBe(200);
    const unverifiedOwnerCookie = extractCookies(ownerSignup.response);
    const unverifiedOwnerMe = await reqJson(app, "/api/me", { cookie: unverifiedOwnerCookie });
    expect((unverifiedOwnerMe.json.user as { role: string }).role).toBe("member");
    expect((unverifiedOwnerMe.json.viewer as { state: string }).state).toBe("denied");

    await dbHandle.db
      .update(userTable)
      .set({ emailVerified: true })
      .where(eq(userTable.email, "owner@ardia.dev"));
    const ownerSignin = await reqJson(app, "/api/auth/sign-in/email", {
      body: { email: "owner@ardia.dev", password: "OwnerPassword123!" },
    });
    expect(ownerSignin.status).toBe(200);
    ownerCookie = extractCookies(ownerSignin.response);
    const ownerMe = await reqJson(app, "/api/me", { cookie: ownerCookie });
    expect((ownerMe.json.user as { role: string }).role).toBe("owner");
    expect((ownerMe.json.viewer as { state: string }).state).toBe("allowed");

    const memberSignup = await reqJson(app, "/api/auth/sign-up/email", {
      body: { name: "Plugin Dev", email: "dev@acme.example", password: "MemberPassword123!" },
    });
    expect(memberSignup.status).toBe(200);
    memberCookie = extractCookies(memberSignup.response);
    const memberMe = await reqJson(app, "/api/me", { cookie: memberCookie });
    memberUserId = (memberMe.json.user as { id: string }).id;
    expect((memberMe.json.user as { role: string }).role).toBe("member");
    expect((memberMe.json.viewer as { state: string }).state).toBe("denied");

    const adminSignup = await reqJson(app, "/api/auth/sign-up/email", {
      body: { name: "Reviewer", email: "admin@ardia.dev", password: "AdminPassword123!" },
    });
    expect(adminSignup.status).toBe(200);
    adminCookie = extractCookies(adminSignup.response);
    const adminMe = await reqJson(app, "/api/me", { cookie: adminCookie });
    adminUserId = (adminMe.json.user as { id: string }).id;

    const memberTriesPromote = await reqJson(app, `/api/admin/users/${adminUserId}/role`, {
      method: "PATCH",
      cookie: memberCookie,
      body: { role: "admin" },
    });
    expect(memberTriesPromote.status).toBe(403);

    const ownerPromotesUnverified = await reqJson(app, `/api/admin/users/${adminUserId}/role`, {
      method: "PATCH",
      cookie: ownerCookie,
      body: { role: "admin" },
    });
    expect(ownerPromotesUnverified.status).toBe(400);

    await dbHandle.db
      .update(userTable)
      .set({ emailVerified: true })
      .where(eq(userTable.id, adminUserId));

    const ownerPromotes = await reqJson(app, `/api/admin/users/${adminUserId}/role`, {
      method: "PATCH",
      cookie: ownerCookie,
      body: { role: "admin" },
    });
    expect(ownerPromotes.status).toBe(200);
    expect(ownerPromotes.json.role).toBe("admin");

    const adminChecksUsers = await reqJson(app, "/api/admin/users", { cookie: adminCookie });
    expect(adminChecksUsers.status).toBe(200);
    expect((adminChecksUsers.json.users as unknown[]).length).toBeGreaterThanOrEqual(4);

    const adminTriesRoleChange = await reqJson(app, `/api/admin/users/${memberUserId}/role`, {
      method: "PATCH",
      cookie: adminCookie,
      body: { role: "admin" },
    });
    expect(adminTriesRoleChange.status).toBe(403);

    const internalDenied = await reqJson(app, `/api/internal/auth/user/${adminUserId}`);
    expect(internalDenied.status).toBe(401);
    const internalOk = await reqJson(app, `/api/internal/auth/user/${adminUserId}`, {
      headers: { "x-ardia-internal-secret": config.internalAuthSecret },
    });
    expect(internalOk.status).toBe(200);
    expect((internalOk.json.viewer as { state: string }).state).toBe("allowed");
  });

  test("community plugin registration, GitHub release ingestion, direct URL, review, multi-version resolution & revocations", async () => {
    const anonSubmit = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: anonCookie,
      body: { slug: "anon-nope", title: "Nope" },
    });
    expect(anonSubmit.status).toBe(403);

    const memberOfficialDenied = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "fake-official", tier: "official", title: "Fake" },
    });
    expect(memberOfficialDenied.status).toBe(403);

    const unverifiedCreate = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "unverified-plugin", tier: "community", title: "Unverified", blurb: "Not yet." },
    });
    expect(unverifiedCreate.status).toBe(403);
    await dbHandle.db.update(userTable).set({ emailVerified: true }).where(eq(userTable.id, memberUserId));

    await dbHandle.db.insert(accountTable).values({
      id: "github-account-4242",
      accountId: "4242",
      providerId: "github",
      userId: memberUserId,
      createdAt: new Date(),
      updatedAt: new Date(),
    });

    const created = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: {
        slug: "linear-tabs",
        tier: "community",
        title: "Linear Tabs",
        blurb: "Link Linear issues to tabs.",
        sourceRepo: "acme/linear-tabs",
        categories: ["productivity"],
        keywords: ["linear", "issues"],
      },
    });
    expect(created.status).toBe(201);

    const badManifestRelease = await reqJson(app, "/api/plugins/v1/plugins/linear-tabs/releases", {
      cookie: memberCookie,
      body: {
        version: "1.0.0",
        sourceType: "direct_url",
        manifest: { manifest: 3, id: "linear-tabs", version: "1.0.0", official: true },
        artifacts: [
          {
            platform: "macos-arm64",
            file: "linear-tabs-1.0.0-macos-arm64.tar.gz",
            downloadUrl: "https://downloads.acme.example/linear-tabs-1.0.0-macos-arm64.tar.gz",
          },
        ],
      },
    });
    expect(badManifestRelease.status).toBe(400);

    const ghRelease = await reqJson(app, "/api/plugins/v1/plugins/linear-tabs/releases", {
      cookie: memberCookie,
      body: {
        version: "1.0.0",
        manifestVersion: 3,
        requires: "0.2.50",
        sourceType: "github_release",
        githubTag: "v1.0.0",
        manifest: { manifest: 3, id: "linear-tabs", version: "1.0.0" },
      },
    });
    expect(ghRelease.status).toBe(201);
    expect(ghRelease.json.status).toBe("pending_review");
    const rel1Id = String(ghRelease.json.releaseId);
    const rel1Arts = ghRelease.json.artifacts as { sha256: string }[];
    expect(rel1Arts[0]?.sha256).toBe(fakeTarballSha);

    const directV2 = await reqJson(app, "/api/plugins/v1/plugins/linear-tabs/releases", {
      cookie: memberCookie,
      body: {
        version: "2.0.0",
        manifestVersion: 3,
        requires: "0.9.0",
        manifest: { manifest: 3, id: "linear-tabs", version: "2.0.0" },
        sourceType: "direct_url",
        verifyDownloads: true,
        artifacts: [
          {
            platform: "macos-arm64",
            file: "linear-tabs-2.0.0-macos-arm64.tar.gz",
            downloadUrl: "https://downloads.acme.example/linear-tabs-2.0.0-macos-arm64.tar.gz",
          },
        ],
      },
    });
    expect(directV2.status).toBe(201);
    const rel2Id = String(directV2.json.releaseId);

    const queue = await reqJson(app, "/api/admin/plugins/queue", { cookie: adminCookie });
    expect(queue.status).toBe(200);
    expect((queue.json.releases as unknown[]).length).toBe(2);

    const approve1 = await reqJson(app, `/api/admin/plugins/linear-tabs/releases/${rel1Id}/review`, {
      cookie: adminCookie,
      body: { decision: "approve", note: "Looks clean" },
    });
    expect(approve1.status).toBe(200);
    expect(approve1.json.snapshotSeq).toBe(2);

    const approve2 = await reqJson(app, `/api/admin/plugins/linear-tabs/releases/${rel2Id}/review`, {
      cookie: adminCookie,
      body: { decision: "approve" },
    });
    expect(approve2.status).toBe(200);
    expect(approve2.json.snapshotSeq).toBe(3);

    const forOldArdia = await reqJson(
      app,
      "/api/plugins/v1/plugins/linear-tabs?platform=macos-arm64&appVersion=0.2.50",
    );
    expect(forOldArdia.status).toBe(200);
    expect((forOldArdia.json.resolved as { status: string; release: { version: string } }).status).toBe(
      "compatible",
    );
    expect((forOldArdia.json.resolved as { release: { version: string } }).release.version).toBe("1.0.0");

    const forNewArdia = await reqJson(
      app,
      "/api/plugins/v1/plugins/linear-tabs?platform=macos-arm64&appVersion=0.9.1",
    );
    expect((forNewArdia.json.resolved as { release: { version: string } }).release.version).toBe("2.0.0");

    const forTooOldArdia = await reqJson(
      app,
      "/api/plugins/v1/plugins/linear-tabs?platform=macos-arm64&appVersion=0.1.0",
    );
    expect((forTooOldArdia.json.resolved as { status: string; minArdia: string }).status).toBe(
      "needs_newer_ardia",
    );
    expect((forTooOldArdia.json.resolved as { minArdia: string }).minArdia).toBe("0.2.50");

    const adminKillDenied = await reqJson(app, "/api/admin/plugins/linear-tabs/revoke", {
      cookie: adminCookie,
      body: { sha256: fakeTarballV2Sha, severity: "kill", reason: "Critical bug" },
    });
    expect(adminKillDenied.status).toBe(403);

    const ownerKill = await reqJson(app, "/api/admin/plugins/linear-tabs/revoke", {
      cookie: ownerCookie,
      body: { sha256: fakeTarballV2Sha, severity: "kill", reason: "Emergency kill test" },
    });
    expect(ownerKill.status).toBe(200);

    const communityCatalog = await reqJson(app, "/api/plugins/v1/community/catalog.json");
    expect(communityCatalog.status).toBe(200);
    const commSig = communityCatalog.response.headers.get("x-ardia-catalog-signature") ?? "";
    expect(verifyCatalogSignature(communityCatalog.text, commSig, config.communityKey.publicKeyPem)).toBe(true);
    expect(
      (communityCatalog.json.revoked as { sha256: string; severity: string }[]).some(
        (r) => r.sha256 === fakeTarballV2Sha && r.severity === "kill",
      ),
    ).toBe(true);
  });

  test("GitHub release webhook verifies HMAC and ingests tagged release", async () => {
    const body = JSON.stringify({
      action: "published",
      repository: { full_name: "acme/linear-tabs" },
      release: {
        tag_name: "v1.1.0",
        html_url: "https://github.com/acme/linear-tabs/releases/tag/v1.1.0",
        body: "Webhook release",
        assets: [
          {
            name: "linear-tabs-1.1.0-macos-arm64.tar.gz",
            browser_download_url: "https://downloads.acme.example/linear-tabs-1.1.0-macos-arm64.tar.gz",
            size: fakeTarballV11Bytes.byteLength,
          },
          {
            name: "plugin.json",
            browser_download_url: "https://downloads.acme.example/linear-tabs-1.1.0-plugin.json",
          },
        ],
      },
    });
    const bad = await app.handle(
      new Request("http://localhost:3000/api/plugins/v1/webhooks/github", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-github-event": "release",
          "x-hub-signature-256": "sha256=deadbeef",
        },
        body,
      }),
    );
    expect(bad.status).toBe(401);

    const sig = `sha256=${createHmac("sha256", config.githubWebhookSecret!).update(body).digest("hex")}`;
    const ok = await app.handle(
      new Request("http://localhost:3000/api/plugins/v1/webhooks/github", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-github-event": "release",
          "x-hub-signature-256": sig,
        },
        body,
      }),
    );
    expect(ok.status).toBe(202);
    await Promise.all(webhookTasks.splice(0));
    const ingested = await dbHandle.db
      .select()
      .from(pluginReleases)
      .where(and(eq(pluginReleases.pluginSlug, "linear-tabs"), eq(pluginReleases.version, "1.1.0")));
    expect(ingested[0]?.status).toBe("pending_review");
  });

  test("Discord bot health, RBAC bot status, marketplace UI, and unknown paths", async () => {
    const botHealth = await reqJson(app, "/api/bot/health");
    expect(botHealth.status).toBe(200);
    expect(botHealth.json.ready).toBe(true);

    const botStatusDenied = await reqJson(app, "/api/admin/bot/status", { cookie: memberCookie });
    expect(botStatusDenied.status).toBe(403);
    const botStatusOk = await reqJson(app, "/api/admin/bot/status", { cookie: adminCookie });
    expect(botStatusOk.status).toBe(200);
    expect((botStatusOk.json.bot as { model: string }).model).toBe("gpt-6-luna");

    const ui = await reqJson(app, "/plugins");
    expect(ui.status).toBe(200);
    expect(ui.text).toContain("Command Line");
    expect(ui.text).toContain("Linear Tabs");

    const detail = await reqJson(app, "/plugins/cli");
    expect(detail.status).toBe(200);
    expect(detail.text).toContain("0.9.0");

    const unknown = await reqJson(app, "/download");
    expect(unknown.status).toBe(404);
  });

  test("migrates legacy anon installId users to Better Auth with analytics opt-in by default and anti-hijack guards", async () => {
    const legacyId = "11111111-2222-4333-8444-555555555555";
    const migrated = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      body: { installId: legacyId, platform: "macos" },
    });
    expect(migrated.status).toBe(201);
    expect(migrated.json.migrated).toBe(true);
    expect(migrated.json.analyticsOptIn).toBe(true);
    expect(migrated.json.installId).toBe(legacyId);
    expect(typeof migrated.json.legacyDisplayName).toBe("string");
    expect((migrated.json.legacyDisplayName as string).split(" ").length).toBe(2);
    const migratedCookie = extractCookies(migrated.response);
    expect(migratedCookie).toBeTruthy();

    const migratedMe = await reqJson(app, "/api/me", { cookie: migratedCookie });
    expect(migratedMe.status).toBe(200);
    expect((migratedMe.json.user as { isAnonymous: boolean; analyticsOptIn: boolean; legacyInstallId: string }).isAnonymous).toBe(true);
    expect((migratedMe.json.user as { analyticsOptIn: boolean }).analyticsOptIn).toBe(true);
    expect((migratedMe.json.user as { legacyInstallId: string }).legacyInstallId).toBe(legacyId);
    expect(migratedMe.json.linkedInstallIds).toEqual([legacyId]);

    const hijackAttempt = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      body: { installId: legacyId, platform: "macos" },
    });
    expect(hijackAttempt.status).toBe(409);

    const idempotentRepeat = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      cookie: migratedCookie,
      body: { installId: legacyId, platform: "macos" },
    });
    expect(idempotentRepeat.status).toBe(200);
    expect(idempotentRepeat.json.alreadyLinked).toBe(true);

    const optOut = await reqJson(app, "/api/me/preferences", {
      method: "PATCH",
      cookie: migratedCookie,
      body: { analyticsOptIn: false },
    });
    expect(optOut.status).toBe(200);
    expect(optOut.json.analyticsOptIn).toBe(false);

    const claimWithoutProof = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      cookie: memberCookie,
      body: { installId: legacyId, platform: "macos" },
    });
    expect(claimWithoutProof.status).toBe(409);

    const claimWithForeignProof = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      cookie: memberCookie,
      body: { installId: legacyId, platform: "macos", anonToken: "not-a-real-session-token" },
    });
    expect(claimWithForeignProof.status).toBe(409);

    const claimed = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      cookie: memberCookie,
      body: { installId: legacyId, platform: "macos", anonToken: migrated.json.token as string },
    });
    expect(claimed.status).toBe(200);
    expect(claimed.json.migrated).toBe(true);
    expect(claimed.json.mergedFromAnonUserId).toBeTruthy();
    expect(claimed.json.linkedInstallIds).toContain(legacyId);
    expect((claimed.json.user as { analyticsOptIn: boolean }).analyticsOptIn).toBe(false);

    const stolenByOther = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      cookie: adminCookie,
      body: { installId: legacyId, platform: "macos" },
    });
    expect(stolenByOther.status).toBe(409);

    const ownerMe = await reqJson(app, "/api/me", { cookie: ownerCookie });
    expect((ownerMe.json.user as { analyticsOptIn: boolean }).analyticsOptIn).toBe(true);

    const backfillDenied = await reqJson(app, "/api/admin/auth/migrate-legacy-installs", {
      method: "POST",
      cookie: memberCookie,
      body: { installs: [{ installId: "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee" }] },
    });
    expect(backfillDenied.status).toBe(403);

    const backfillOk = await reqJson(app, "/api/admin/auth/migrate-legacy-installs", {
      method: "POST",
      cookie: adminCookie,
      body: {
        installs: [
          { installId: "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee", platform: "linux" },
          { installId: "bbbbbbbb-cccc-4ddd-8eee-ffffffffffff", platform: "ios", analyticsOptIn: false },
          { installId: legacyId, platform: "macos" },
        ],
      },
    });
    expect(backfillOk.status).toBe(200);
    expect(backfillOk.json.migrated).toBe(2);
    expect(backfillOk.json.skipped).toBe(1);

    const backfillClaim = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      body: { installId: "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee", platform: "linux" },
    });
    expect(backfillClaim.status).toBe(201);
    const backfillToken = backfillClaim.json.token as string;
    expect(typeof backfillToken).toBe("string");
    const backfillMe = await reqJson(app, "/api/me", {
      headers: { authorization: `Bearer ${backfillToken}` },
    });
    expect((backfillMe.json.user as { isAnonymous: boolean }).isAnonymous).toBe(true);
    expect(backfillMe.json.linkedInstallIds).toEqual(["aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"]);

    const backfillReplay = await reqJson(app, "/api/auth/migrate-anon", {
      method: "POST",
      body: { installId: "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee", platform: "linux" },
    });
    expect(backfillReplay.status).toBe(409);

    const adminEscalation = await reqJson(app, "/api/auth/admin/set-role", {
      method: "POST",
      cookie: adminCookie,
      body: { userId: adminUserId, role: "owner" },
    });
    expect(adminEscalation.status).toBe(403);
    expect(adminEscalation.text).not.toContain("MISSING_OR_NULL_ORIGIN");
    const adminAfter = await reqJson(app, "/api/me", { cookie: adminCookie });
    expect((adminAfter.json.user as { role: string }).role).toBe("admin");

    const ownerMeForSessions = await reqJson(app, "/api/me", { cookie: ownerCookie });
    const adminListsOwnerSessions = await reqJson(app, "/api/auth/admin/list-user-sessions", {
      method: "POST",
      cookie: adminCookie,
      body: { userId: (ownerMeForSessions.json.user as { id: string }).id },
    });
    expect(adminListsOwnerSessions.status).toBe(403);
    expect(adminListsOwnerSessions.text).not.toContain("MISSING_OR_NULL_ORIGIN");
    const ownerListsSessions = await reqJson(app, "/api/auth/admin/list-user-sessions", {
      method: "POST",
      cookie: ownerCookie,
      body: { userId: (ownerMeForSessions.json.user as { id: string }).id },
    });
    expect(ownerListsSessions.status).toBe(200);
    expect(adminListsOwnerSessions.text).not.toContain("token");

    const squatter = await reqJson(app, "/api/auth/sign-up/email", {
      body: { name: "Squatter", email: "anon-cccccccc-dddd-4eee-8fff-000000000000@anon.ardia.dev", password: "SquatPassword123!" },
    });
    expect(squatter.status).toBe(400);

    const unverifiedSignUp = await reqJson(app, "/api/auth/sign-up/email", {
      body: { name: "Unverified", email: "unverified-mod@ardia.test", password: "UnverifiedPassword123!" },
    });
    expect(unverifiedSignUp.status).toBe(200);
    const unverifiedId = (unverifiedSignUp.json.user as { id: string }).id;
    const promoteUnverified = await reqJson(app, `/api/admin/users/${unverifiedId}/role`, {
      method: "PATCH",
      cookie: ownerCookie,
      body: { role: "admin" },
    });
    expect(promoteUnverified.status).toBe(400);

    const unverifiedAdmin: AuthUser = {
      id: unverifiedId,
      email: "unverified-mod@ardia.test",
      name: "Unverified",
      role: "owner",
      emailVerified: false,
      isAnonymous: false,
      banned: false,
      analyticsOptIn: true,
      legacyInstallId: null,
    };
    expect(canReviewCommunityPlugin(unverifiedAdmin)).toBe(false);
    expect(canManageOfficialPlugin(unverifiedAdmin)).toBe(false);
    expect(canKillPlugin(unverifiedAdmin)).toBe(false);
    expect(canManageRoles(unverifiedAdmin)).toBe(false);
  });
});
