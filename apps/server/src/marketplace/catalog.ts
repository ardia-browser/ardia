import { randomUUID } from "node:crypto";
import { and, desc, eq, inArray, lte, sql } from "drizzle-orm";
import type { KeyMaterial } from "../config.ts";
import type { AppDatabase } from "../db/client.ts";
import {
  catalogSnapshots,
  pluginArtifacts,
  pluginReleases,
  pluginRevocations,
  plugins,
  type PluginTier,
} from "../db/schema.ts";
import { rawPublicKeyHex, sha256Hex, signCatalogPayload, verifyCatalogSignature } from "./crypto.ts";
import { compareVersions, githubReleaseDownloadBase, type ResolvableRelease } from "./semver.ts";

const DAY_MS = 24 * 60 * 60 * 1000;
const CATALOG_TTL_DAYS = 14;
export const CATALOG_REFRESH_MARGIN_MS = 2 * DAY_MS;
export const CATALOG_LOCK_NAMESPACE = 7_494_103;
export const MAX_SIGNED_CATALOG_BYTES = 4 * 1024 * 1024;
export const SIGNED_RELEASES_PER_PLUGIN = 10;
export const KEPT_SNAPSHOTS_PER_TIER = 20;
export const TRUSTED_RELEASES_PER_PLUGIN = 50;
export const OVERSIZE_RETRY_MS = 10 * 60 * 1000;

export type DbTransaction = Parameters<Parameters<AppDatabase["transaction"]>[0]>[0];
export type DbExecutor = AppDatabase | DbTransaction;

export type CatalogReleaseEntry = {
  id: string;
  version: string;
  manifestVersion: number;
  requires: string | null;
  maxArdia: string | null;
  changelog: string;
  sourceType: string;
  sourceRef: string | null;
  releaseUrl: string | null;
  publishedAt: string | null;
  artifacts: Record<
    string,
    {
      file: string;
      url: string;
      sha256: string;
      size: number;
      mirrorKey?: string | null;
    }
  >;
};

export type CatalogPluginEntry = {
  manifest: number;
  name: string;
  tier: PluginTier;
  title: string;
  blurb: string;
  icon: string;
  homepage: string | null;
  sourceRepo: string | null;
  categories: string[];
  keywords: string[];
  version: string;
  release: string | null;
  artifacts: CatalogReleaseEntry["artifacts"];
  releases: CatalogReleaseEntry[];
  preselected?: boolean;
  legacyInstall?: { program: string; root: string; current: string } | null;
  telemetry?: { title: string; items: string[] } | null;
  anchorAliases?: string[];
  reservedPrograms?: string[];
  example?: string | null;
  trusted?: { artifacts: string[] };
};

export type SignedCatalogReleaseEntry = Omit<CatalogReleaseEntry, "changelog">;

export type SignedCatalogPluginEntry = Omit<CatalogPluginEntry, "releases"> & {
  releases: SignedCatalogReleaseEntry[];
};

export type SignedCatalogPayload = {
  version: 1;
  schemaVersion: 1;
  tier: PluginTier;
  keyId: string;
  publicKeyHex: string;
  seq: number;
  publishedAt: string;
  expiresAt: string;
  plugins: SignedCatalogPluginEntry[];
  comingSoon: {
    name: string;
    title: string;
    blurb: string;
    icon: string;
    experiment: string;
  }[];
  revoked: {
    name: string;
    sha256: string;
    severity: "yank" | "kill";
    reason: string;
    createdAt: string;
  }[];
};

export async function loadTierCatalogData(db: DbExecutor, tier: PluginTier) {
  const pluginRows = await db.select().from(plugins).where(eq(plugins.tier, tier));
  const tierSlugList = pluginRows.map((row) => row.slug);
  const releaseRows = tierSlugList.length
    ? await db
        .select()
        .from(pluginReleases)
        .where(and(eq(pluginReleases.status, "published"), inArray(pluginReleases.pluginSlug, tierSlugList)))
    : [];
  const artifactRows = releaseRows.length
    ? await db
        .select()
        .from(pluginArtifacts)
        .where(inArray(pluginArtifacts.releaseId, releaseRows.map((release) => release.id)))
    : [];
  const revocationRows = tierSlugList.length
    ? await db.select().from(pluginRevocations).where(inArray(pluginRevocations.pluginSlug, tierSlugList))
    : [];

  const revokedByPlugin = new Map<string, Set<string>>();
  for (const revocation of revocationRows) {
    const set = revokedByPlugin.get(revocation.pluginSlug) ?? new Set<string>();
    set.add(revocation.sha256);
    revokedByPlugin.set(revocation.pluginSlug, set);
  }

  const artifactsByRelease = new Map<string, (typeof artifactRows)[number][]>();
  for (const artifact of artifactRows) {
    const list = artifactsByRelease.get(artifact.releaseId) ?? [];
    list.push(artifact);
    artifactsByRelease.set(artifact.releaseId, list);
  }

  const releasesByPlugin = new Map<string, CatalogReleaseEntry[]>();
  for (const release of releaseRows) {
    const revokedShas = revokedByPlugin.get(release.pluginSlug);
    const items = (artifactsByRelease.get(release.id) ?? []).filter(
      (item) => !revokedShas?.has(item.sha256),
    );
    if (items.length === 0) continue;
    const artifacts: CatalogReleaseEntry["artifacts"] = {};
    for (const item of items) {
      artifacts[item.platform] = {
        file: item.file,
        url: item.downloadUrl,
        sha256: item.sha256,
        size: Number(item.sizeBytes),
        mirrorKey: item.mirrorKey,
      };
    }
    const list = releasesByPlugin.get(release.pluginSlug) ?? [];
    list.push({
      id: release.id,
      version: release.version,
      manifestVersion: release.manifestVersion,
      requires: release.requires,
      maxArdia: release.maxArdia,
      changelog: release.changelog,
      sourceType: release.sourceType,
      sourceRef: release.sourceRef,
      releaseUrl: release.releaseUrl,
      publishedAt: release.publishedAt?.toISOString() ?? null,
      artifacts,
    });
    releasesByPlugin.set(release.pluginSlug, list);
  }

  const catalogPlugins: CatalogPluginEntry[] = [];
  const comingSoon: SignedCatalogPayload["comingSoon"] = [];
  const tierSlugs = new Set<string>();

  for (const row of pluginRows.sort((a, b) => a.slug.localeCompare(b.slug))) {
    tierSlugs.add(row.slug);
    if (row.comingSoon && row.experiment) {
      comingSoon.push({
        name: row.slug,
        title: row.title,
        blurb: row.blurb,
        icon: row.icon,
        experiment: row.experiment,
      });
      continue;
    }
    const releases = (releasesByPlugin.get(row.slug) ?? []).sort((a, b) =>
      compareVersions(b.version, a.version),
    );
    const latest = releases[0];
    if (!latest) continue;

    const entry: CatalogPluginEntry = {
      manifest: latest.manifestVersion,
      name: row.slug,
      tier: row.tier,
      title: row.title,
      blurb: row.blurb,
      icon: row.icon,
      homepage: row.homepage,
      sourceRepo: row.sourceRepo,
      categories: row.categories ?? [],
      keywords: row.keywords ?? [],
      version: latest.version,
      release: githubReleaseDownloadBase(latest.releaseUrl),
      artifacts: latest.artifacts,
      releases,
    };
    if (row.tier === "official") {
      if (row.preselected) entry.preselected = true;
      if (row.legacyInstall) entry.legacyInstall = row.legacyInstall;
      if (row.telemetry) entry.telemetry = row.telemetry;
      if (row.anchorAliases?.length) entry.anchorAliases = row.anchorAliases;
      if (row.reservedPrograms?.length) entry.reservedPrograms = row.reservedPrograms;
      if (row.example) entry.example = row.example;
      const revokedShas = revokedByPlugin.get(row.slug);
      const trusted = [
        ...new Set([
          ...(row.trustedHistory ?? []),
          ...releases
            .slice(0, TRUSTED_RELEASES_PER_PLUGIN)
            .flatMap((release) => Object.values(release.artifacts).map((artifact) => artifact.sha256)),
        ]),
      ].filter((sha) => !revokedShas?.has(sha));
      if (trusted.length) entry.trusted = { artifacts: trusted };
    }
    catalogPlugins.push(entry);
  }

  const revoked = revocationRows
    .filter((r) => tierSlugs.has(r.pluginSlug))
    .map((r) => ({
      name: r.pluginSlug,
      sha256: r.sha256,
      severity: r.severity,
      reason: r.reason,
      createdAt: r.createdAt.toISOString(),
    }));

  return { catalogPlugins, comingSoon, revoked };
}

function catalogLockKey(tier: PluginTier): number {
  return tier === "official" ? 1 : 2;
}

const verifiedSnapshots = new Map<string, boolean>();

function signedWithCurrentKey(
  row: { id: string; keyId: string; payloadJson: string; signature: string },
  key: KeyMaterial,
): boolean {
  if (row.keyId !== key.keyId) return false;
  const cacheKey = `${row.id}\n${key.keyId}\n${key.publicKeyPem}`;
  const cached = verifiedSnapshots.get(cacheKey);
  if (cached !== undefined) return cached;
  const valid = verifyCatalogSignature(row.payloadJson, row.signature, key.publicKeyPem);
  if (verifiedSnapshots.size >= 64) verifiedSnapshots.clear();
  verifiedSnapshots.set(cacheKey, valid);
  return valid;
}

function isFresh(
  row: { id: string; keyId: string; expiresAt: Date; payloadJson: string; signature: string },
  key: KeyMaterial,
  now: Date,
): boolean {
  return row.expiresAt.getTime() - now.getTime() > CATALOG_REFRESH_MARGIN_MS && signedWithCurrentKey(row, key);
}

async function latestSnapshotRow(db: DbExecutor, tier: PluginTier) {
  const rows = await db
    .select()
    .from(catalogSnapshots)
    .where(eq(catalogSnapshots.tier, tier))
    .orderBy(desc(catalogSnapshots.seq))
    .limit(1);
  return rows[0] ?? null;
}

export class CatalogTooLargeError extends Error {
  constructor(tier: PluginTier, bytes: number) {
    super(`${tier} catalog payload is ${bytes} bytes, over the ${MAX_SIGNED_CATALOG_BYTES} byte limit`);
    this.name = "CatalogTooLargeError";
  }
}

function toSignedPlugin(plugin: CatalogPluginEntry): SignedCatalogPluginEntry {
  return {
    ...plugin,
    releases: plugin.releases
      .slice(0, SIGNED_RELEASES_PER_PLUGIN)
      .map(({ changelog: _changelog, ...release }) => release),
  };
}

async function writeSnapshot(tx: DbExecutor, tier: PluginTier, key: KeyMaterial, now: Date) {
  const previous = await latestSnapshotRow(tx, tier);
  const nextSeq = (previous?.seq ?? 0) + 1;
  const expiresAt = new Date(now.getTime() + CATALOG_TTL_DAYS * DAY_MS);
  const { catalogPlugins, comingSoon, revoked } = await loadTierCatalogData(tx, tier);

  const payload: SignedCatalogPayload = {
    version: 1,
    schemaVersion: 1,
    tier,
    keyId: key.keyId,
    publicKeyHex: rawPublicKeyHex(key.publicKeyPem),
    seq: nextSeq,
    publishedAt: now.toISOString(),
    expiresAt: expiresAt.toISOString(),
    plugins: catalogPlugins.map(toSignedPlugin),
    comingSoon,
    revoked,
  };

  const payloadJson = JSON.stringify(payload);
  const payloadBytes = Buffer.byteLength(payloadJson, "utf8");
  if (payloadBytes > MAX_SIGNED_CATALOG_BYTES) {
    const error = new CatalogTooLargeError(tier, payloadBytes);
    console.error(`[marketplace] refusing to sign: ${error.message}`);
    throw error;
  }
  const signature = signCatalogPayload(payloadJson, key.privateKeyPem);
  const etag = `"${sha256Hex(payloadJson).slice(0, 24)}"`;

  const row = {
    id: randomUUID(),
    tier,
    seq: nextSeq,
    keyId: key.keyId,
    etag,
    publishedAt: now,
    expiresAt,
    payloadJson,
    signature,
  };

  await tx.insert(catalogSnapshots).values(row);
  await tx
    .delete(catalogSnapshots)
    .where(and(eq(catalogSnapshots.tier, tier), lte(catalogSnapshots.seq, nextSeq - KEPT_SNAPSHOTS_PER_TIER)));
  return row;
}

export async function acquireCatalogLock(tx: DbExecutor, tier: PluginTier) {
  await tx.execute(sql`SELECT pg_advisory_xact_lock(${CATALOG_LOCK_NAMESPACE}, ${catalogLockKey(tier)})`);
}

async function withCatalogLock<T>(
  db: AppDatabase,
  tier: PluginTier,
  work: (tx: DbExecutor) => Promise<T>,
): Promise<T> {
  return db.transaction(async (tx: DbTransaction) => {
    await acquireCatalogLock(tx, tier);
    return work(tx);
  });
}

export async function rebuildCatalogSnapshotInTransaction(
  tx: DbTransaction,
  tier: PluginTier,
  key: KeyMaterial,
  now = new Date(),
) {
  await acquireCatalogLock(tx, tier);
  return writeSnapshot(tx, tier, key, now);
}

export async function hasCatalogSnapshot(db: DbExecutor, tier: PluginTier): Promise<boolean> {
  return (await latestSnapshotRow(db, tier)) !== null;
}

export async function rebuildCatalogSnapshot(
  db: AppDatabase,
  tier: PluginTier,
  key: KeyMaterial,
  now = new Date(),
) {
  return withCatalogLock(db, tier, (tx) => writeSnapshot(tx, tier, key, now));
}

const oversizeUntil = new Map<string, number>();

export function clearOversizeBackoff(): void {
  oversizeUntil.clear();
}

export async function getLatestSnapshot(
  db: AppDatabase,
  tier: PluginTier,
  key: KeyMaterial,
  now = new Date(),
) {
  const current = await latestSnapshotRow(db, tier);
  if (current && isFresh(current, key, now)) return current;
  const backoffKey = `${tier}\n${key.keyId}`;
  if (current && (oversizeUntil.get(backoffKey) ?? 0) > now.getTime()) return current;
  try {
    const rebuilt = await withCatalogLock(db, tier, async (tx) => {
      const latest = await latestSnapshotRow(tx, tier);
      if (latest && isFresh(latest, key, now)) return latest;
      return writeSnapshot(tx, tier, key, now);
    });
    oversizeUntil.delete(backoffKey);
    return rebuilt;
  } catch (error) {
    if (!(error instanceof CatalogTooLargeError)) throw error;
    oversizeUntil.set(backoffKey, now.getTime() + OVERSIZE_RETRY_MS);
    const fallback = await latestSnapshotRow(db, tier);
    if (fallback) return fallback;
    throw error;
  }
}

export function toResolvableReleases(releases: CatalogReleaseEntry[]): ResolvableRelease[] {
  return releases.map((release) => ({
    id: release.id,
    version: release.version,
    manifestVersion: release.manifestVersion,
    requires: release.requires,
    maxArdia: release.maxArdia,
    changelog: release.changelog,
    sourceType: release.sourceType,
    sourceRef: release.sourceRef,
    releaseUrl: release.releaseUrl,
    publishedAt: release.publishedAt,
    artifacts: Object.fromEntries(
      Object.entries(release.artifacts).map(([platform, artifact]) => [
        platform,
        {
          platform,
          file: artifact.file,
          downloadUrl: artifact.url,
          sha256: artifact.sha256,
          sizeBytes: artifact.size,
        },
      ]),
    ),
  }));
}
