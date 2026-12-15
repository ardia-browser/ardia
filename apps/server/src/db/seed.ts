import { and, eq, sql } from "drizzle-orm";
import type { KeyMaterial } from "../config.ts";
import { createPostgresDatabase, type AppDatabase } from "./client.ts";
import { runMigrations } from "./migrate.ts";
import {
  pluginArtifacts,
  pluginReleases,
  plugins,
  type LegacyInstallJson,
  type TelemetryDisclosureJson,
} from "./schema.ts";
import {
  acquireCatalogLock,
  CATALOG_LOCK_NAMESPACE,
  hasCatalogSnapshot,
  rebuildCatalogSnapshotInTransaction,
  type DbTransaction,
} from "../marketplace/catalog.ts";
import bootstrap from "../marketplace/official-bootstrap.json";

type BootstrapArtifact = { file: string; sha256: string | null; url?: string };
type BootstrapPlugin = {
  manifest: number;
  name: string;
  title: string;
  blurb: string;
  icon: string;
  version: string;
  release?: string;
  artifacts: Record<string, BootstrapArtifact>;
  preselected?: boolean;
  legacyInstall?: LegacyInstallJson;
  telemetry?: TelemetryDisclosureJson;
  anchorAliases?: string[];
  reservedPrograms?: string[];
  example?: string;
  trusted?: { artifacts?: string[] };
};
type BootstrapComingSoon = { name: string; title: string; blurb: string; icon: string; experiment: string };
export type OfficialBootstrap = {
  officialKeys: { keyId: string; publicKeyHex: string }[];
  catalog: { version: number; plugins: BootstrapPlugin[]; comingSoon: BootstrapComingSoon[] };
};

export const OFFICIAL_BOOTSTRAP = bootstrap as OfficialBootstrap;

const PLUGIN_LISTING: Record<string, { homepage?: string; sourceRepo?: string; categories: string[]; keywords: string[]; requires?: string; changelog?: string }> = {
  cli: {
    homepage: "https://ardia.dev/cli",
    sourceRepo: "ardia-browser/plugins",
    categories: ["developer", "automation"],
    keywords: ["cli", "terminal", "automation", "agent"],
    requires: "0.2.50",
    changelog: "Plugins v3 manifest and cross-platform CLI artifacts.",
  },
  ai: { categories: ["ai", "productivity"], keywords: ["ai", "chat", "claude"] },
};

const SEED_LOCK_KEY = 3;

export async function seedOfficialMarketplace(
  db: AppDatabase,
  keys: { officialKey: KeyMaterial; communityKey: KeyMaterial },
  source: OfficialBootstrap = OFFICIAL_BOOTSTRAP,
  now = new Date(),
): Promise<boolean> {
  const { plugins: pinned, comingSoon } = source.catalog;
  return db.transaction(async (tx: DbTransaction) => {
    await tx.execute(sql`SELECT pg_advisory_xact_lock(${CATALOG_LOCK_NAMESPACE}, ${SEED_LOCK_KEY})`);
    await acquireCatalogLock(tx, "official");
    let inserted = 0;

    for (const plugin of pinned) {
      const listing = PLUGIN_LISTING[plugin.name] ?? { categories: [], keywords: [] };
      const rows = await tx
        .insert(plugins)
        .values({
          slug: plugin.name,
          tier: "official" as const,
          title: plugin.title,
          blurb: plugin.blurb,
          icon: plugin.icon,
          homepage: listing.homepage ?? null,
          sourceRepo: listing.sourceRepo?.toLowerCase() ?? null,
          categories: listing.categories,
          keywords: listing.keywords,
          preselected: plugin.preselected === true,
          reservedPrograms: plugin.reservedPrograms ?? [],
          legacyInstall: plugin.legacyInstall ?? null,
          anchorAliases: plugin.anchorAliases ?? [],
          telemetry: plugin.telemetry ?? null,
          example: plugin.example ?? null,
          trustedHistory: plugin.trusted?.artifacts ?? [],
          comingSoon: false,
          createdAt: now,
          updatedAt: now,
        })
        .onConflictDoNothing()
        .returning();
      inserted += rows.length;
    }

    for (const soon of comingSoon) {
      const listing = PLUGIN_LISTING[soon.name] ?? { categories: [], keywords: [] };
      const rows = await tx
        .insert(plugins)
        .values({
          slug: soon.name,
          tier: "official" as const,
          title: soon.title,
          blurb: soon.blurb,
          icon: soon.icon,
          categories: listing.categories,
          keywords: listing.keywords,
          experiment: soon.experiment,
          comingSoon: true,
          createdAt: now,
          updatedAt: now,
        })
        .onConflictDoNothing()
        .returning();
      inserted += rows.length;
    }

    for (const plugin of pinned) {
      const listing = PLUGIN_LISTING[plugin.name];
      const releaseId = `rel-${plugin.name}-${plugin.version}`;
      const baseReleaseUrl = plugin.release ?? null;
      const artifacts = Object.entries(plugin.artifacts).flatMap(([platform, artifact]) => {
        const downloadUrl = artifact.url ?? (baseReleaseUrl ? `${baseReleaseUrl}/${artifact.file}` : null);
        if (!artifact.sha256 || !downloadUrl) return [];
        return [
          {
            id: `art-${plugin.name}-${plugin.version}-${platform}`,
            releaseId,
            platform,
            file: artifact.file,
            downloadUrl,
            sha256: artifact.sha256,
            sizeBytes: 0,
            createdAt: now,
          },
        ];
      });
      if (artifacts.length === 0) continue;
      const owner = await tx.select({ tier: plugins.tier }).from(plugins).where(eq(plugins.slug, plugin.name)).limit(1);
      if (owner[0]?.tier !== "official") continue;
      const releaseRows = await tx
        .insert(pluginReleases)
        .values({
          id: releaseId,
          pluginSlug: plugin.name,
          version: plugin.version,
          manifestVersion: plugin.manifest,
          requires: listing?.requires ?? null,
          changelog: listing?.changelog ?? "",
          sourceType: "github_release",
          sourceRef: `${plugin.name}-v${plugin.version}`,
          releaseUrl: baseReleaseUrl,
          status: "published",
          publishedAt: now,
          createdAt: now,
        })
        .onConflictDoNothing()
        .returning();
      inserted += releaseRows.length;
      const release = await tx
        .select({ id: pluginReleases.id })
        .from(pluginReleases)
        .where(and(eq(pluginReleases.id, releaseId), eq(pluginReleases.pluginSlug, plugin.name)))
        .limit(1);
      if (!release[0]) continue;
      const artifactRows = await tx
        .insert(pluginArtifacts)
        .values(artifacts)
        .onConflictDoNothing()
        .returning();
      inserted += artifactRows.length;
    }

    if (inserted > 0 || !(await hasCatalogSnapshot(tx, "official"))) {
      await rebuildCatalogSnapshotInTransaction(tx, "official", keys.officialKey, now);
    }
    if (!(await hasCatalogSnapshot(tx, "community"))) {
      await rebuildCatalogSnapshotInTransaction(tx, "community", keys.communityKey, now);
    }
    return inserted > 0;
  });
}

if (import.meta.main) {
  const { loadConfig } = await import("../config.ts");
  const config = loadConfig();
  if (!config.databaseUrl) {
    console.error("DATABASE_URL is required");
    process.exit(1);
  }
  const handle = createPostgresDatabase(config.databaseUrl);
  try {
    await runMigrations(handle.sql);
    const seeded = await seedOfficialMarketplace(handle.db, {
      officialKey: config.officialKey,
      communityKey: config.communityKey,
    });
    console.log(seeded ? "reconciled official marketplace" : "official marketplace already up to date");
  } finally {
    await handle.close();
  }
}
