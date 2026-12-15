import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { createHmac, generateKeyPairSync, randomUUID } from "node:crypto";
import { gzipSync } from "node:zlib";
import { and, eq } from "drizzle-orm";
import { Elysia } from "elysia";
import { createAuth } from "../src/auth/index.ts";
import { loadConfig, type ServerConfig } from "../src/config.ts";
import { createPgliteDatabase, type DatabaseHandle } from "../src/db/client.ts";
import { runMigrations } from "../src/db/migrate.ts";
import {
  account as accountTable,
  catalogSnapshots,
  pluginArtifacts,
  pluginReleases,
  pluginRevocations,
  plugins as pluginsTable,
  user as userTable,
} from "../src/db/schema.ts";
import { OFFICIAL_BOOTSTRAP, seedOfficialMarketplace, type OfficialBootstrap } from "../src/db/seed.ts";
import {
  getLatestSnapshot,
  KEPT_SNAPSHOTS_PER_TIER,
  MAX_SIGNED_CATALOG_BYTES,
  OVERSIZE_RETRY_MS,
  rebuildCatalogSnapshot,
  SIGNED_RELEASES_PER_PLUGIN,
} from "../src/marketplace/catalog.ts";
import { CATALOG_SIGNATURE_HEADER, sha256Hex, verifyCatalogSignature } from "../src/marketplace/crypto.ts";
import {
  downloadAndHashArtifact,
  downloadAndInspectArtifact,
  inferPlatformFromAssetName,
  isNonPublicAddress,
  MAX_COMMUNITY_DOWNLOAD_BYTES,
  MAX_COMMUNITY_EXPANDED_BYTES,
  MAX_DOWNLOAD_BYTES,
  maxDownloadBytesForTier,
  maxExpandedBytesForTier,
  pinnedRequest,
  selectPlatformAssets,
  TarManifestReader,
  validateDownloadUrl,
  validatePublicDownloadUrl,
  type HostResolver,
  type PinnedTarget,
  manifestVersionOf,
} from "../src/marketplace/ingest.ts";
import { backgroundWebhookRunner, createMarketplaceRoutes, MAX_WEBHOOK_BODY_BYTES } from "../src/marketplace/routes.ts";
import { createMarketplaceUiRoutes } from "../src/marketplace/ui.ts";
import { compareVersions, isSemver, resolveCompatibleRelease } from "../src/marketplace/semver.ts";
import { createAuthRoutes } from "../src/routes/auth.ts";
import { pluginTarball, tarBytes, tarGz } from "./tarball.ts";

function extractCookies(response: Response): string {
  const getSetCookie = (response.headers as unknown as { getSetCookie?: () => string[] }).getSetCookie;
  const raw = getSetCookie ? getSetCookie.call(response.headers) : [response.headers.get("set-cookie") ?? ""];
  return raw
    .filter(Boolean)
    .map((line) => line.split(";")[0])
    .join("; ");
}

type TestApp = { handle(request: Request): Promise<Response> };

async function reqJson(
  app: TestApp,
  path: string,
  opts: { method?: string; cookie?: string; headers?: Record<string, string>; body?: unknown } = {},
) {
  const headers: Record<string, string> = { ...(opts.headers ?? {}) };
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

const PUBLIC_IP = "93.184.216.34";
const PRIVATE_HOSTS: Record<string, string> = {
  "internal.attacker.example": "10.0.0.5",
  "rebind.attacker.example": "169.254.169.254",
  "mapped.attacker.example": "::ffff:a9fe:a9fe",
};

const testResolver: HostResolver = async (hostname) => {
  const privateAddress = PRIVATE_HOSTS[hostname];
  if (privateAddress) return [{ address: privateAddress, family: privateAddress.includes(":") ? 6 : 4 }];
  return [{ address: PUBLIC_IP, family: 4 }];
};

function manifestFor(slug: string, version: string, extra: Record<string, unknown> = {}) {
  return { manifest: 3, id: slug, version, ...extra };
}

function bytesFor(label: string) {
  return new TextEncoder().encode(`tarball:${label}`);
}

function tarballFor(slug: string, version: string, extra: Record<string, unknown> = {}) {
  return pluginTarball(slug, manifestFor(slug, version, extra));
}

describe("marketplace hardening", () => {
  let dbHandle: DatabaseHandle;
  let config: ServerConfig;
  let app: TestApp;
  let ownerCookie = "";
  let adminCookie = "";
  let memberCookie = "";
  let memberUserId = "";
  let otherMemberCookie = "";
  let otherMemberUserId = "";
  const fetchedUrls: string[] = [];

  const downloads = new Map<string, Uint8Array<ArrayBuffer>>();
  const manifests = new Map<string, Record<string, unknown>>();

  const fetcher = (async (input: string | URL | Request) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    fetchedUrls.push(url);
    const apiUrl = url.startsWith("https://api.github.com/") ? url.toLowerCase() : url;
    if (apiUrl === "https://api.github.com/repos/acme/owned-repo") {
      return Response.json({ full_name: "acme/owned-repo", owner: { id: 4242 } });
    }
    if (apiUrl === "https://api.github.com/repos/acme/multi") {
      return Response.json({ full_name: "acme/multi", owner: { id: 4242 } });
    }
    if (apiUrl === "https://api.github.com/repos/victim/popular") {
      return Response.json({ full_name: "victim/popular", owner: { id: 1 } });
    }
    const manifest = manifests.get(url);
    if (manifest) return Response.json(manifest);
    const bytes = downloads.get(url);
    if (bytes) return new Response(bytes, { status: 200 });
    return new Response("not found", { status: 404 });
  }) as typeof fetch;

  async function signUp(name: string, email: string, role: "owner" | "admin" | "member") {
    const res = await reqJson(app, "/api/auth/sign-up/email", {
      body: { name, email, password: "Password123!Password" },
    });
    expect(res.status).toBe(200);
    await dbHandle.db
      .update(userTable)
      .set({ role, emailVerified: true })
      .where(eq(userTable.email, email));
    const signIn = await reqJson(app, "/api/auth/sign-in/email", {
      body: { email, password: "Password123!Password" },
    });
    expect(signIn.status).toBe(200);
    const cookie = extractCookies(signIn.response);
    const me = await reqJson(app, "/api/me", { cookie });
    return { cookie, id: (me.json.user as { id: string }).id };
  }

  async function linkGitHub(userId: string, githubId: string) {
    await dbHandle.db.insert(accountTable).values({
      id: randomUUID(),
      accountId: githubId,
      providerId: "github",
      userId,
    });
  }

  async function submitDirect(slug: string, version: string, cookie: string, extra: Record<string, unknown> = {}) {
    const url = `https://downloads.acme.example/${slug}-${version}-macos-arm64.tar.gz`;
    downloads.set(url, tarballFor(slug, version));
    return reqJson(app, `/api/plugins/v1/plugins/${slug}/releases`, {
      cookie,
      body: {
        version,
        sourceType: "direct_url",
        manifest: manifestFor(slug, version),
        artifacts: [{ platform: "macos-arm64", file: `${slug}-${version}-macos-arm64.tar.gz`, downloadUrl: url }],
        ...extra,
      },
    });
  }

  function webhook(body: Record<string, unknown>, target: TestApp = app) {
    const raw = JSON.stringify(body);
    const sig = `sha256=${createHmac("sha256", config.githubWebhookSecret!).update(raw).digest("hex")}`;
    return target.handle(
      new Request("http://localhost:3000/api/plugins/v1/webhooks/github", {
        method: "POST",
        headers: { "content-type": "application/json", "x-github-event": "release", "x-hub-signature-256": sig },
        body: raw,
      }),
    );
  }

  beforeAll(async () => {
    dbHandle = await createPgliteDatabase();
    await runMigrations(dbHandle.sql);
    config = loadConfig({
      PORT: "3000",
      PUBLIC_URL: "http://localhost:3000",
      BETTER_AUTH_SECRET: "test-secret-0123456789abcdef0123456789abcdef",
      INTERNAL_AUTH_SECRET: "internal-secret-0123456789abcdef0123456789",
      MARKETPLACE_GITHUB_WEBHOOK_SECRET: "whsec-test-secret",
    });
    await seedOfficialMarketplace(dbHandle.db, {
      officialKey: config.officialKey,
      communityKey: config.communityKey,
    });
    const auth = createAuth(dbHandle.db, config);
    app = new Elysia()
      .use(createAuthRoutes({ db: dbHandle.db, auth, config }))
      .use(
        createMarketplaceRoutes({
          db: dbHandle.db,
          auth,
          config,
          fetcher,
          resolveHost: testResolver,
          submissionLimit: { max: 10_000, windowMs: 3_600_000 },
        }),
      )
      .use(createMarketplaceUiRoutes({ db: dbHandle.db, auth, config }));

    ({ cookie: ownerCookie } = await signUp("Owner", "owner@ardia.dev", "owner"));
    ({ cookie: adminCookie } = await signUp("Admin", "admin@ardia.dev", "admin"));
    ({ cookie: memberCookie, id: memberUserId } = await signUp("Dev", "dev@acme.example", "member"));
    ({ cookie: otherMemberCookie, id: otherMemberUserId } = await signUp("Other", "other@acme.example", "member"));
    await linkGitHub(memberUserId, "4242");
    await linkGitHub(otherMemberUserId, "9999");
  });

  afterAll(async () => {
    await dbHandle.close();
  });

  test("plugin and release submissions are limited per account, owners exempt", async () => {
    const limited = new Elysia().use(
      createMarketplaceRoutes({
        db: dbHandle.db,
        auth: createAuth(dbHandle.db, config),
        config,
        fetcher,
        resolveHost: testResolver,
        submissionLimit: { max: 2, windowMs: 3_600_000 },
      }),
    );
    const statuses: number[] = [];
    for (const slug of ["limit-a", "limit-b", "limit-c"]) {
      const created = await reqJson(limited, "/api/plugins/v1/plugins", {
        cookie: memberCookie,
        body: { slug, title: "Limited" },
      });
      statuses.push(created.status);
    }
    expect(statuses).toEqual([201, 201, 429]);
    const ownerCreate = await reqJson(limited, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "limit-owner", title: "Owner", blurb: "Owner plugin." },
    });
    expect(ownerCreate.status).not.toBe(429);
  });

  test("catalog signature header name is exported and served", async () => {
    expect(CATALOG_SIGNATURE_HEADER).toBe("x-ardia-catalog-signature");
    const res = await reqJson(app, "/api/plugins/v1/official/catalog.json");
    expect(res.status).toBe(200);
    const sig = res.response.headers.get(CATALOG_SIGNATURE_HEADER) ?? "";
    expect(verifyCatalogSignature(res.text, sig, config.officialKey.publicKeyPem)).toBe(true);
  });

  test("SSRF guard rejects mapped, NAT64, 6to4, ULA and DNS names resolving to private ranges", async () => {
    for (const blocked of [
      "https://[::ffff:a9fe:a9fe]/x.tar.gz",
      "https://[::ffff:169.254.169.254]/x.tar.gz",
      "https://[::ffff:7f00:1]/x.tar.gz",
      "https://[0:0:0:0:0:ffff:a00:1]/x.tar.gz",
      "https://[64:ff9b::a9fe:a9fe]/x.tar.gz",
      "https://[2002:a9fe:a9fe::1]/x.tar.gz",
      "https://[fd00::1]/x.tar.gz",
      "https://[fe80::1]/x.tar.gz",
      "https://[::1]/x.tar.gz",
      "https://100.64.0.1/x.tar.gz",
      "https://2852039166/x.tar.gz",
      "https://0xa9fea9fe/x.tar.gz",
    ]) {
      expect(() => validateDownloadUrl(blocked, false)).toThrow();
    }
    expect(isNonPublicAddress("2606:4700::1111")).toBe(false);
    expect(isNonPublicAddress("1.1.1.1")).toBe(false);
    for (const host of Object.keys(PRIVATE_HOSTS)) {
      await expect(
        validatePublicDownloadUrl(`https://${host}/x.tar.gz`, { allowInsecureTestUrls: false, resolveHost: testResolver }),
      ).rejects.toThrow();
    }
    await expect(
      validatePublicDownloadUrl("https://downloads.acme.example/x.tar.gz", {
        allowInsecureTestUrls: false,
        resolveHost: testResolver,
      }),
    ).resolves.toBeInstanceOf(URL);
    const failing: HostResolver = async () => {
      throw new Error("ENOTFOUND");
    };
    await expect(
      validatePublicDownloadUrl("https://nowhere.example/x.tar.gz", { allowInsecureTestUrls: false, resolveHost: failing }),
    ).rejects.toThrow();
  });

  test("redirects to hosts resolving privately are refused before fetching", async () => {
    const hops: string[] = [];
    const redirecting = (async (input: string | URL | Request) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
      hops.push(url);
      return new Response(null, { status: 302, headers: { location: "https://internal.attacker.example/meta" } });
    }) as typeof fetch;
    await expect(
      downloadAndHashArtifact("https://downloads.acme.example/a.tar.gz", {
        allowInsecureTestUrls: false,
        resolveHost: testResolver,
        fetcher: redirecting,
      }),
    ).rejects.toThrow(/private/);
    expect(hops).toEqual(["https://downloads.acme.example/a.tar.gz"]);
  });

  test("downloads stream with a byte cap and a timeout", async () => {
    const endless = (async () =>
      new Response(
        new ReadableStream<Uint8Array>({
          pull(controller) {
            controller.enqueue(new Uint8Array(1024));
          },
        }),
        { status: 200 },
      )) as unknown as typeof fetch;
    await expect(
      downloadAndHashArtifact("https://downloads.acme.example/big.tar.gz", {
        allowInsecureTestUrls: false,
        resolveHost: testResolver,
        fetcher: endless,
        maxBytes: 64 * 1024,
      }),
    ).rejects.toThrow(/limit/);

    const stalled = (async () =>
      new Response(
        new ReadableStream<Uint8Array>({
          start(controller) {
            controller.enqueue(new Uint8Array(8));
          },
        }),
        { status: 200 },
      )) as unknown as typeof fetch;
    await expect(
      downloadAndHashArtifact("https://downloads.acme.example/slow.tar.gz", {
        allowInsecureTestUrls: false,
        resolveHost: testResolver,
        fetcher: stalled,
        timeoutMs: 50,
      }),
    ).rejects.toThrow(/timed out/);

    const payload = bytesFor("ok");
    const ok = await downloadAndHashArtifact("https://downloads.acme.example/ok.tar.gz", {
      allowInsecureTestUrls: false,
      resolveHost: testResolver,
      fetcher: (async () => new Response(payload)) as unknown as typeof fetch,
    });
    expect(ok.sha256).toBe(sha256Hex(payload));
    expect(ok.sizeBytes).toBe(payload.byteLength);
  });

  test("platform inference requires an artifact suffix and dedupes by platform", () => {
    expect(inferPlatformFromAssetName("demo-1.0.0-macos-arm64.tar.gz")).toBe("macos-arm64");
    expect(inferPlatformFromAssetName("demo-1.0.0-macos-arm64.tar.gz.sha256")).toBeNull();
    expect(inferPlatformFromAssetName("demo-1.0.0-macos-arm64.tar.gz.sig")).toBeNull();
    expect(inferPlatformFromAssetName("demo-macos-arm64.zip")).toBeNull();
    const picked = selectPlatformAssets([
      { name: "demo-1.0.0-macos-arm64.tar.gz" },
      { name: "demo-1.0.0-macos-arm64.tar.gz.sha256" },
      { name: "demo-debug-1.0.0-macos-arm64.tar.gz" },
      { name: "demo-1.0.0-linux-x64.tar.gz" },
    ]);
    expect(picked.map((p) => [p.platform, p.asset.name])).toEqual([
      ["macos-arm64", "demo-1.0.0-macos-arm64.tar.gz"],
      ["linux-x64", "demo-1.0.0-linux-x64.tar.gz"],
    ]);
  });

  test("sourceRepo linking requires a GitHub account that owns the repo", async () => {
    const noProof = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: otherMemberCookie,
      body: { slug: "hijack", title: "Hijack", sourceRepo: "victim/popular" },
    });
    expect(noProof.status).toBe(403);

    const wrongOwner = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: otherMemberCookie,
      body: { slug: "hijack2", title: "Hijack", sourceRepo: "acme/owned-repo" },
    });
    expect(wrongOwner.status).toBe(403);

    const unlinkedAdmin = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: adminCookie,
      body: { slug: "hijack3", title: "Hijack", sourceRepo: "victim/popular" },
    });
    expect(unlinkedAdmin.status).toBe(403);

    const owned = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "owned-plugin", title: "Owned", sourceRepo: "acme/owned-repo" },
    });
    expect(owned.status).toBe(201);

    const ownerBypass = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "owner-linked", title: "Owner Linked", sourceRepo: "victim/popular" },
    });
    expect(ownerBypass.status).toBe(201);

    const noRepo = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: otherMemberCookie,
      body: { slug: "plain-plugin", title: "Plain" },
    });
    expect(noRepo.status).toBe(201);
  });

  test("releases require a manifest and enforce community tier rules", async () => {
    const created = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "rules-demo", title: "Rules Demo" },
    });
    expect(created.status).toBe(201);
    const url = "https://downloads.acme.example/rules-demo-1.0.0-macos-arm64.tar.gz";
    downloads.set(url, tarGz([{ path: "rules-demo/README.md", body: "no manifest" }]));
    const artifacts = [{ platform: "macos-arm64", file: "rules-demo-1.0.0-macos-arm64.tar.gz", downloadUrl: url }];

    const missing = await reqJson(app, "/api/plugins/v1/plugins/rules-demo/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", artifacts },
    });
    expect(missing.status).toBe(400);
    expect(String(missing.json.error)).toContain("rules-demo/plugin.json");
    downloads.set(url, tarballFor("rules-demo", "1.0.0"));

    for (const bad of [
      { contributes: { programs: [{ name: "x", claim: true }] } },
      { contributes: { programs: [{ name: "x", afterUpdate: ["run"] }] } },
      { programs: [{ name: "ardia" }] },
      { afterUpdate: ["run"] },
      { reservedPrograms: ["ardia"] },
      { official: true },
    ]) {
      const res = await reqJson(app, "/api/plugins/v1/plugins/rules-demo/releases", {
        cookie: memberCookie,
        body: { version: "1.0.0", manifest: manifestFor("rules-demo", "1.0.0", bad), artifacts },
      });
      expect(res.status).toBe(400);
    }

    const mismatch = await reqJson(app, "/api/plugins/v1/plugins/rules-demo/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", manifest: manifestFor("other-name", "1.0.0"), artifacts },
    });
    expect(mismatch.status).toBe(400);

    const ok = await reqJson(app, "/api/plugins/v1/plugins/rules-demo/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", manifest: manifestFor("rules-demo", "1.0.0"), artifacts },
    });
    expect(ok.status).toBe(201);

    const dupPlatform = await reqJson(app, "/api/plugins/v1/plugins/rules-demo/releases", {
      cookie: memberCookie,
      body: { version: "1.0.1", manifest: manifestFor("rules-demo", "1.0.1"), artifacts: [...artifacts, ...artifacts] },
    });
    expect(dupPlatform.status).toBe(400);
  });

  test("artifact URLs resolving to private addresses are refused before any fetch", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "ssrf-demo", title: "SSRF Demo" },
    });
    const before = fetchedUrls.length;
    const res = await reqJson(app, "/api/plugins/v1/plugins/ssrf-demo/releases", {
      cookie: memberCookie,
      body: {
        version: "1.0.0",
        manifest: manifestFor("ssrf-demo", "1.0.0"),
        artifacts: [
          { platform: "macos-arm64", file: "a.tar.gz", downloadUrl: "https://rebind.attacker.example/latest/meta-data" },
        ],
      },
    });
    expect(res.status).toBe(400);
    expect(res.json.artifacts).toBeUndefined();
    expect(fetchedUrls.slice(before)).toEqual([]);

    const anon = await reqJson(app, "/api/plugins/v1/plugins/ssrf-demo/releases", {
      body: { version: "1.0.0", manifest: manifestFor("ssrf-demo", "1.0.0"), artifacts: [] },
    });
    expect(anon.status).toBe(401);
  });

  test("review only transitions pending releases", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "review-demo", title: "Review" } });
    const v1 = await submitDirect("review-demo", "1.0.0", memberCookie);
    const v2 = await submitDirect("review-demo", "1.1.0", memberCookie);
    expect(v1.status).toBe(201);
    expect(v2.status).toBe(201);

    const approve = await reqJson(app, `/api/admin/plugins/review-demo/releases/${v1.json.releaseId}/review`, {
      cookie: adminCookie,
      body: { decision: "approve" },
    });
    expect(approve.status).toBe(200);
    const again = await reqJson(app, `/api/admin/plugins/review-demo/releases/${v1.json.releaseId}/review`, {
      cookie: adminCookie,
      body: { decision: "reject" },
    });
    expect(again.status).toBe(409);

    const reject = await reqJson(app, `/api/admin/plugins/review-demo/releases/${v2.json.releaseId}/review`, {
      cookie: adminCookie,
      body: { decision: "reject" },
    });
    expect(reject.status).toBe(200);
    const revive = await reqJson(app, `/api/admin/plugins/review-demo/releases/${v2.json.releaseId}/review`, {
      cookie: adminCookie,
      body: { decision: "approve" },
    });
    expect(revive.status).toBe(409);

    const sha = (v1.json.artifacts as { sha256: string }[])[0]!.sha256;
    const yank = await reqJson(app, "/api/admin/plugins/review-demo/revoke", {
      cookie: adminCookie,
      body: { sha256: sha, severity: "yank", reason: "bad build" },
    });
    expect(yank.status).toBe(200);
    const reapprove = await reqJson(app, `/api/admin/plugins/review-demo/releases/${v1.json.releaseId}/review`, {
      cookie: adminCookie,
      body: { decision: "approve" },
    });
    expect(reapprove.status).toBe(409);
  });

  test("revoke is scoped to the plugin in the path", async () => {
    const officialArtifacts = await dbHandle.db
      .select({ sha256: pluginArtifacts.sha256, releaseId: pluginArtifacts.releaseId, status: pluginReleases.status })
      .from(pluginArtifacts)
      .innerJoin(pluginReleases, eq(pluginArtifacts.releaseId, pluginReleases.id))
      .where(eq(pluginReleases.pluginSlug, "cli"));
    const target = officialArtifacts[0]!;
    expect(target.status).toBe("published");

    const crossPlugin = await reqJson(app, "/api/admin/plugins/review-demo/revoke", {
      cookie: adminCookie,
      body: { sha256: target.sha256, severity: "yank", reason: "cross plugin attempt" },
    });
    expect(crossPlugin.status).toBe(404);

    const after = await dbHandle.db.select().from(pluginReleases).where(eq(pluginReleases.id, target.releaseId));
    expect(after[0]!.status).toBe("published");

    const official = await reqJson(app, "/api/plugins/v1/official/catalog.json");
    expect((official.json.plugins as { name: string }[]).some((p) => p.name === "cli")).toBe(true);
  });

  test("catalog latest skips revoked artifacts", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "latest-demo", title: "Latest" } });
    const v1 = await submitDirect("latest-demo", "1.0.0", memberCookie);
    const v2 = await submitDirect("latest-demo", "2.0.0", memberCookie);
    for (const rel of [v1, v2]) {
      const res = await reqJson(app, `/api/admin/plugins/latest-demo/releases/${rel.json.releaseId}/review`, {
        cookie: adminCookie,
        body: { decision: "approve" },
      });
      expect(res.status).toBe(200);
    }
    const v2Sha = (v2.json.artifacts as { sha256: string }[])[0]!.sha256;
    await reqJson(app, "/api/admin/plugins/latest-demo/revoke", {
      cookie: ownerCookie,
      body: { sha256: v2Sha, severity: "kill", reason: "kill v2" },
    });
    await dbHandle.db
      .update(pluginReleases)
      .set({ status: "published" })
      .where(eq(pluginReleases.id, String(v2.json.releaseId)));
    await rebuildCatalogSnapshot(dbHandle.db, "community", config.communityKey);

    const catalog = await reqJson(app, "/api/plugins/v1/community/catalog.json");
    const entry = (catalog.json.plugins as { name: string; version: string; releases: { version: string }[]; artifacts: Record<string, { sha256: string }> }[]).find(
      (p) => p.name === "latest-demo",
    )!;
    expect(entry.version).toBe("1.0.0");
    expect(entry.artifacts["macos-arm64"]?.sha256).not.toBe(v2Sha);
    expect(entry.releases.map((r) => r.version)).toEqual(["1.0.0"]);
  });

  test("webhook ingestion validates manifests, URLs and per-plugin tag prefixes", async () => {
    for (const slug of ["multi-alpha", "multi-beta"]) {
      const res = await reqJson(app, "/api/plugins/v1/plugins", {
        cookie: memberCookie,
        body: { slug, title: slug, sourceRepo: "acme/multi" },
      });
      expect(res.status).toBe(201);
    }
    const alphaTar = "https://downloads.acme.example/multi-alpha-1.2.0-macos-arm64.tar.gz";
    downloads.set(alphaTar, tarballFor("multi-alpha", "1.2.0"));
    manifests.set("https://downloads.acme.example/multi-alpha-1.2.0/plugin.json", manifestFor("multi-alpha", "1.2.0"));

    const assets = [
      { name: "plugin.json", browser_download_url: "https://downloads.acme.example/multi-alpha-1.2.0/plugin.json" },
      { name: "multi-alpha-1.2.0-macos-arm64.tar.gz", browser_download_url: alphaTar },
      {
        name: "multi-alpha-1.2.0-macos-arm64.tar.gz.sha256",
        browser_download_url: "https://downloads.acme.example/multi-alpha-1.2.0-macos-arm64.tar.gz.sha256",
      },
    ];

    const bareTag = await webhook({
      action: "published",
      repository: { full_name: "acme/multi" },
      release: { tag_name: "v1.2.0", assets },
    });
    expect(((await bareTag.json()) as { ingested: string[] }).ingested).toEqual([]);

    const prefixed = await webhook({
      action: "published",
      repository: { full_name: "acme/multi" },
      release: { tag_name: "multi-alpha-v1.2.0", assets },
    });
    const prefixedData = (await prefixed.json()) as { ingested: string[] };
    expect(prefixedData.ingested).toEqual(["multi-alpha@1.2.0"]);
    const alphaRelease = await dbHandle.db
      .select()
      .from(pluginReleases)
      .where(and(eq(pluginReleases.pluginSlug, "multi-alpha"), eq(pluginReleases.version, "1.2.0")));
    const alphaArtifacts = await dbHandle.db
      .select()
      .from(pluginArtifacts)
      .where(eq(pluginArtifacts.releaseId, alphaRelease[0]!.id));
    expect(alphaArtifacts.map((a) => a.file)).toEqual(["multi-alpha-1.2.0-macos-arm64.tar.gz"]);

    manifests.set(
      "https://downloads.acme.example/multi-beta-1.0.0/plugin.json",
      manifestFor("multi-beta", "1.0.0", { contributes: { programs: [{ name: "x", claim: true }] } }),
    );
    const claimAttempt = await webhook({
      action: "published",
      repository: { full_name: "acme/multi" },
      release: {
        tag_name: "multi-beta-v1.0.0",
        assets: [
          { name: "plugin.json", browser_download_url: "https://downloads.acme.example/multi-beta-1.0.0/plugin.json" },
          { name: "multi-beta-1.0.0-macos-arm64.tar.gz", browser_download_url: alphaTar },
        ],
      },
    });
    const claimData = (await claimAttempt.json()) as { ingested: string[]; skipped: { slug: string }[] };
    expect(claimData.ingested).toEqual([]);
    expect(claimData.skipped.map((s) => s.slug)).toEqual(["multi-beta"]);

    manifests.set("https://downloads.acme.example/multi-beta-1.0.1/plugin.json", manifestFor("multi-beta", "1.0.1"));
    const digestToPrivate = await webhook({
      action: "published",
      repository: { full_name: "acme/multi" },
      release: {
        tag_name: "multi-beta-v1.0.1",
        assets: [
          { name: "plugin.json", browser_download_url: "https://downloads.acme.example/multi-beta-1.0.1/plugin.json" },
          {
            name: "multi-beta-1.0.1-macos-arm64.tar.gz",
            browser_download_url: "https://internal.attacker.example/multi-beta.tar.gz",
            digest: `sha256:${"a".repeat(64)}`,
            size: 10,
          },
        ],
      },
    });
    const digestData = (await digestToPrivate.json()) as { ingested: string[]; skipped: { slug: string }[] };
    expect(digestData.ingested).toEqual([]);
    expect(digestData.skipped.map((s) => s.slug)).toEqual(["multi-beta"]);

    const noManifest = await webhook({
      action: "published",
      repository: { full_name: "acme/owned-repo" },
      release: {
        tag_name: "v3.0.0",
        assets: [{ name: "owned-plugin-3.0.0-macos-arm64.tar.gz", browser_download_url: alphaTar }],
      },
    });
    const noManifestData = (await noManifest.json()) as { ingested: string[] };
    expect(noManifestData.ingested).toEqual([]);
    const orphan = await dbHandle.db.select().from(pluginReleases).where(eq(pluginReleases.pluginSlug, "owned-plugin"));
    expect(orphan).toEqual([]);
  });

  test("catalog snapshots rebuild near expiry and concurrent rebuilds get distinct seqs", async () => {
    const initial = await getLatestSnapshot(dbHandle.db, "official", config.officialKey);
    const nearlyExpired = new Date(Date.now() + 24 * 60 * 60 * 1000);
    await dbHandle.db
      .update(catalogSnapshots)
      .set({ expiresAt: nearlyExpired })
      .where(eq(catalogSnapshots.id, initial.id));
    const refreshed = await getLatestSnapshot(dbHandle.db, "official", config.officialKey);
    expect(refreshed.seq).toBe(initial.seq + 1);
    expect(refreshed.expiresAt.getTime()).toBeGreaterThan(nearlyExpired.getTime());
    const stable = await getLatestSnapshot(dbHandle.db, "official", config.officialKey);
    expect(stable.seq).toBe(refreshed.seq);

    const results = await Promise.all(
      Array.from({ length: 5 }, () => rebuildCatalogSnapshot(dbHandle.db, "official", config.officialKey)),
    );
    const seqs = results.map((r) => r.seq).sort((a, b) => a - b);
    expect(new Set(seqs).size).toBe(5);
    expect(seqs[0]).toBe(refreshed.seq + 1);
  });

  test("tier rules run on the plugin.json inside each downloaded tarball, not only on the typed manifest", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "tar-rules", title: "Tar Rules" } });
    const url = "https://downloads.acme.example/tar-rules-1.0.0-macos-arm64.tar.gz";
    const artifacts = [{ platform: "macos-arm64", file: "tar-rules-1.0.0-macos-arm64.tar.gz", downloadUrl: url }];

    downloads.set(url, tarballFor("tar-rules", "1.0.0", { contributes: { programs: [{ name: "x", claim: true }] } }));
    const smuggled = await reqJson(app, "/api/plugins/v1/plugins/tar-rules/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", manifest: manifestFor("tar-rules", "1.0.0"), artifacts },
    });
    expect(smuggled.status).toBe(400);
    const tarOnly = await reqJson(app, "/api/plugins/v1/plugins/tar-rules/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", artifacts },
    });
    expect(tarOnly.status).toBe(400);
    expect(String(tarOnly.json.error)).toContain("claim");

    downloads.set(url, tarballFor("tar-rules", "2.0.0"));
    const wrongVersion = await reqJson(app, "/api/plugins/v1/plugins/tar-rules/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", artifacts },
    });
    expect(wrongVersion.status).toBe(400);

    downloads.set(url, tarballFor("tar-rules", "1.0.0"));
    const disagreeing = await reqJson(app, "/api/plugins/v1/plugins/tar-rules/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", manifest: manifestFor("tar-rules", "1.0.0", { title: "typed" }), artifacts },
    });
    expect(disagreeing.status).toBe(400);
    expect(String(disagreeing.json.error)).toContain("does not match");

    const tarballSha = sha256Hex(downloads.get(url)!);
    const before = fetchedUrls.length;
    const pinnedOnly = await reqJson(app, "/api/plugins/v1/plugins/tar-rules/releases", {
      cookie: memberCookie,
      body: { version: "1.0.0", artifacts: [{ ...artifacts[0], sha256: tarballSha, sizeBytes: 1 }] },
    });
    expect(pinnedOnly.status).toBe(201);
    expect(fetchedUrls.slice(before)).toContain(url);
    expect((pinnedOnly.json.artifacts as { sizeBytes: number }[])[0]!.sizeBytes).toBe(downloads.get(url)!.byteLength);

    const installerUrl = "https://downloads.acme.example/tar-rules-install.sh";
    downloads.set(installerUrl, bytesFor("installer"));
    const installer = await reqJson(app, "/api/plugins/v1/plugins/tar-rules/releases", {
      cookie: memberCookie,
      body: {
        version: "1.0.1",
        artifacts: [{ platform: "installer", file: "install.sh", downloadUrl: installerUrl }],
      },
    });
    expect(installer.status).toBe(400);
  });

  test("manifestVersion follows the manifest's own field, and community releases must be manifest 3", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "legacy-manifest", title: "Legacy" } });
    const url = "https://downloads.acme.example/legacy-manifest-1.0.0-macos-arm64.tar.gz";
    downloads.set(url, pluginTarball("legacy-manifest", { name: "legacy-manifest", version: "1.0.0" }));
    const res = await reqJson(app, "/api/plugins/v1/plugins/legacy-manifest/releases", {
      cookie: memberCookie,
      body: {
        version: "1.0.0",
        manifestVersion: 3,
        artifacts: [{ platform: "macos-arm64", file: "legacy-manifest-1.0.0-macos-arm64.tar.gz", downloadUrl: url }],
      },
    });
    expect(res.status).toBe(400);
    expect(String(res.json.error)).toContain("manifest 3");
    expect(manifestVersionOf({ name: "legacy-manifest", version: "1.0.0" })).toBe(0);
    expect(manifestVersionOf({ manifest: 2 })).toBe(2);
  });

  test("webhook ingests from the tarball manifest without a plugin.json asset and matches repos case-insensitively", async () => {
    const tarUrl = "https://downloads.acme.example/multi-alpha-1.3.0-macos-arm64.tar.gz";
    downloads.set(tarUrl, pluginTarball("multi-alpha", { manifest: 3, id: "multi-alpha", version: "1.3.0" }));
    const res = await webhook({
      action: "published",
      repository: { full_name: "ACME/Multi" },
      release: {
        tag_name: "multi-alpha-v1.3.0",
        assets: [{ name: "multi-alpha-1.3.0-macos-arm64.tar.gz", browser_download_url: tarUrl, digest: `sha256:${"b".repeat(64)}` }],
      },
    });
    const data = (await res.json()) as { ingested: string[]; skipped: { reason: string }[] };
    expect(data.skipped.map((s) => s.reason).join(" ")).toContain("SHA-256");
    expect(data.ingested).toEqual([]);

    const ok = await webhook({
      action: "published",
      repository: { full_name: "ACME/Multi" },
      release: {
        tag_name: "multi-alpha-v1.3.0",
        assets: [
          {
            name: "multi-alpha-1.3.0-macos-arm64.tar.gz",
            browser_download_url: tarUrl,
            digest: `sha256:${sha256Hex(downloads.get(tarUrl)!)}`,
          },
        ],
      },
    });
    const okData = (await ok.json()) as { ingested: string[] };
    expect(okData.ingested).toEqual(["multi-alpha@1.3.0"]);
    const row = await dbHandle.db
      .select()
      .from(pluginReleases)
      .where(and(eq(pluginReleases.pluginSlug, "multi-alpha"), eq(pluginReleases.version, "1.3.0")));
    expect(row[0]!.manifestVersion).toBe(3);

    const mixedCase = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "case-repo", title: "Case", sourceRepo: "Victim/Popular" },
    });
    expect(mixedCase.status).toBe(201);
    const detail = await reqJson(app, "/api/plugins/v1/plugins/case-repo");
    expect((detail.json.plugin as { sourceRepo: string }).sourceRepo).toBe("victim/popular");
  });

  test("tar reader walks entries exactly like the client: inside <slug>/, portable names, files and folders only", () => {
    const readBytes = (bytes: Uint8Array) => {
      const reader = new TarManifestReader("kit");
      for (let at = 0; at < bytes.length; at += 37) reader.push(bytes.subarray(at, at + 37));
      return new TextDecoder().decode(reader.finish());
    };
    const read = (files: Parameters<typeof tarBytes>[0]) => readBytes(tarBytes(files));
    const manifest = { path: "kit/plugin.json", body: "{}" };
    expect(read([{ path: "kit/plugin.json", body: '{"a":1}', pax: true }])).toBe('{"a":1}');
    expect(read([{ path: "kit/", kind: "dir" }, { path: "kit/x", body: "y".repeat(700) }, manifest])).toBe("{}");
    expect(read([{ path: "kit/a/b/c", body: "deep" }, manifest])).toBe("{}");
    expect(() => read([{ path: "plugin.json", body: "{}" }])).toThrow(/isn't inside kit\//);
    expect(() => read([{ path: "kit/README", body: "no manifest" }])).toThrow(/no kit\/plugin.json/);
    expect(() => read([manifest, manifest])).toThrow(/twice/);
    expect(() => read([{ path: "kit/", kind: "dir" }, { path: "kit/", kind: "dir" }, manifest])).toThrow(/twice/);
    for (const outside of ["./kit/plugin.json", "other/x", "kit/../x", "kit/./x", "kit//x", "/kit/x", "kitten/x"]) {
      expect(() => read([{ path: outside, body: "x" }, manifest])).toThrow(/isn't inside kit\//);
    }
    for (const unportable of ["kit/a:b", "kit/a\\b", "kit/CON.txt", "kit/lpt1", "kit/trailing.", "kit/trailing ", "kit/tab\tname"]) {
      expect(() => read([{ path: unportable, body: "x" }, manifest])).toThrow(/isn't inside kit\//);
    }
    expect(() => read([{ path: `kit/${Array.from({ length: 32 }, () => "d").join("/")}`, body: "x" }, manifest])).toThrow(
      /folders deep/,
    );
    expect(() => read([{ path: "kit/__pycache__/x.pyc", body: "x" }, manifest])).toThrow(/keeps for itself/);
    expect(() => read([{ path: "kit/.leases", body: "x" }, manifest])).toThrow(/keeps for itself/);
    expect(() => read([{ path: "kit/a", body: "x" }, { path: "kit/a/b", body: "y" }, manifest])).toThrow(/both a file and a folder/);
    for (const kind of ["1", "2", "3", "4", "6", "7", "g", "L", "K", "S"]) {
      expect(() => read([{ path: "kit/odd", kind }, manifest])).toThrow(/link or a special file/);
    }
    expect(() => read([manifest, { path: "kit/plugin.json", kind: "dir" }])).toThrow(/twice/);
    expect(() => read([{ path: "kit/plugin.json", kind: "2" }])).toThrow(/link or a special file/);
    expect(() => read([{ path: "kit/x", body: "x", paxRecords: ["linkpath=/etc/passwd"] }, manifest])).toThrow(/extended header/);
  });

  test("the gzip scanner refuses trailing data, a second member and a bad checksum", async () => {
    const tarball = pluginTarball("kit", manifestFor("kit", "1.0.0"));
    const inspect = (bytes: Uint8Array) =>
      downloadAndInspectArtifact("https://downloads.acme.example/kit.tar.gz", {
        allowInsecureTestUrls: false,
        resolveHost: testResolver,
        pluginSlug: "kit",
        fetcher: (async () => new Response(bytes as Uint8Array<ArrayBuffer>)) as unknown as typeof fetch,
      });
    expect((await inspect(tarball)).manifest.id).toBe("kit");
    await expect(inspect(new Uint8Array([...tarball, 0, 0, 0, 0]))).rejects.toThrow(/data after its archive/);
    await expect(inspect(new Uint8Array([...tarball, ...gzipSync(new Uint8Array(16))]))).rejects.toThrow(/data after its archive/);
    await expect(inspect(tarball.subarray(0, tarball.length - 3))).rejects.toThrow(/ends too soon/);
    const flipped = new Uint8Array(tarball);
    flipped[flipped.length - 8]! ^= 0xff;
    await expect(inspect(flipped)).rejects.toThrow(/damaged/);
    await expect(inspect(new Uint8Array(tarBytes([{ path: "kit/plugin.json", body: "{}" }])))).rejects.toThrow(/isn't a gzip file/);
  });

  test("each download hop is pinned to the address its own DNS check approved", async () => {
    const resolver: HostResolver = async (hostname) =>
      hostname === "cdn.acme.example" ? [{ address: "203.0.114.9", family: 4 }] : [{ address: PUBLIC_IP, family: 4 }];
    const seen: PinnedTarget[] = [];
    const payload = bytesFor("pinned");
    await downloadAndHashArtifact("https://downloads.acme.example/a.tar.gz", {
      allowInsecureTestUrls: false,
      resolveHost: resolver,
      pinnedFetcher: async (target) => {
        seen.push(target);
        return seen.length === 1
          ? new Response(null, { status: 302, headers: { location: "https://cdn.acme.example:8443/b.tar.gz" } })
          : new Response(payload);
      },
    });
    expect(seen.map((t) => [t.url.toString(), t.address?.address])).toEqual([
      ["https://downloads.acme.example/a.tar.gz", PUBLIC_IP],
      ["https://cdn.acme.example:8443/b.tar.gz", "203.0.114.9"],
    ]);
    expect(pinnedRequest(seen[1]!)).toEqual({
      url: "https://203.0.114.9:8443/b.tar.gz",
      headers: { host: "cdn.acme.example:8443" },
      tls: { serverName: "cdn.acme.example" },
    });
    expect(
      pinnedRequest({ url: new URL("https://v6.acme.example/x"), address: { address: "2606:4700::1111", family: 6 } }).url,
    ).toBe("https://[2606:4700::1111]/x");
    expect(pinnedRequest({ url: new URL("https://93.184.216.34/x"), address: null })).toEqual({
      url: "https://93.184.216.34/x",
      headers: {},
      tls: null,
    });
  });

  test("official plugins enforce the official-plugins.py pin rules", async () => {
    const noBlurb = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "kit-noblurb", tier: "official", title: "Kit" },
    });
    expect(noBlurb.status).toBe(400);
    const dupReserved = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "kit-dup", tier: "official", title: "Kit", blurb: "Kit", reservedPrograms: ["kit", "kit"] },
    });
    expect(dupReserved.status).toBe(400);
    const stolenReserved = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "kit-steal", tier: "official", title: "Kit", blurb: "Kit", reservedPrograms: ["ardia"] },
    });
    expect(stolenReserved.status).toBe(400);
    const badExample = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "kit-example", tier: "official", title: "Kit", blurb: "Kit", example: "kit\nrun" },
    });
    expect(badExample.status).toBe(400);
    const created = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: ownerCookie,
      body: { slug: "kit", tier: "official", title: "Kit", blurb: "A kit.", reservedPrograms: ["kit"] },
    });
    expect(created.status).toBe(201);

    const tar = "https://downloads.acme.example/kit-1.0.0-macos-arm64.tar.gz";
    downloads.set(tar, tarballFor("kit", "1.0.0"));
    const base = {
      version: "1.0.0",
      sourceType: "direct_url",
      artifacts: [{ platform: "macos-arm64", file: "kit-1.0.0-macos-arm64.tar.gz", downloadUrl: tar }],
    };
    expect((await reqJson(app, "/api/plugins/v1/plugins/kit/releases", { cookie: ownerCookie, body: { ...base, version: "1.0.0-rc1" } })).status).toBe(400);
    expect(
      (await reqJson(app, "/api/plugins/v1/plugins/kit/releases", { cookie: ownerCookie, body: { ...base, releaseUrl: "https://downloads.acme.example/kit" } }))
        .status,
    ).toBe(400);
    expect(
      (
        await reqJson(app, "/api/plugins/v1/plugins/kit/releases", {
          cookie: ownerCookie,
          body: { ...base, artifacts: [{ ...base.artifacts[0], file: "kit 1.0.0.tar.gz" }] },
        })
      ).status,
    ).toBe(400);
    const published = await reqJson(app, "/api/plugins/v1/plugins/kit/releases", {
      cookie: ownerCookie,
      body: { ...base, releaseUrl: "https://github.com/ardia-browser/plugins/releases/tag/kit-v1.0.0" },
    });
    expect(published.status).toBe(201);
    const catalog = await reqJson(app, "/api/plugins/v1/official/catalog.json");
    const kit = (catalog.json.plugins as { name: string; release: string | null }[]).find((p) => p.name === "kit")!;
    expect(kit.release).toBe("https://github.com/ardia-browser/plugins/releases/download/kit-v1.0.0");
  });

  test("official trusted list keeps every published artifact, and shared revocations only yank fully revoked releases", async () => {
    const installerUrl = "https://downloads.acme.example/kit-install.sh";
    const installerSha = sha256Hex(bytesFor("kit-installer"));
    downloads.set(installerUrl, bytesFor("kit-installer"));
    const shas: Record<string, string> = {};
    const releaseIds: Record<string, string> = {};
    for (const version of ["2.0.0", "3.0.0"]) {
      const tar = `https://downloads.acme.example/kit-${version}-macos-arm64.tar.gz`;
      downloads.set(tar, tarballFor("kit", version));
      shas[version] = sha256Hex(downloads.get(tar)!);
      const res = await reqJson(app, "/api/plugins/v1/plugins/kit/releases", {
        cookie: ownerCookie,
        body: {
          version,
          manifest: manifestFor("kit", version),
          artifacts: [
            { platform: "macos-arm64", file: `kit-${version}-macos-arm64.tar.gz`, downloadUrl: tar, sha256: shas[version] },
            { platform: "installer", file: "install.sh", downloadUrl: installerUrl, sha256: installerSha },
          ],
        },
      });
      expect(res.status).toBe(201);
      releaseIds[version] = String(res.json.releaseId);
    }
    const v1 = await dbHandle.db
      .select({ sha256: pluginArtifacts.sha256 })
      .from(pluginArtifacts)
      .innerJoin(pluginReleases, eq(pluginArtifacts.releaseId, pluginReleases.id))
      .where(and(eq(pluginReleases.pluginSlug, "kit"), eq(pluginReleases.version, "1.0.0")));

    const trustedOf = async () => {
      const catalog = await reqJson(app, "/api/plugins/v1/official/catalog.json");
      const kit = (catalog.json.plugins as { name: string; version: string; trusted?: { artifacts: string[] } }[]).find(
        (p) => p.name === "kit",
      )!;
      return { kit, trusted: kit.trusted?.artifacts ?? [] };
    };
    const { kit, trusted } = await trustedOf();
    expect(kit.version).toBe("3.0.0");
    for (const sha of [v1[0]!.sha256, shas["2.0.0"]!, shas["3.0.0"]!, installerSha]) expect(trusted).toContain(sha);
    expect(new Set(trusted).size).toBe(trusted.length);

    const yankInstaller = await reqJson(app, "/api/admin/plugins/kit/revoke", {
      cookie: ownerCookie,
      body: { sha256: installerSha, severity: "yank", reason: "bad installer" },
    });
    expect(yankInstaller.status).toBe(200);
    const statuses = async () =>
      Object.fromEntries(
        (await dbHandle.db.select().from(pluginReleases).where(eq(pluginReleases.pluginSlug, "kit"))).map((r) => [r.version, r.status]),
      );
    expect(await statuses()).toEqual({ "1.0.0": "published", "2.0.0": "published", "3.0.0": "published" });
    expect((await trustedOf()).trusted).not.toContain(installerSha);

    const killV2 = await reqJson(app, "/api/admin/plugins/kit/revoke", {
      cookie: ownerCookie,
      body: { sha256: shas["2.0.0"], severity: "kill", reason: "bad v2" },
    });
    expect(killV2.status).toBe(200);
    expect(await statuses()).toEqual({ "1.0.0": "published", "2.0.0": "killed", "3.0.0": "published" });
  });

  test("an existing kill cannot be downgraded by an admin", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "kill-demo", title: "Kill" } });
    const rel = await submitDirect("kill-demo", "1.0.0", memberCookie);
    const sha = (rel.json.artifacts as { sha256: string }[])[0]!.sha256;
    expect(
      (await reqJson(app, "/api/admin/plugins/kill-demo/revoke", { cookie: ownerCookie, body: { sha256: sha, severity: "kill", reason: "kill it" } }))
        .status,
    ).toBe(200);
    const downgrade = await reqJson(app, "/api/admin/plugins/kill-demo/revoke", {
      cookie: adminCookie,
      body: { sha256: sha, severity: "yank", reason: "soften it" },
    });
    expect(downgrade.status).toBe(403);
    const rows = await dbHandle.db.select().from(pluginRevocations).where(eq(pluginRevocations.sha256, sha));
    expect(rows.map((r) => r.severity)).toEqual(["kill"]);
  });

  test("signed payload drops changelogs, keeps the newest releases and refuses to sign over 4 MB", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "many-releases", title: "Many" } });
    for (let minor = 0; minor < SIGNED_RELEASES_PER_PLUGIN + 2; minor += 1) {
      const rel = await submitDirect("many-releases", `1.${minor}.0`, memberCookie, { changelog: `notes ${minor}` });
      expect(rel.status).toBe(201);
      const approved = await reqJson(app, `/api/admin/plugins/many-releases/releases/${rel.json.releaseId}/review`, {
        cookie: adminCookie,
        body: { decision: "approve" },
      });
      expect(approved.status).toBe(200);
    }
    const catalog = await reqJson(app, "/api/plugins/v1/community/catalog.json");
    const entry = (catalog.json.plugins as { name: string; releases: Record<string, unknown>[] }[]).find((p) => p.name === "many-releases")!;
    expect(entry.releases.length).toBe(SIGNED_RELEASES_PER_PLUGIN);
    expect(entry.releases[0]!.version).toBe(`1.${SIGNED_RELEASES_PER_PLUGIN + 1}.0`);
    expect(entry.releases.every((r) => !("changelog" in r))).toBe(true);
    const detail = await reqJson(app, "/api/plugins/v1/plugins/many-releases");
    expect((detail.json.releases as unknown[]).length).toBe(SIGNED_RELEASES_PER_PLUGIN + 2);

    const kept = await dbHandle.db.select().from(catalogSnapshots).where(eq(catalogSnapshots.tier, "community"));
    expect(kept.length).toBeLessThanOrEqual(KEPT_SNAPSHOTS_PER_TIER);

  });

  test("an over-cap catalog fails approve and revoke with a rollback, and GETs back off instead of re-signing", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "cap-demo", title: "Cap" } });
    const pending = await submitDirect("cap-demo", "1.0.0", memberCookie);
    expect(pending.status).toBe(201);
    const published = await submitDirect("cap-demo", "1.1.0", memberCookie);
    expect(
      (
        await reqJson(app, `/api/admin/plugins/cap-demo/releases/${published.json.releaseId}/review`, {
          cookie: adminCookie,
          body: { decision: "approve" },
        })
      ).status,
    ).toBe(200);
    const publishedSha = (published.json.artifacts as { sha256: string }[])[0]!.sha256;
    const before = await getLatestSnapshot(dbHandle.db, "community", config.communityKey);
    await dbHandle.db.insert(pluginsTable).values({
      slug: "huge-soon",
      tier: "community",
      title: "Huge",
      blurb: "x".repeat(MAX_SIGNED_CATALOG_BYTES + 1),
      experiment: "huge",
      comingSoon: true,
    });
    try {
      await expect(rebuildCatalogSnapshot(dbHandle.db, "community", config.communityKey)).rejects.toThrow(/byte limit/);

      const approve = await reqJson(app, `/api/admin/plugins/cap-demo/releases/${pending.json.releaseId}/review`, {
        cookie: adminCookie,
        body: { decision: "approve" },
      });
      expect(approve.status).toBe(500);
      const pendingRow = await dbHandle.db.select().from(pluginReleases).where(eq(pluginReleases.id, String(pending.json.releaseId)));
      expect(pendingRow[0]!.status).toBe("pending_review");

      const revoke = await reqJson(app, "/api/admin/plugins/cap-demo/revoke", {
        cookie: adminCookie,
        body: { sha256: publishedSha, severity: "yank", reason: "over cap" },
      });
      expect(revoke.status).toBe(500);
      expect(await dbHandle.db.select().from(pluginRevocations).where(eq(pluginRevocations.sha256, publishedSha))).toEqual([]);
      const publishedRow = await dbHandle.db.select().from(pluginReleases).where(eq(pluginReleases.id, String(published.json.releaseId)));
      expect(publishedRow[0]!.status).toBe("published");

      const start = new Date();
      await dbHandle.db
        .update(catalogSnapshots)
        .set({ expiresAt: new Date(start.getTime() + 24 * 60 * 60 * 1000) })
        .where(eq(catalogSnapshots.id, before.id));
      const stale = await getLatestSnapshot(dbHandle.db, "community", config.communityKey, start);
      expect(stale.seq).toBe(before.seq);
      await dbHandle.db.delete(pluginsTable).where(eq(pluginsTable.slug, "huge-soon"));
      const backedOff = await getLatestSnapshot(
        dbHandle.db,
        "community",
        config.communityKey,
        new Date(start.getTime() + OVERSIZE_RETRY_MS - 1),
      );
      expect(backedOff.seq).toBe(before.seq);
      const retried = await getLatestSnapshot(
        dbHandle.db,
        "community",
        config.communityKey,
        new Date(start.getTime() + OVERSIZE_RETRY_MS + 1),
      );
      expect(retried.seq).toBe(before.seq + 1);
    } finally {
      await dbHandle.db.delete(pluginsTable).where(eq(pluginsTable.slug, "huge-soon"));
    }
  });

  test("snapshots signed by another key are rebuilt with the current key", async () => {
    const { publicKey, privateKey } = generateKeyPairSync("ed25519");
    const rotated = {
      keyId: "official-rotated",
      privateKeyPem: privateKey.export({ type: "pkcs8", format: "pem" }).toString(),
      publicKeyPem: publicKey.export({ type: "spki", format: "pem" }).toString(),
    };
    const current = await getLatestSnapshot(dbHandle.db, "official", config.officialKey);
    const afterRotation = await getLatestSnapshot(dbHandle.db, "official", rotated);
    expect(afterRotation.seq).toBe(current.seq + 1);
    expect(afterRotation.keyId).toBe("official-rotated");
    expect(verifyCatalogSignature(afterRotation.payloadJson, afterRotation.signature, rotated.publicKeyPem)).toBe(true);

    const sameIdOtherKey = { ...config.officialKey, keyId: "official-rotated" };
    const resigned = await getLatestSnapshot(dbHandle.db, "official", sameIdOtherKey);
    expect(resigned.seq).toBe(afterRotation.seq + 1);
    expect(verifyCatalogSignature(resigned.payloadJson, resigned.signature, config.officialKey.publicKeyPem)).toBe(true);
    const back = await getLatestSnapshot(dbHandle.db, "official", config.officialKey);
    expect(back.keyId).toBe(config.officialKey.keyId);
    expect(back.seq).toBe(resigned.seq + 1);
  });

  test("downloads ask for identity encoding and refuse any compressed transfer", async () => {
    const seenInit: RequestInit[] = [];
    const payload = pluginTarball("kit", manifestFor("kit", "1.0.0"));
    const encoded = (encoding: string | null) => async (_target: PinnedTarget, init: RequestInit) => {
      seenInit.push(init);
      return new Response(payload, { headers: encoding ? { "content-encoding": encoding } : {} });
    };
    for (const encoding of ["gzip", "br", "deflate"]) {
      await expect(
        downloadAndHashArtifact("https://downloads.acme.example/kit.tar.gz", {
          allowInsecureTestUrls: false,
          resolveHost: testResolver,
          pinnedFetcher: encoded(encoding),
        }),
      ).rejects.toThrow(/content-encoding/);
    }
    const ok = await downloadAndHashArtifact("https://downloads.acme.example/kit.tar.gz", {
      allowInsecureTestUrls: false,
      resolveHost: testResolver,
      pinnedFetcher: encoded("identity"),
    });
    expect(ok.sha256).toBe(sha256Hex(payload));
    expect(seenInit.every((init) => (init.headers as Record<string, string>)["accept-encoding"] === "identity")).toBe(true);
    expect(seenInit.every((init) => (init as { decompress?: boolean }).decompress === false)).toBe(true);
  });

  test("a pinned download tries every approved address, IPv4 first, and falls through on connection errors", async () => {
    const resolver: HostResolver = async () => [
      { address: "2606:4700::1111", family: 6 },
      { address: "203.0.114.9", family: 4 },
      { address: PUBLIC_IP, family: 4 },
    ];
    const tried: string[] = [];
    const payload = bytesFor("fallthrough");
    const result = await downloadAndHashArtifact("https://downloads.acme.example/a.tar.gz", {
      allowInsecureTestUrls: false,
      resolveHost: resolver,
      pinnedFetcher: async (target) => {
        tried.push(target.address!.address);
        if (target.address!.address !== "2606:4700::1111") throw new Error("ECONNREFUSED");
        return new Response(payload);
      },
    });
    expect(tried).toEqual(["203.0.114.9", PUBLIC_IP, "2606:4700::1111"]);
    expect(result.sha256).toBe(sha256Hex(payload));
    await expect(
      downloadAndHashArtifact("https://downloads.acme.example/a.tar.gz", {
        allowInsecureTestUrls: false,
        resolveHost: resolver,
        pinnedFetcher: async () => {
          throw new Error("ECONNREFUSED");
        },
      }),
    ).rejects.toThrow(/ECONNREFUSED/);
  });

  test("manifest identity mirrors the client: manifest 3 needs id, older manifests need name", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "ident-demo", title: "Ident" } });
    const url = "https://downloads.acme.example/ident-demo-1.0.0-macos-arm64.tar.gz";
    const artifacts = [{ platform: "macos-arm64", file: "ident-demo-1.0.0-macos-arm64.tar.gz", downloadUrl: url }];
    const submit = async (manifest: Record<string, unknown>) => {
      downloads.set(url, pluginTarball("ident-demo", manifest));
      return reqJson(app, "/api/plugins/v1/plugins/ident-demo/releases", {
        cookie: memberCookie,
        body: { version: "1.0.0", artifacts },
      });
    };
    expect((await submit({ manifest: 3, name: "ident-demo", version: "1.0.0" })).status).toBe(400);
    expect((await submit({ manifest: 3, id: "other", name: "ident-demo", version: "1.0.0" })).status).toBe(400);
    expect((await submit({ manifest: 2, id: "ident-demo", version: "1.0.0" })).status).toBe(400);
    expect((await submit({ manifest: 3, id: "ident-demo", name: "Ident Demo", version: "1.0.0" })).status).toBe(201);
  });

  test("community releases ignore non-folder assets instead of refusing the release", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "owned-extra", title: "Extra", sourceRepo: "acme/owned-repo" },
    });
    const tarUrl = "https://downloads.acme.example/owned-extra-2.0.0-macos-arm64.tar.gz";
    downloads.set(tarUrl, tarballFor("owned-extra", "2.0.0"));
    const res = await webhook({
      action: "published",
      repository: { full_name: "acme/owned-repo" },
      release: {
        tag_name: "owned-extra-v2.0.0",
        assets: [
          { name: "install.sh", browser_download_url: "https://downloads.acme.example/install.sh" },
          { name: "ardia-cli-linux-x64.tar.gz", browser_download_url: "https://downloads.acme.example/standalone.tar.gz" },
          { name: "owned-extra-2.0.0-macos-arm64.tar.gz", browser_download_url: tarUrl },
        ],
      },
    });
    const data = (await res.json()) as { ingested: string[]; skipped: { reason: string }[] };
    expect(data.skipped).toEqual([]);
    expect(data.ingested).toContain("owned-extra@2.0.0");
    const rows = await dbHandle.db
      .select({ platform: pluginArtifacts.platform })
      .from(pluginArtifacts)
      .innerJoin(pluginReleases, eq(pluginArtifacts.releaseId, pluginReleases.id))
      .where(eq(pluginReleases.pluginSlug, "owned-extra"));
    expect(rows.map((row) => row.platform)).toEqual(["macos-arm64"]);
  });

  test("webhook bodies over the cap are refused before reading, and background ingestion answers 202", async () => {
    const declared = await app.handle(
      new Request("http://localhost:3000/api/plugins/v1/webhooks/github", {
        method: "POST",
        headers: { "content-length": String(MAX_WEBHOOK_BODY_BYTES + 1), "x-github-event": "release" },
        body: "{}",
      }),
    );
    expect(declared.status).toBe(413);
    const streamed = await app.handle(
      new Request("http://localhost:3000/api/plugins/v1/webhooks/github", {
        method: "POST",
        headers: { "x-github-event": "release" },
        body: new Uint8Array(MAX_WEBHOOK_BODY_BYTES + 1),
      }),
    );
    expect(streamed.status).toBe(413);

    const tasks: Promise<void>[] = [];
    const auth = createAuth(dbHandle.db, config);
    const background = new Elysia().use(
      createMarketplaceRoutes({
        db: dbHandle.db,
        auth,
        config,
        fetcher,
        resolveHost: testResolver,
        runWebhookTask: backgroundWebhookRunner((task) => tasks.push(task)),
      }),
    );
    const tarUrl = "https://downloads.acme.example/owned-extra-2.1.0-macos-arm64.tar.gz";
    downloads.set(tarUrl, tarballFor("owned-extra", "2.1.0"));
    const accepted = await webhook(
      {
        action: "published",
        repository: { full_name: "acme/owned-repo" },
        release: {
          tag_name: "owned-extra-v2.1.0",
          assets: [{ name: "owned-extra-2.1.0-macos-arm64.tar.gz", browser_download_url: tarUrl }],
        },
      },
      background,
    );
    expect(accepted.status).toBe(202);
    expect(tasks.length).toBe(1);
    await Promise.all(tasks);
    const row = await dbHandle.db
      .select()
      .from(pluginReleases)
      .where(and(eq(pluginReleases.pluginSlug, "owned-extra"), eq(pluginReleases.version, "2.1.0")));
    expect(row[0]!.status).toBe("pending_review");
  });

  test("community webhooks enforce owner submission limits and bounded background queues", async () => {
    const auth = createAuth(dbHandle.db, config);
    const firstUrl = "https://downloads.acme.example/owned-extra-3.0.0-macos-arm64.tar.gz";
    const secondUrl = "https://downloads.acme.example/owned-extra-3.0.1-macos-arm64.tar.gz";
    downloads.set(firstUrl, tarballFor("owned-extra", "3.0.0"));
    downloads.set(secondUrl, tarballFor("owned-extra", "3.0.1"));
    let secondFetched = false;
    const countingFetcher = (async (input: Parameters<typeof fetch>[0], init?: Parameters<typeof fetch>[1]) => {
      if (String(input) === secondUrl) secondFetched = true;
      return fetcher(input, init);
    }) as typeof fetch;
    const limited = new Elysia().use(
      createMarketplaceRoutes({
        db: dbHandle.db,
        auth,
        config,
        fetcher: countingFetcher,
        resolveHost: testResolver,
        submissionLimit: { max: 1, windowMs: 60_000 },
      }),
    );
    const first = await webhook(
      {
        action: "published",
        repository: { full_name: "acme/owned-repo" },
        release: {
          tag_name: "owned-extra-v3.0.0",
          assets: [{ name: "owned-extra-3.0.0-macos-arm64.tar.gz", browser_download_url: firstUrl }],
        },
      },
      limited,
    );
    expect(first.status).toBe(200);
    const firstBody = (await first.json()) as { ingested: string[] };
    expect(firstBody.ingested).toEqual(["owned-extra@3.0.0"]);

    const blocked = await webhook(
      {
        action: "published",
        repository: { full_name: "acme/owned-repo" },
        release: {
          tag_name: "owned-extra-v3.0.1",
          assets: [{ name: "owned-extra-3.0.1-macos-arm64.tar.gz", browser_download_url: secondUrl }],
        },
      },
      limited,
    );
    expect(blocked.status).toBe(200);
    const blockedBody = (await blocked.json()) as { ingested: string[]; skipped: { reason: string }[] };
    expect(blockedBody.ingested).toEqual([]);
    expect(blockedBody.skipped[0]!.reason).toContain("Too many submissions");
    expect(secondFetched).toBe(false);

    const gates: (() => void)[] = [];
    const tasks: Promise<void>[] = [];
    let running = 0;
    let peak = 0;
    const runner = backgroundWebhookRunner((task) => tasks.push(task), { concurrency: 1, maxQueue: 1 });
    const makeWork = () => async () => {
      running += 1;
      peak = Math.max(peak, running);
      await new Promise<void>((resolve) => gates.push(resolve));
      running -= 1;
      return { ingested: [], skipped: [] };
    };
    expect(runner(makeWork())).toBe("accepted");
    expect(runner(makeWork())).toBe("accepted");
    expect(runner(makeWork())).toBe("busy");
    gates.shift()!();
    await tasks[0];
    gates.shift()!();
    await tasks[1];
    expect(peak).toBe(1);
  });

  test("concurrent revocations of one artifact upsert one row without a 500", async () => {
    await reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "revoke-race", title: "Race" } });
    const rel = await submitDirect("revoke-race", "1.0.0", memberCookie);
    const sha = (rel.json.artifacts as { sha256: string }[])[0]!.sha256;
    const results = await Promise.all(
      Array.from({ length: 4 }, (_, i) =>
        reqJson(app, "/api/admin/plugins/revoke-race/revoke", {
          cookie: adminCookie,
          body: { sha256: sha, severity: "yank", reason: `race ${i}` },
        }),
      ),
    );
    expect(results.map((r) => r.status)).toEqual([200, 200, 200, 200]);
    expect((await dbHandle.db.select().from(pluginRevocations).where(eq(pluginRevocations.sha256, sha))).length).toBe(1);
  });

  test("homepage and releaseUrl must be https, and semver refuses leading zeros", async () => {
    const insecure = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "insecure-home", title: "Insecure", homepage: "http://acme.example" },
    });
    expect(insecure.status).toBe(400);
    const scripted = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "insecure-home", title: "Insecure", homepage: "javascript:alert(1)" },
    });
    expect(scripted.status).toBe(400);
    const secure = await reqJson(app, "/api/plugins/v1/plugins", {
      cookie: memberCookie,
      body: { slug: "insecure-home", title: "Secure", homepage: "https://acme.example" },
    });
    expect(secure.status).toBe(201);
    const httpRelease = await submitDirect("insecure-home", "1.0.0", memberCookie, { releaseUrl: "http://acme.example/r" });
    expect(httpRelease.status).toBe(400);

    for (const bad of ["01.0.0", "1.00.0", "1.0.01", "1.0.0-01", "1.0.0-rc.01", "1.0.0-", "1.0.0-rc..1"]) {
      expect(isSemver(bad)).toBe(false);
    }
    for (const good of ["0.0.0", "10.20.30", "1.0.0-0", "1.0.0-rc.1", "1.0.0-0a", "1.0.0-nightly.10"]) {
      expect(isSemver(good)).toBe(true);
    }
  });

  test("insecure test URLs cannot be enabled in production", () => {
    const base = {
      PORT: "3000",
      NODE_ENV: "production",
      BETTER_AUTH_SECRET: "test-secret-0123456789abcdef0123456789abcdef",
      INTERNAL_AUTH_SECRET: "internal-secret-0123456789abcdef0123456789",
      DATABASE_URL: "postgres://localhost/ardia",
      MARKETPLACE_ALLOW_INSECURE_TEST_URLS: "1",
    };
    expect(() => loadConfig(base)).toThrow(/MARKETPLACE_ALLOW_INSECURE_TEST_URLS/);
    expect(loadConfig({ ...base, NODE_ENV: "development" }).allowInsecureTestUrls).toBe(true);
  });

  test("concurrent plugin registration yields one 201 and 409s, and unknown UI pages are 404", async () => {
    const results = await Promise.all(
      Array.from({ length: 4 }, () =>
        reqJson(app, "/api/plugins/v1/plugins", { cookie: memberCookie, body: { slug: "race-demo", title: "Race" } }),
      ),
    );
    expect(results.map((r) => r.status).sort()).toEqual([201, 409, 409, 409]);
    const missing = await reqJson(app, "/plugins/does-not-exist");
    expect(missing.status).toBe(404);
    expect(missing.text).toContain("Plugin not found");
  });

  test("nightly app versions follow Rust compare_versions and do not satisfy an equal-core requires", () => {
    expect(compareVersions("0.2.51-nightly.5", "0.2.51")).toBe(-1);
    expect(compareVersions("0.2.52-nightly.1", "0.2.51")).toBe(1);
    const release = {
      id: "r",
      version: "1.0.0",
      manifestVersion: 3,
      requires: "0.2.51",
      maxArdia: null,
      changelog: "",
      sourceType: "direct_url",
      sourceRef: null,
      releaseUrl: null,
      publishedAt: null,
      artifacts: {
        "macos-arm64": { platform: "macos-arm64", file: "a.tar.gz", downloadUrl: "https://x.example/a", sha256: "a".repeat(64), sizeBytes: 1 },
      },
    };
    expect(resolveCompatibleRelease([release], { platform: "macos-arm64", appVersion: "0.2.51-nightly.5" }).status).toBe(
      "needs_newer_ardia",
    );
    expect(resolveCompatibleRelease([release], { platform: "macos-arm64", appVersion: "0.2.52-nightly.1" }).status).toBe(
      "compatible",
    );
  });
});

describe("official bootstrap reconcile", () => {
  let dbHandle: DatabaseHandle;
  let config: ServerConfig;
  const keys = () => ({ officialKey: config.officialKey, communityKey: config.communityKey });

  function bumped(version: string, sha: string): OfficialBootstrap {
    const copy = structuredClone(OFFICIAL_BOOTSTRAP);
    const cli = copy.catalog.plugins.find((plugin) => plugin.name === "cli")!;
    cli.version = version;
    cli.release = `https://github.com/ardia-browser/plugins/releases/download/cli-v${version}`;
    cli.artifacts = { "macos-arm64": { file: `cli-plugin-${version}-macos-arm64.tar.gz`, sha256: sha } };
    return copy;
  }

  async function officialSeq() {
    const rows = await dbHandle.db.select().from(catalogSnapshots).where(eq(catalogSnapshots.tier, "official"));
    return Math.max(0, ...rows.map((row) => row.seq));
  }

  beforeAll(async () => {
    dbHandle = await createPgliteDatabase();
    await runMigrations(dbHandle.sql);
    config = loadConfig({
      PORT: "3000",
      PUBLIC_URL: "http://localhost:3000",
      BETTER_AUTH_SECRET: "test-secret-0123456789abcdef0123456789abcdef",
      INTERNAL_AUTH_SECRET: "internal-secret-0123456789abcdef0123456789",
    });
  });

  afterAll(async () => {
    await dbHandle.close();
  });

  test("reconciles idempotently, publishes bootstrap bumps, survives concurrent boots and rolls back failures", async () => {
    expect(await seedOfficialMarketplace(dbHandle.db, keys())).toBe(true);
    const firstSeq = await officialSeq();
    expect(firstSeq).toBe(1);
    expect(await seedOfficialMarketplace(dbHandle.db, keys())).toBe(false);
    expect(await officialSeq()).toBe(firstSeq);

    const bump = bumped("0.10.0", "c".repeat(64));
    const raced = await Promise.all([
      seedOfficialMarketplace(dbHandle.db, keys(), bump),
      seedOfficialMarketplace(dbHandle.db, keys(), bump),
    ]);
    expect(raced.filter(Boolean).length).toBe(1);
    expect(await officialSeq()).toBe(firstSeq + 1);
    const latest = await getLatestSnapshot(dbHandle.db, "official", config.officialKey);
    const cli = (JSON.parse(latest.payloadJson) as { plugins: { name: string; version: string; trusted?: { artifacts: string[] } }[] }).plugins.find(
      (plugin) => plugin.name === "cli",
    )!;
    expect(cli.version).toBe("0.10.0");
    expect(cli.trusted?.artifacts).toContain(OFFICIAL_BOOTSTRAP.catalog.plugins[0]!.artifacts["macos-arm64"]!.sha256!);
    const released = await dbHandle.db.select().from(pluginReleases).where(eq(pluginReleases.id, "rel-cli-0.10.0"));
    expect(released.map((row) => row.status)).toEqual(["published"]);

    const brokenKey = { ...config.officialKey, privateKeyPem: "not a key" };
    await expect(
      seedOfficialMarketplace(dbHandle.db, { officialKey: brokenKey, communityKey: config.communityKey }, bumped("0.11.0", "d".repeat(64))),
    ).rejects.toThrow();
    expect(await dbHandle.db.select().from(pluginReleases).where(eq(pluginReleases.id, "rel-cli-0.11.0"))).toEqual([]);
    expect(await dbHandle.db.select().from(pluginArtifacts).where(eq(pluginArtifacts.releaseId, "rel-cli-0.11.0"))).toEqual([]);
    expect(await officialSeq()).toBe(firstSeq + 1);
  });

  test("community tier caps artifact downloads and expanded archives below official limits", () => {
    expect(maxDownloadBytesForTier("community")).toBe(MAX_COMMUNITY_DOWNLOAD_BYTES);
    expect(maxDownloadBytesForTier("official")).toBe(MAX_DOWNLOAD_BYTES);
    expect(maxDownloadBytesForTier("community")).toBeLessThan(maxDownloadBytesForTier("official"));
    expect(maxExpandedBytesForTier("community")).toBe(MAX_COMMUNITY_EXPANDED_BYTES);
    expect(maxExpandedBytesForTier("community")).toBeLessThan(maxExpandedBytesForTier("official"));
  });
});
