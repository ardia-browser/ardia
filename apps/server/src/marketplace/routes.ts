import { randomUUID } from "node:crypto";
import { and, desc, eq, inArray, sql } from "drizzle-orm";
import { Elysia } from "elysia";
import { z } from "zod";
import { getSessionUser, type AppAuth } from "../auth/index.ts";
import {
  canKillPlugin,
  canManageOfficialPlugin,
  canReviewCommunityPlugin,
  canSubmitCommunityPlugin,
  type AuthUser,
} from "../auth/rbac.ts";
import type { ServerConfig } from "../config.ts";
import { createFixedWindowLimiter } from "../routes/auth.ts";
import type { AppDatabase } from "../db/client.ts";
import {
  account,
  auditLog,
  pluginArtifacts,
  pluginReleases,
  pluginRevocations,
  plugins,
  type PluginTier,
} from "../db/schema.ts";
import {
  acquireCatalogLock,
  CatalogTooLargeError,
  getLatestSnapshot,
  loadTierCatalogData,
  rebuildCatalogSnapshotInTransaction,
  toResolvableReleases,
  type DbTransaction,
} from "./catalog.ts";
import { CATALOG_SIGNATURE_HEADER, verifyGitHubWebhookSignature } from "./crypto.ts";
import {
  downloadAndHashArtifact,
  downloadAndInspectArtifact,
  maxDownloadBytesForTier,
  maxExpandedBytesForTier,
  extractDigestSha256,
  extractVersionFromTag,
  fetchGitHubReleaseByTag,
  fetchManifestJson,
  manifestVersionOf,
  PLUGIN_MANIFEST_ASSET,
  selectPlatformAssets,
  validatePublicDownloadUrl,
  validateTierManifestRules,
  verifyGitHubRepoOwnership,
  type DownloadOptions,
  type GitHubReleaseAsset,
  type HostResolver,
  type UrlGuardOptions,
} from "./ingest.ts";
import {
  githubReleaseDownloadBase,
  isArtifactFileName,
  isGitHubRepo,
  isOfficialVersion,
  isPluginSlug,
  isPrintableExample,
  isSemver,
  isSha256,
  MAX_MANIFEST_VERSION,
  PLUGIN_FOLDER_PLATFORMS,
  resolveCompatibleRelease,
  SUPPORTED_PLATFORMS,
  type ResolvableArtifact,
} from "./semver.ts";

export const MAX_WEBHOOK_BODY_BYTES = 25 * 1024 * 1024;

const httpsUrl = z
  .string()
  .url()
  .refine((value) => {
    try {
      return new URL(value).protocol === "https:";
    } catch {
      return false;
    }
  }, "URL must use https");

const createPluginSchema = z
  .object({
    slug: z.string().refine(isPluginSlug, "slug must be 1-40 lowercase letters, digits or dashes"),
    tier: z.enum(["official", "community"]).default("community"),
    title: z.string().trim().min(1).max(60),
    blurb: z.string().trim().max(240).default(""),
    icon: z.string().trim().min(1).max(64).default("puzzlepiece"),
    homepage: httpsUrl.optional().nullable(),
    sourceRepo: z
      .string()
      .refine(isGitHubRepo, "sourceRepo must be owner/repo")
      .optional()
      .nullable(),
    categories: z.array(z.string().trim().min(1).max(32)).max(6).default([]),
    keywords: z.array(z.string().trim().min(1).max(40)).max(12).default([]),
    preselected: z.boolean().optional(),
    reservedPrograms: z.array(z.string().refine(isPluginSlug)).max(4).optional(),
    example: z.string().max(120).optional().nullable(),
  })
  .superRefine((input, ctx) => {
    if (input.tier !== "official") return;
    if (!input.blurb) {
      ctx.addIssue({ code: "custom", path: ["blurb"], message: "official plugins need a non-empty blurb" });
    }
    const reserved = input.reservedPrograms ?? [];
    if (new Set(reserved).size !== reserved.length) {
      ctx.addIssue({ code: "custom", path: ["reservedPrograms"], message: "reservedPrograms must be distinct" });
    }
    if (input.example !== undefined && input.example !== null && !isPrintableExample(input.example)) {
      ctx.addIssue({
        code: "custom",
        path: ["example"],
        message: "example must be a command of 1 to 120 printable characters",
      });
    }
  });

const artifactInputSchema = z.object({
  platform: z.enum(SUPPORTED_PLATFORMS),
  file: z.string().trim().min(1).max(160),
  downloadUrl: z.string().url(),
  sha256: z.string().refine(isSha256).optional(),
  sizeBytes: z.number().int().nonnegative().optional(),
  verifyDownload: z.boolean().optional(),
});

const createReleaseSchema = z.object({
  version: z.string().refine(isSemver, "version must be MAJOR.MINOR.PATCH"),
  requires: z.string().refine(isSemver).optional().nullable(),
  maxArdia: z.string().refine(isSemver).optional().nullable(),
  changelog: z.string().max(4000).default(""),
  sourceType: z.enum(["github_release", "direct_url", "hosted"]).default("direct_url"),
  sourceRef: z.string().max(120).optional().nullable(),
  releaseUrl: httpsUrl.optional().nullable(),
  manifest: z.record(z.string(), z.unknown()).optional(),
  artifacts: z.array(artifactInputSchema).optional(),
  githubTag: z.string().min(1).max(120).optional(),
  verifyDownloads: z.boolean().optional(),
});

const reviewReleaseSchema = z.object({
  decision: z.enum(["approve", "reject"]),
  note: z.string().max(500).optional(),
});

const revokeSchema = z.object({
  sha256: z.string().refine(isSha256, "sha256 must be 64 lowercase hex chars"),
  severity: z.enum(["yank", "kill"]),
  reason: z.string().trim().min(3).max(500),
});

export const MAX_WEBHOOK_CONCURRENCY = 2;
export const MAX_WEBHOOK_QUEUE = 32;

export type WebhookIngestOutcome = {
  ingested: string[];
  skipped: { slug: string; reason: string }[];
};

export type WebhookTaskResult = Promise<WebhookIngestOutcome> | "accepted" | "busy";

export type WebhookTaskRunner = (work: () => Promise<WebhookIngestOutcome>) => WebhookTaskResult;

export const runWebhookInline: WebhookTaskRunner = (work) => work();

export function backgroundWebhookRunner(
  track?: (task: Promise<void>) => void,
  opts?: { concurrency?: number; maxQueue?: number },
): WebhookTaskRunner {
  const concurrency = Math.max(1, opts?.concurrency ?? MAX_WEBHOOK_CONCURRENCY);
  const maxQueue = Math.max(0, opts?.maxQueue ?? MAX_WEBHOOK_QUEUE);
  let active = 0;
  const queued: (() => void)[] = [];

  const pump = () => {
    while (active < concurrency && queued.length > 0) {
      const next = queued.shift()!;
      active += 1;
      next();
    }
  };

  return (work) => {
    if (active >= concurrency && queued.length >= maxQueue) {
      return "busy";
    }
    let resolveDone!: () => void;
    const done = new Promise<void>((resolve) => {
      resolveDone = resolve;
    });
    const run = () => {
      work()
        .then(
          () => {},
          (error) => {
            console.error(`[marketplace] webhook ingestion failed: ${error instanceof Error ? error.message : String(error)}`);
          },
        )
        .finally(() => {
          active -= 1;
          resolveDone();
          pump();
        });
    };
    track?.(done);
    if (active < concurrency) {
      active += 1;
      run();
    } else {
      queued.push(run);
    }
    return "accepted";
  };
}

export const runWebhookInBackground = backgroundWebhookRunner();

export type MarketplaceRouteDeps = {
  db: AppDatabase;
  auth: AppAuth;
  config: ServerConfig;
  fetcher?: typeof fetch;
  resolveHost?: HostResolver;
  runWebhookTask?: WebhookTaskRunner;
  submissionLimit?: { max: number; windowMs: number };
};

class RouteRefusal extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

function refusalResponse(error: unknown, set: { status?: number | string }): { error: string } {
  if (error instanceof RouteRefusal) {
    set.status = error.status;
    return { error: error.message };
  }
  if (error instanceof CatalogTooLargeError) {
    set.status = 500;
    return { error: `The signed catalog could not be rebuilt: ${error.message}` };
  }
  throw error;
}

async function readCappedBody(request: Request, limit: number): Promise<string | null> {
  const declared = Number.parseInt(request.headers.get("content-length") ?? "", 10);
  if (Number.isFinite(declared) && declared > limit) return null;
  if (!request.body) return "";
  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > limit) {
      await reader.cancel().catch(() => {});
      return null;
    }
    chunks.push(value);
  }
  return Buffer.concat(chunks).toString("utf8");
}

function communityFolderAssets<T extends { platform: string }>(tier: PluginTier, candidates: T[]): T[] {
  return tier === "community" ? candidates.filter((candidate) => PLUGIN_FOLDER_PLATFORMS.has(candidate.platform)) : candidates;
}

type NewRelease = typeof pluginReleases.$inferInsert;

type GitHubReleaseWebhook = {
  action?: string;
  repository?: { full_name?: string };
  release?: {
    tag_name?: string;
    html_url?: string;
    body?: string;
    assets?: GitHubReleaseAsset[];
  };
};

type ArtifactCandidate = {
  platform: string;
  file: string;
  downloadUrl: string;
  sha256?: string;
  sizeBytes?: number;
  verify?: boolean;
};

type ArtifactResolution =
  | { ok: true; artifacts: ResolvableArtifact[]; manifestVersion: number }
  | { ok: false; error: string; problems?: string[] };

function canonicalJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (value && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>)
      .filter(([, v]) => v !== undefined)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
    return `{${entries.map(([k, v]) => `${JSON.stringify(k)}:${canonicalJson(v)}`).join(",")}}`;
  }
  return JSON.stringify(value) ?? "null";
}

function isInspectableArtifact(candidate: { platform: string; file: string }): boolean {
  return PLUGIN_FOLDER_PLATFORMS.has(candidate.platform) && candidate.file.toLowerCase().endsWith(".tar.gz");
}

async function resolveReleaseArtifacts(opts: {
  slug: string;
  tier: PluginTier;
  version: string;
  candidates: ArtifactCandidate[];
  supplied: Record<string, unknown> | null;
  verifyAll: boolean;
  reserved: string[];
  urlGuard: UrlGuardOptions;
  downloadOpts: DownloadOptions;
}): Promise<ArtifactResolution> {
  const { slug, tier, version, candidates, supplied } = opts;
  if (candidates.length === 0) return { ok: false, error: "At least one platform artifact is required" };
  for (const candidate of candidates) {
    if (tier === "official" && !isArtifactFileName(candidate.file)) {
      return { ok: false, error: `artifact file ${candidate.file} must be a plain file name` };
    }
    if (tier === "community" && !isInspectableArtifact(candidate)) {
      return {
        ok: false,
        error: `community artifacts must be plugin folder .tar.gz archives; ${candidate.platform} ${candidate.file} is not`,
      };
    }
  }
  if (supplied) {
    const problems = validateTierManifestRules(supplied, slug, version, tier, opts.reserved);
    if (problems.length > 0) return { ok: false, error: problems.join("; "), problems };
  }

  const mustInspect = tier === "community" || !supplied;
  const artifacts: ResolvableArtifact[] = [];
  const inspected: { platform: string; manifest: Record<string, unknown> }[] = [];
  for (const candidate of candidates) {
    const inspectable = isInspectableArtifact(candidate);
    const download =
      (mustInspect && inspectable) || opts.verifyAll || candidate.verify === true || !candidate.sha256;
    try {
      if (!download) {
        await validatePublicDownloadUrl(candidate.downloadUrl, opts.urlGuard);
        artifacts.push({
          platform: candidate.platform,
          file: candidate.file,
          downloadUrl: candidate.downloadUrl,
          sha256: candidate.sha256!,
          sizeBytes: candidate.sizeBytes ?? 0,
        });
        continue;
      }
      const tierMaxBytes = maxDownloadBytesForTier(tier);
      const maxBytes = opts.downloadOpts.maxBytes
        ? Math.min(opts.downloadOpts.maxBytes, tierMaxBytes)
        : tierMaxBytes;
      const maxExpandedBytes = maxExpandedBytesForTier(tier);
      let verified: { sha256: string; sizeBytes: number };
      if (inspectable) {
        const result = await downloadAndInspectArtifact(candidate.downloadUrl, {
          ...opts.downloadOpts,
          maxBytes,
          maxExpandedBytes,
          expectedSha256: candidate.sha256,
          pluginSlug: slug,
        });
        inspected.push({ platform: candidate.platform, manifest: result.manifest });
        verified = result;
      } else {
        verified = await downloadAndHashArtifact(candidate.downloadUrl, {
          ...opts.downloadOpts,
          maxBytes,
          expectedSha256: candidate.sha256,
        });
      }
      artifacts.push({
        platform: candidate.platform,
        file: candidate.file,
        downloadUrl: candidate.downloadUrl,
        sha256: verified.sha256,
        sizeBytes: verified.sizeBytes,
      });
    } catch (error) {
      return {
        ok: false,
        error: `${candidate.platform}: ${error instanceof Error ? error.message : "artifact could not be verified"}`,
      };
    }
  }

  for (const { platform, manifest } of inspected) {
    const problems = validateTierManifestRules(manifest, slug, version, tier, opts.reserved);
    if (problems.length > 0) {
      return { ok: false, error: `${platform} ${PLUGIN_MANIFEST_ASSET}: ${problems.join("; ")}`, problems };
    }
    if (supplied && canonicalJson(supplied) !== canonicalJson(manifest)) {
      return { ok: false, error: `the manifest sent does not match the ${PLUGIN_MANIFEST_ASSET} inside ${platform}` };
    }
  }
  const authoritative = inspected.length > 0 ? inspected.map((entry) => entry.manifest) : supplied ? [supplied] : [];
  if (authoritative.length === 0) {
    return {
      ok: false,
      error: `release has no readable manifest: put ${slug}/${PLUGIN_MANIFEST_ASSET} in a platform .tar.gz or send the manifest`,
    };
  }
  const manifestVersions = new Set(authoritative.map(manifestVersionOf));
  if (manifestVersions.size !== 1) {
    return { ok: false, error: `platform ${PLUGIN_MANIFEST_ASSET} files disagree on the manifest version` };
  }
  return { ok: true, artifacts, manifestVersion: [...manifestVersions][0]! };
}

function isUniqueViolation(error: unknown): boolean {
  let current: unknown = error;
  for (let depth = 0; depth < 4 && current && typeof current === "object"; depth += 1) {
    if ((current as { code?: unknown }).code === "23505") return true;
    current = (current as { cause?: unknown }).cause;
  }
  return false;
}

async function insertReleaseWithArtifacts(
  db: AppDatabase,
  release: NewRelease & { id: string },
  artifacts: ResolvableArtifact[],
  now: Date,
  afterInsert?: (tx: DbTransaction) => Promise<void>,
  lockTier?: PluginTier,
): Promise<"inserted" | "duplicate"> {
  try {
    await db.transaction(async (tx) => {
      if (lockTier) await acquireCatalogLock(tx, lockTier);
      await tx.insert(pluginReleases).values(release);
      await tx.insert(pluginArtifacts).values(
        artifacts.map((artifact) => ({
          id: randomUUID(),
          releaseId: release.id,
          platform: artifact.platform,
          file: artifact.file,
          downloadUrl: artifact.downloadUrl,
          sha256: artifact.sha256,
          sizeBytes: artifact.sizeBytes,
          createdAt: now,
        })),
      );
      if (afterInsert) await afterInsert(tx);
    });
    return "inserted";
  } catch (error) {
    if (isUniqueViolation(error)) return "duplicate";
    throw error;
  }
}

async function recordAudit(
  db: AppDatabase,
  actor: AuthUser | null,
  action: string,
  targetType: string,
  targetId: string,
  detail: Record<string, unknown> = {},
) {
  await db.insert(auditLog).values({
    id: randomUUID(),
    actorUserId: actor?.id ?? null,
    action,
    targetType,
    targetId,
    detail,
  });
}

async function reservedProgramList(db: AppDatabase): Promise<string[]> {
  const official = await db.select().from(plugins).where(eq(plugins.tier, "official"));
  return official.flatMap((p) => p.reservedPrograms ?? []);
}

export function createMarketplaceRoutes(deps: MarketplaceRouteDeps) {
  const { db, auth, config } = deps;
  const fetcher = deps.fetcher ?? fetch;
  const urlGuard: UrlGuardOptions = { allowInsecureTestUrls: config.allowInsecureTestUrls, resolveHost: deps.resolveHost };
  const downloadOpts: DownloadOptions = { ...urlGuard, fetcher: deps.fetcher };
  const keyFor = (tier: PluginTier) => (tier === "official" ? config.officialKey : config.communityKey);
  const runWebhookTask = deps.runWebhookTask ?? runWebhookInline;
  const submissionLimit = deps.submissionLimit ?? { max: 20, windowMs: 3_600_000 };
  const allowSubmission = createFixedWindowLimiter(submissionLimit.windowMs, submissionLimit.max);
  const submissionAllowed = (actor: AuthUser) => actor.role === "owner" || allowSubmission(actor.id);

  async function ingestWebhookRelease(payload: GitHubReleaseWebhook): Promise<WebhookIngestOutcome> {
    const release = payload.release!;
    const tag = release.tag_name!;
    const assets = Array.isArray(release.assets) ? release.assets : [];
    const linked = await db
      .select()
      .from(plugins)
      .where(sql`lower(${plugins.sourceRepo}) = ${payload.repository!.full_name!.toLowerCase()}`);
    const requireSlugPrefix = linked.length > 1;
    const reserved = linked.length > 0 ? await reservedProgramList(db) : [];
    const ingested: string[] = [];
    const skipped: { slug: string; reason: string }[] = [];
    for (const plugin of linked) {
      const version = extractVersionFromTag(tag, plugin.slug, { requireSlugPrefix });
      if (!version) continue;
      const existing = await db
        .select()
        .from(pluginReleases)
        .where(and(eq(pluginReleases.pluginSlug, plugin.slug), eq(pluginReleases.version, version)))
        .limit(1);
      if (existing.length > 0) continue;
      if (plugin.tier === "community") {
        const ownerKey = plugin.ownerUserId ?? `repo:${payload.repository!.full_name!.toLowerCase()}`;
        if (!allowSubmission(ownerKey)) {
          skipped.push({ slug: plugin.slug, reason: "Too many submissions for this account; try again later" });
          continue;
        }
      }
      try {
        if (plugin.tier === "official" && !isOfficialVersion(version)) {
          throw new Error("official versions must be MAJOR.MINOR.PATCH with an optional -tag.N suffix");
        }
        const manifestAsset = assets.find((asset) => asset.name.toLowerCase() === PLUGIN_MANIFEST_ASSET);
        const supplied = manifestAsset ? await fetchManifestJson(manifestAsset.browser_download_url, downloadOpts) : null;
        const resolution = await resolveReleaseArtifacts({
          slug: plugin.slug,
          tier: plugin.tier,
          version,
          candidates: communityFolderAssets(plugin.tier, selectPlatformAssets(assets)).map(({ platform, asset }) => ({
            platform,
            file: asset.name,
            downloadUrl: asset.browser_download_url,
            sha256: extractDigestSha256(asset.digest) ?? undefined,
            sizeBytes: asset.size,
          })),
          supplied,
          verifyAll: false,
          reserved,
          urlGuard,
          downloadOpts,
        });
        if (!resolution.ok) throw new Error(resolution.error);
        const releaseId = randomUUID();
        const now = new Date();
        const inserted = await insertReleaseWithArtifacts(
          db,
          {
            id: releaseId,
            pluginSlug: plugin.slug,
            version,
            manifestVersion: resolution.manifestVersion,
            changelog: (release.body ?? "").slice(0, 4000),
            sourceType: "github_release",
            sourceRef: tag,
            releaseUrl: release.html_url ?? null,
            status: "pending_review",
            createdAt: now,
          },
          resolution.artifacts,
          now,
        );
        if (inserted === "duplicate") continue;
        ingested.push(`${plugin.slug}@${version}`);
      } catch (error) {
        skipped.push({ slug: plugin.slug, reason: error instanceof Error ? error.message : "ingestion failed" });
      }
    }
    return { ingested, skipped };
  }

  return new Elysia({ name: "marketplace-routes" })
    .get("/api/plugins/v1/:tier/catalog.json", async ({ params, request, set }) => {
      if (params.tier !== "official" && params.tier !== "community") {
        set.status = 404;
        return { error: "Unknown marketplace tier" };
      }
      const snapshot = await getLatestSnapshot(db, params.tier, keyFor(params.tier));
      const ifNoneMatch = request.headers.get("if-none-match");
      set.headers["etag"] = snapshot.etag;
      set.headers["cache-control"] = "public, max-age=300";
      set.headers["x-ardia-catalog-seq"] = String(snapshot.seq);
      set.headers["x-ardia-catalog-key-id"] = snapshot.keyId;
      set.headers[CATALOG_SIGNATURE_HEADER] = snapshot.signature;
      if (ifNoneMatch && ifNoneMatch === snapshot.etag) {
        set.status = 304;
        return "";
      }
      return new Response(snapshot.payloadJson, {
        status: 200,
        headers: {
          "content-type": "application/json; charset=utf-8",
          etag: snapshot.etag,
          "cache-control": "public, max-age=300",
          "x-ardia-catalog-seq": String(snapshot.seq),
          "x-ardia-catalog-key-id": snapshot.keyId,
          [CATALOG_SIGNATURE_HEADER]: snapshot.signature,
        },
      });
    })
    .get("/api/plugins/v1/:tier/catalog.json.sig", async ({ params, set }) => {
      if (params.tier !== "official" && params.tier !== "community") {
        set.status = 404;
        return { error: "Unknown marketplace tier" };
      }
      const snapshot = await getLatestSnapshot(db, params.tier, keyFor(params.tier));
      return new Response(`${snapshot.signature}\n`, {
        status: 200,
        headers: {
          "content-type": "text/plain; charset=utf-8",
          etag: snapshot.etag,
          "cache-control": "public, max-age=300",
          "x-ardia-catalog-seq": String(snapshot.seq),
          "x-ardia-catalog-key-id": snapshot.keyId,
        },
      });
    })
    .get("/api/plugins/v1/catalog", async ({ query }) => {
      const q = typeof query.q === "string" ? query.q.trim().toLowerCase() : "";
      const tierFilter =
        query.tier === "official" || query.tier === "community" ? query.tier : null;
      const category = typeof query.category === "string" ? query.category.trim().toLowerCase() : "";
      const platform = typeof query.platform === "string" ? query.platform.trim() : null;
      const appVersion = typeof query.appVersion === "string" ? query.appVersion.trim() : null;
      const maxManifest = Number.parseInt(
        typeof query.maxManifest === "string" ? query.maxManifest : String(MAX_MANIFEST_VERSION),
        10,
      );

      const tiers: PluginTier[] = tierFilter ? [tierFilter] : ["official", "community"];
      const items = [];

      for (const tier of tiers) {
        const { catalogPlugins, revoked } = await loadTierCatalogData(db, tier);
        const revokedShas = new Set(revoked.map((r) => r.sha256));
        for (const plugin of catalogPlugins) {
          if (q) {
            const haystack = [
              plugin.name,
              plugin.title,
              plugin.blurb,
              ...plugin.keywords,
              ...plugin.categories,
            ]
              .join(" ")
              .toLowerCase();
            if (!haystack.includes(q)) continue;
          }
          if (category && !plugin.categories.some((c) => c.toLowerCase() === category)) {
            continue;
          }
          const resolved = platform
            ? resolveCompatibleRelease(toResolvableReleases(plugin.releases), {
                platform,
                appVersion,
                maxManifestVersion: Number.isFinite(maxManifest) ? maxManifest : MAX_MANIFEST_VERSION,
                revokedShas,
              })
            : null;
          items.push({
            ...plugin,
            resolved,
          });
        }
      }

      return { plugins: items };
    })
    .get("/api/plugins/v1/plugins/:slug", async ({ params, query, set }) => {
      const found = await db.select().from(plugins).where(eq(plugins.slug, params.slug)).limit(1);
      const plugin = found[0];
      if (!plugin) {
        set.status = 404;
        return { error: "Plugin not found" };
      }
      const releases = await db
        .select()
        .from(pluginReleases)
        .where(eq(pluginReleases.pluginSlug, plugin.slug))
        .orderBy(desc(pluginReleases.createdAt));
      const allArtifacts = releases.length
        ? await db
            .select()
            .from(pluginArtifacts)
            .where(inArray(pluginArtifacts.releaseId, releases.map((release) => release.id)))
        : [];
      const revocations = await db
        .select()
        .from(pluginRevocations)
        .where(eq(pluginRevocations.pluginSlug, plugin.slug));

      const artifactsByRelease = new Map<string, (typeof allArtifacts)[number][]>();
      for (const a of allArtifacts) {
        const list = artifactsByRelease.get(a.releaseId) ?? [];
        list.push(a);
        artifactsByRelease.set(a.releaseId, list);
      }

      const publishedReleases = releases
        .filter((r) => r.status === "published")
        .map((r) => ({
          id: r.id,
          version: r.version,
          manifestVersion: r.manifestVersion,
          requires: r.requires,
          maxArdia: r.maxArdia,
          changelog: r.changelog,
          sourceType: r.sourceType,
          sourceRef: r.sourceRef,
          releaseUrl: r.releaseUrl,
          publishedAt: r.publishedAt?.toISOString() ?? null,
          artifacts: Object.fromEntries(
            (artifactsByRelease.get(r.id) ?? []).map((a) => [
              a.platform,
              {
                file: a.file,
                url: a.downloadUrl,
                sha256: a.sha256,
                size: Number(a.sizeBytes),
              },
            ]),
          ),
        }));

      const platform = typeof query.platform === "string" ? query.platform.trim() : null;
      const appVersion = typeof query.appVersion === "string" ? query.appVersion.trim() : null;
      const resolved = platform
        ? resolveCompatibleRelease(toResolvableReleases(publishedReleases), {
            platform,
            appVersion,
            revokedShas: new Set(revocations.map((r) => r.sha256)),
          })
        : null;

      return {
        plugin: {
          slug: plugin.slug,
          tier: plugin.tier,
          title: plugin.title,
          blurb: plugin.blurb,
          icon: plugin.icon,
          homepage: plugin.homepage,
          sourceRepo: plugin.sourceRepo,
          categories: plugin.categories,
          keywords: plugin.keywords,
          example: plugin.example,
          comingSoon: plugin.comingSoon,
        },
        releases: publishedReleases,
        revoked: revocations.map((r) => ({
          sha256: r.sha256,
          severity: r.severity,
          reason: r.reason,
          createdAt: r.createdAt.toISOString(),
        })),
        resolved,
      };
    })
    .post("/api/plugins/v1/plugins", async ({ body, request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      if (!canSubmitCommunityPlugin(actor)) {
        set.status = actor ? 403 : 401;
        return { error: "Sign in with a member account to register a plugin" };
      }
      if (!submissionAllowed(actor!)) {
        set.status = 429;
        return { error: "Too many submissions; try again later" };
      }
      const requestedTier = body && typeof body === "object" ? (body as { tier?: unknown }).tier : undefined;
      if (requestedTier === "official" && !canManageOfficialPlugin(actor)) {
        set.status = 403;
        return { error: "Only owners can register official plugins" };
      }
      const parsed = createPluginSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid plugin payload" };
      }
      const input = parsed.data;
      if (input.tier === "community" && (input.preselected || (input.reservedPrograms?.length ?? 0) > 0)) {
        set.status = 400;
        return { error: "Community plugins cannot set preselected or reservedPrograms" };
      }
      if (input.tier === "official" && input.reservedPrograms?.length) {
        const taken = new Set(await reservedProgramList(db));
        const clash = input.reservedPrograms.find((program) => taken.has(program));
        if (clash) {
          set.status = 400;
          return { error: `reservedPrograms: ${clash} is reserved by another official plugin` };
        }
      }

      const existing = await db.select().from(plugins).where(eq(plugins.slug, input.slug)).limit(1);
      if (existing.length > 0) {
        set.status = 409;
        return { error: `Plugin slug ${input.slug} is already registered` };
      }

      let sourceRepo = input.sourceRepo?.toLowerCase() ?? null;
      if (input.sourceRepo && !canManageOfficialPlugin(actor)) {
        const linkedAccounts = await db
          .select()
          .from(account)
          .where(and(eq(account.userId, actor!.id), eq(account.providerId, "github")))
          .limit(1);
        const githubAccount = linkedAccounts[0];
        if (!githubAccount) {
          set.status = 403;
          return { error: "Link your GitHub account before connecting a sourceRepo" };
        }
        const tokenExpired =
          githubAccount.accessTokenExpiresAt !== null &&
          githubAccount.accessTokenExpiresAt.getTime() <= Date.now();
        const ownership = await verifyGitHubRepoOwnership({
          repo: input.sourceRepo,
          githubUserId: githubAccount.accountId,
          userAccessToken: tokenExpired ? null : githubAccount.accessToken,
          appToken: config.githubApiToken,
          fetcher,
        });
        if (!ownership.ok) {
          set.status = 403;
          return { error: ownership.reason };
        }
        sourceRepo = ownership.canonicalRepo.toLowerCase();
      }

      const now = new Date();
      const createdRows = await db
        .insert(plugins)
        .values({
          slug: input.slug,
          tier: input.tier,
          ownerUserId: actor!.id,
          title: input.title,
          blurb: input.blurb,
          icon: input.icon,
          homepage: input.homepage ?? null,
          sourceRepo,
          categories: input.categories,
          keywords: input.keywords,
          preselected: input.tier === "official" ? Boolean(input.preselected) : false,
          reservedPrograms: input.tier === "official" ? (input.reservedPrograms ?? []) : [],
          example: input.example ?? null,
          createdAt: now,
          updatedAt: now,
        })
        .onConflictDoNothing()
        .returning();
      if (createdRows.length === 0) {
        set.status = 409;
        return { error: `Plugin slug ${input.slug} is already registered` };
      }

      await recordAudit(db, actor, "plugin.create", "plugin", input.slug, {
        tier: input.tier,
        sourceRepo,
      });

      set.status = 201;
      return { ok: true, slug: input.slug, tier: input.tier };
    })
    .post("/api/plugins/v1/plugins/:slug/releases", async ({ params, body, request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      if (!canSubmitCommunityPlugin(actor)) {
        set.status = actor ? 403 : 401;
        return { error: "Sign in with a member account to publish a release" };
      }
      if (!submissionAllowed(actor!)) {
        set.status = 429;
        return { error: "Too many submissions; try again later" };
      }
      const found = await db.select().from(plugins).where(eq(plugins.slug, params.slug)).limit(1);
      const plugin = found[0];
      if (!plugin) {
        set.status = 404;
        return { error: "Plugin not found" };
      }
      if (plugin.tier === "official") {
        if (!canManageOfficialPlugin(actor)) {
          set.status = 403;
          return { error: "Only owners can publish official plugin releases" };
        }
      } else if (plugin.ownerUserId !== actor!.id && !canReviewCommunityPlugin(actor)) {
        set.status = 403;
        return { error: "Only the plugin owner or an admin can submit releases" };
      }

      const parsed = createReleaseSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid release payload" };
      }
      const input = parsed.data;
      if (plugin.tier === "official") {
        if (!isOfficialVersion(input.version)) {
          set.status = 400;
          return { error: "official versions must be MAJOR.MINOR.PATCH with an optional -tag.N suffix" };
        }
        if (input.releaseUrl && !githubReleaseDownloadBase(input.releaseUrl)) {
          set.status = 400;
          return { error: "official releaseUrl must be a GitHub release URL" };
        }
      }

      const reserved = await reservedProgramList(db);
      const candidates: ArtifactCandidate[] = [];
      let releaseUrl = input.releaseUrl ?? null;
      const sourceRef = input.sourceRef ?? input.githubTag ?? null;
      let changelog = input.changelog;

      if (input.sourceType === "github_release" && input.githubTag && (!input.artifacts || input.artifacts.length === 0)) {
        if (!plugin.sourceRepo) {
          set.status = 400;
          return { error: "Plugin has no linked GitHub sourceRepo" };
        }
        if (extractVersionFromTag(input.githubTag, plugin.slug) !== input.version) {
          set.status = 400;
          return { error: `githubTag ${input.githubTag} does not name version ${input.version}` };
        }
        try {
          const ghRelease = await fetchGitHubReleaseByTag(
            plugin.sourceRepo,
            input.githubTag,
            config.githubApiToken,
            fetcher,
          );
          releaseUrl = releaseUrl ?? ghRelease.html_url ?? null;
          if (!changelog && ghRelease.body) changelog = ghRelease.body.slice(0, 4000);
          for (const { platform, asset } of communityFolderAssets(plugin.tier, selectPlatformAssets(ghRelease.assets))) {
            candidates.push({
              platform,
              file: asset.name,
              downloadUrl: asset.browser_download_url,
              sha256: extractDigestSha256(asset.digest) ?? undefined,
              sizeBytes: asset.size,
            });
          }
        } catch (error) {
          set.status = 400;
          return { error: error instanceof Error ? error.message : "Failed to fetch GitHub release" };
        }
      } else {
        const seenPlatforms = new Set<string>();
        for (const artifact of input.artifacts ?? []) {
          if (seenPlatforms.has(artifact.platform)) {
            set.status = 400;
            return { error: `Duplicate artifact for platform ${artifact.platform}` };
          }
          seenPlatforms.add(artifact.platform);
          candidates.push({
            platform: artifact.platform,
            file: artifact.file,
            downloadUrl: artifact.downloadUrl,
            sha256: artifact.sha256,
            sizeBytes: artifact.sizeBytes,
            verify: artifact.verifyDownload,
          });
        }
      }

      const resolution = await resolveReleaseArtifacts({
        slug: plugin.slug,
        tier: plugin.tier,
        version: input.version,
        candidates,
        supplied: input.manifest ?? null,
        verifyAll: input.verifyDownloads === true,
        reserved,
        urlGuard,
        downloadOpts,
      });
      if (!resolution.ok) {
        set.status = 400;
        return resolution.problems ? { error: resolution.error, problems: resolution.problems } : { error: resolution.error };
      }
      const resolvedArtifacts = resolution.artifacts;
      const manifestVersion = resolution.manifestVersion;

      const duplicate = await db
        .select()
        .from(pluginReleases)
        .where(
          and(
            eq(pluginReleases.pluginSlug, plugin.slug),
            eq(pluginReleases.version, input.version),
          ),
        )
        .limit(1);
      if (duplicate.length > 0) {
        set.status = 409;
        return { error: `Version ${input.version} already exists for ${plugin.slug}` };
      }

      const autoPublish = plugin.tier === "official" && canManageOfficialPlugin(actor);
      const releaseId = randomUUID();
      const now = new Date();
      let snapshotSeq: number | null = null;
      let inserted: "inserted" | "duplicate";
      try {
        inserted = await insertReleaseWithArtifacts(
        db,
        {
          id: releaseId,
          pluginSlug: plugin.slug,
          version: input.version,
          manifestVersion,
          requires: input.requires ?? null,
          maxArdia: input.maxArdia ?? null,
          changelog,
          sourceType: input.sourceType,
          sourceRef,
          releaseUrl,
          status: autoPublish ? "published" : "pending_review",
          reviewedBy: autoPublish ? actor!.id : null,
          publishedAt: autoPublish ? now : null,
          createdAt: now,
        },
        resolvedArtifacts,
        now,
        autoPublish
          ? async (tx) => {
              snapshotSeq = (await rebuildCatalogSnapshotInTransaction(tx, "official", config.officialKey, now)).seq;
            }
          : undefined,
        autoPublish ? "official" : undefined,
        );
      } catch (error) {
        return refusalResponse(error, set);
      }
      if (inserted === "duplicate") {
        set.status = 409;
        return { error: `Version ${input.version} already exists for ${plugin.slug}` };
      }

      await recordAudit(db, actor, "plugin.release.create", "plugin_release", releaseId, {
        slug: plugin.slug,
        version: input.version,
        sourceType: input.sourceType,
        status: autoPublish ? "published" : "pending_review",
      });

      set.status = 201;
      return {
        ok: true,
        releaseId,
        status: autoPublish ? "published" : "pending_review",
        artifacts: resolvedArtifacts,
        snapshotSeq,
      };
    })
    .post("/api/plugins/v1/webhooks/github", async ({ request, set }) => {
      if (!config.githubWebhookSecret) {
        set.status = 503;
        return { error: "GitHub webhook secret not configured" };
      }
      const rawBody = await readCappedBody(request, MAX_WEBHOOK_BODY_BYTES);
      if (rawBody === null) {
        set.status = 413;
        return { error: `Webhook body is over ${MAX_WEBHOOK_BODY_BYTES} bytes` };
      }
      const sig = request.headers.get("x-hub-signature-256");
      if (!verifyGitHubWebhookSignature(rawBody, sig, config.githubWebhookSecret)) {
        set.status = 401;
        return { error: "Invalid webhook signature" };
      }
      const event = request.headers.get("x-github-event");
      if (event !== "release") {
        return { ok: true, ignored: true };
      }
      let payload: GitHubReleaseWebhook;
      try {
        payload = JSON.parse(rawBody);
      } catch {
        set.status = 400;
        return { error: "Invalid JSON body" };
      }
      if (payload.action !== "published" || !payload.repository?.full_name || !payload.release?.tag_name) {
        return { ok: true, ignored: true };
      }
      const pending = runWebhookTask(() => ingestWebhookRelease(payload));
      if (pending === "busy") {
        set.status = 429;
        return { error: "Webhook ingestion queue is full; try again later" };
      }
      if (pending === "accepted") {
        set.status = 202;
        return { ok: true, accepted: true };
      }
      return { ok: true, ...(await pending) };
    })
    .get("/api/admin/plugins/queue", async ({ request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      if (!canReviewCommunityPlugin(actor)) {
        set.status = actor ? 403 : 401;
        return { error: "Admin or owner role required" };
      }
      const pending = await db
        .select()
        .from(pluginReleases)
        .where(eq(pluginReleases.status, "pending_review"))
        .orderBy(desc(pluginReleases.createdAt));
      return { releases: pending };
    })
    .post("/api/admin/plugins/:slug/releases/:releaseId/review", async ({ params, body, request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      if (!canReviewCommunityPlugin(actor)) {
        set.status = actor ? 403 : 401;
        return { error: "Admin or owner role required" };
      }
      const parsed = reviewReleaseSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid review payload" };
      }
      const foundPlugin = await db.select().from(plugins).where(eq(plugins.slug, params.slug)).limit(1);
      const plugin = foundPlugin[0];
      if (!plugin) {
        set.status = 404;
        return { error: "Plugin not found" };
      }
      if (plugin.tier === "official" && !canManageOfficialPlugin(actor)) {
        set.status = 403;
        return { error: "Only owners can approve official plugin releases" };
      }
      const foundRelease = await db
        .select()
        .from(pluginReleases)
        .where(and(eq(pluginReleases.id, params.releaseId), eq(pluginReleases.pluginSlug, plugin.slug)))
        .limit(1);
      if (!foundRelease[0]) {
        set.status = 404;
        return { error: "Release not found" };
      }
      if (foundRelease[0].status !== "pending_review") {
        set.status = 409;
        return { error: `Release is ${foundRelease[0].status}, not pending_review` };
      }

      const now = new Date();
      const nextStatus = parsed.data.decision === "approve" ? "published" : "rejected";
      let snapshotSeq: number | null = null;
      try {
        snapshotSeq = await db.transaction(async (tx) => {
          if (parsed.data.decision === "approve") await acquireCatalogLock(tx, plugin.tier);
          const updated = await tx
            .update(pluginReleases)
            .set({
              status: nextStatus,
              reviewNote: parsed.data.note ?? null,
              reviewedBy: actor!.id,
              publishedAt: parsed.data.decision === "approve" ? now : null,
            })
            .where(
              and(
                eq(pluginReleases.id, params.releaseId),
                eq(pluginReleases.pluginSlug, plugin.slug),
                eq(pluginReleases.status, "pending_review"),
              ),
            )
            .returning();
          if (updated.length === 0) throw new RouteRefusal(409, "Release is no longer pending_review");
          if (parsed.data.decision !== "approve") return null;
          return (await rebuildCatalogSnapshotInTransaction(tx, plugin.tier, keyFor(plugin.tier), now)).seq;
        });
      } catch (error) {
        return refusalResponse(error, set);
      }

      await recordAudit(db, actor, `plugin.release.${parsed.data.decision}`, "plugin_release", params.releaseId, {
        slug: plugin.slug,
        version: foundRelease[0].version,
        note: parsed.data.note ?? null,
      });

      return { ok: true, status: nextStatus, snapshotSeq };
    })
    .post("/api/admin/plugins/:slug/revoke", async ({ params, body, request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      if (!canReviewCommunityPlugin(actor)) {
        set.status = actor ? 403 : 401;
        return { error: "Admin or owner role required" };
      }
      const parsed = revokeSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid revocation payload" };
      }
      const foundPlugin = await db.select().from(plugins).where(eq(plugins.slug, params.slug)).limit(1);
      const plugin = foundPlugin[0];
      if (!plugin) {
        set.status = 404;
        return { error: "Plugin not found" };
      }
      if (parsed.data.severity === "kill" && !canKillPlugin(actor)) {
        set.status = 403;
        return { error: "Only owners can issue kill revocations" };
      }
      if (plugin.tier === "official" && !canManageOfficialPlugin(actor)) {
        set.status = 403;
        return { error: "Only owners can revoke official plugins" };
      }

      const matchingArtifacts = await db
        .select({ releaseId: pluginArtifacts.releaseId })
        .from(pluginArtifacts)
        .innerJoin(pluginReleases, eq(pluginArtifacts.releaseId, pluginReleases.id))
        .where(
          and(
            eq(pluginArtifacts.sha256, parsed.data.sha256),
            eq(pluginReleases.pluginSlug, plugin.slug),
          ),
        );
      const inTrustedHistory = (plugin.trustedHistory ?? []).includes(parsed.data.sha256);
      if (matchingArtifacts.length === 0 && !inTrustedHistory) {
        set.status = 404;
        return { error: `No artifact with that sha256 belongs to ${plugin.slug}` };
      }

      const now = new Date();
      let snapshotSeq: number;
      try {
        snapshotSeq = await db.transaction(async (tx) => {
          await acquireCatalogLock(tx, plugin.tier);
          const existing = await tx
            .select()
            .from(pluginRevocations)
            .where(
              and(
                eq(pluginRevocations.pluginSlug, plugin.slug),
                eq(pluginRevocations.sha256, parsed.data.sha256),
              ),
            )
            .limit(1);
          if (existing[0]?.severity === "kill" && !canKillPlugin(actor)) {
            throw new RouteRefusal(403, "Only owners can change a kill revocation");
          }
          await tx
            .insert(pluginRevocations)
            .values({
              id: randomUUID(),
              pluginSlug: plugin.slug,
              sha256: parsed.data.sha256,
              severity: parsed.data.severity,
              reason: parsed.data.reason,
              createdBy: actor!.id,
              createdAt: now,
            })
            .onConflictDoUpdate({
              target: [pluginRevocations.pluginSlug, pluginRevocations.sha256],
              set: { severity: parsed.data.severity, reason: parsed.data.reason, createdBy: actor!.id },
            });

          const releaseIds = [...new Set(matchingArtifacts.map((art) => art.releaseId))];
          if (releaseIds.length > 0) {
            const revocationRows = await tx
              .select({ sha256: pluginRevocations.sha256, severity: pluginRevocations.severity })
              .from(pluginRevocations)
              .where(eq(pluginRevocations.pluginSlug, plugin.slug));
            const severityBySha = new Map(revocationRows.map((row) => [row.sha256, row.severity]));
            const releaseArtifacts = await tx
              .select({ releaseId: pluginArtifacts.releaseId, sha256: pluginArtifacts.sha256 })
              .from(pluginArtifacts)
              .where(inArray(pluginArtifacts.releaseId, releaseIds));
            for (const releaseId of releaseIds) {
              const shas = releaseArtifacts.filter((row) => row.releaseId === releaseId).map((row) => row.sha256);
              if (shas.length === 0 || !shas.every((sha) => severityBySha.has(sha))) continue;
              const status = shas.some((sha) => severityBySha.get(sha) === "kill") ? "killed" : "yanked";
              await tx
                .update(pluginReleases)
                .set({ status })
                .where(and(eq(pluginReleases.id, releaseId), eq(pluginReleases.pluginSlug, plugin.slug)));
            }
          }
          return (await rebuildCatalogSnapshotInTransaction(tx, plugin.tier, keyFor(plugin.tier), now)).seq;
        });
      } catch (error) {
        return refusalResponse(error, set);
      }
      await recordAudit(db, actor, `plugin.revoke.${parsed.data.severity}`, "plugin", plugin.slug, {
        sha256: parsed.data.sha256,
        reason: parsed.data.reason,
      });

      return { ok: true, severity: parsed.data.severity, snapshotSeq };
    });
}
