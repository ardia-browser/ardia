import {
  bigint,
  bigserial,
  boolean,
  index,
  integer,
  jsonb,
  pgTable,
  primaryKey,
  text,
  timestamp,
  uniqueIndex,
} from "drizzle-orm/pg-core";

export const user = pgTable("user", {
  id: text("id").primaryKey(),
  name: text("name").notNull(),
  email: text("email").notNull().unique(),
  emailVerified: boolean("email_verified").notNull().default(false),
  image: text("image"),
  role: text("role").notNull().default("member"),
  banned: boolean("banned").notNull().default(false),
  banReason: text("ban_reason"),
  banExpires: timestamp("ban_expires", { withTimezone: true }),
  isAnonymous: boolean("is_anonymous").notNull().default(false),
  analyticsOptIn: boolean("analytics_opt_in").notNull().default(true),
  legacyInstallId: text("legacy_install_id").unique(),
  migratedFromLegacyAt: timestamp("migrated_from_legacy_at", { withTimezone: true }),
  kdf: text("kdf"),
  createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
});

export const anonInstallLinks = pgTable(
  "anon_install_links",
  {
    installId: text("install_id").primaryKey(),
    userId: text("user_id")
      .notNull()
      .references(() => user.id, { onDelete: "cascade" }),
    platform: text("platform").notNull().default("desktop"),
    legacyDisplayName: text("legacy_display_name").notNull(),
    migratedFromLegacy: boolean("migrated_from_legacy").notNull().default(true),
    pendingClaim: boolean("pending_claim").notNull().default(false),
    linkedAt: timestamp("linked_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("anon_install_links_user_id_idx").on(table.userId)],
);

export const session = pgTable(
  "session",
  {
    id: text("id").primaryKey(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    token: text("token").notNull().unique(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
    ipAddress: text("ip_address"),
    userAgent: text("user_agent"),
    userId: text("user_id")
      .notNull()
      .references(() => user.id, { onDelete: "cascade" }),
    impersonatedBy: text("impersonated_by"),
  },
  (table) => [index("session_user_id_idx").on(table.userId)],
);

export const account = pgTable(
  "account",
  {
    id: text("id").primaryKey(),
    accountId: text("account_id").notNull(),
    providerId: text("provider_id").notNull(),
    userId: text("user_id")
      .notNull()
      .references(() => user.id, { onDelete: "cascade" }),
    accessToken: text("access_token"),
    refreshToken: text("refresh_token"),
    idToken: text("id_token"),
    accessTokenExpiresAt: timestamp("access_token_expires_at", { withTimezone: true }),
    refreshTokenExpiresAt: timestamp("refresh_token_expires_at", { withTimezone: true }),
    scope: text("scope"),
    password: text("password"),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("account_user_id_idx").on(table.userId)],
);

export const verification = pgTable(
  "verification",
  {
    id: text("id").primaryKey(),
    identifier: text("identifier").notNull(),
    value: text("value").notNull(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("verification_identifier_idx").on(table.identifier)],
);

export type PluginTier = "official" | "community";
export type ReleaseSourceType = "github_release" | "direct_url" | "hosted";
export type ReleaseStatus = "draft" | "pending_review" | "published" | "rejected" | "yanked" | "killed";
export type RevocationSeverity = "yank" | "kill";

export type LegacyInstallJson = {
  program: string;
  root: string;
  current: string;
};

export type TelemetryDisclosureJson = {
  title: string;
  items: string[];
};

export const plugins = pgTable(
  "plugins",
  {
    slug: text("slug").primaryKey(),
    tier: text("tier").$type<PluginTier>().notNull().default("community"),
    ownerUserId: text("owner_user_id").references(() => user.id, { onDelete: "set null" }),
    title: text("title").notNull(),
    blurb: text("blurb").notNull().default(""),
    icon: text("icon").notNull().default("puzzlepiece"),
    homepage: text("homepage"),
    sourceRepo: text("source_repo"),
    categories: jsonb("categories").$type<string[]>().notNull().default([]),
    keywords: jsonb("keywords").$type<string[]>().notNull().default([]),
    preselected: boolean("preselected").notNull().default(false),
    reservedPrograms: jsonb("reserved_programs").$type<string[]>().notNull().default([]),
    legacyInstall: jsonb("legacy_install").$type<LegacyInstallJson | null>(),
    anchorAliases: jsonb("anchor_aliases").$type<string[]>().notNull().default([]),
    telemetry: jsonb("telemetry").$type<TelemetryDisclosureJson | null>(),
    example: text("example"),
    trustedHistory: jsonb("trusted_history").$type<string[]>().notNull().default([]),
    experiment: text("experiment"),
    comingSoon: boolean("coming_soon").notNull().default(false),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    index("plugins_tier_idx").on(table.tier),
    index("plugins_owner_idx").on(table.ownerUserId),
    index("plugins_repo_idx").on(table.sourceRepo),
  ],
);

export const pluginReleases = pgTable(
  "plugin_releases",
  {
    id: text("id").primaryKey(),
    pluginSlug: text("plugin_slug")
      .notNull()
      .references(() => plugins.slug, { onDelete: "cascade" }),
    version: text("version").notNull(),
    manifestVersion: integer("manifest_version").notNull().default(3),
    requires: text("requires"),
    maxArdia: text("max_ardia"),
    changelog: text("changelog").notNull().default(""),
    sourceType: text("source_type").$type<ReleaseSourceType>().notNull().default("github_release"),
    sourceRef: text("source_ref"),
    releaseUrl: text("release_url"),
    status: text("status").$type<ReleaseStatus>().notNull().default("pending_review"),
    reviewNote: text("review_note"),
    reviewedBy: text("reviewed_by").references(() => user.id, { onDelete: "set null" }),
    publishedAt: timestamp("published_at", { withTimezone: true }),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    uniqueIndex("plugin_releases_slug_version_idx").on(table.pluginSlug, table.version),
    index("plugin_releases_status_idx").on(table.status),
  ],
);

export const pluginArtifacts = pgTable(
  "plugin_artifacts",
  {
    id: text("id").primaryKey(),
    releaseId: text("release_id")
      .notNull()
      .references(() => pluginReleases.id, { onDelete: "cascade" }),
    platform: text("platform").notNull(),
    file: text("file").notNull(),
    downloadUrl: text("download_url").notNull(),
    mirrorKey: text("mirror_key"),
    sha256: text("sha256").notNull(),
    sizeBytes: bigint("size_bytes", { mode: "number" }).notNull().default(0),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    uniqueIndex("plugin_artifacts_release_platform_idx").on(table.releaseId, table.platform),
    index("plugin_artifacts_sha256_idx").on(table.sha256),
  ],
);

export const pluginRevocations = pgTable(
  "plugin_revocations",
  {
    id: text("id").primaryKey(),
    pluginSlug: text("plugin_slug")
      .notNull()
      .references(() => plugins.slug, { onDelete: "cascade" }),
    sha256: text("sha256").notNull(),
    severity: text("severity").$type<RevocationSeverity>().notNull(),
    reason: text("reason").notNull(),
    createdBy: text("created_by").references(() => user.id, { onDelete: "set null" }),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    uniqueIndex("plugin_revocations_slug_sha_idx").on(table.pluginSlug, table.sha256),
  ],
);

export const catalogSnapshots = pgTable(
  "catalog_snapshots",
  {
    id: text("id").primaryKey(),
    tier: text("tier").$type<PluginTier>().notNull(),
    seq: integer("seq").notNull(),
    keyId: text("key_id").notNull(),
    etag: text("etag").notNull(),
    publishedAt: timestamp("published_at", { withTimezone: true }).notNull(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    payloadJson: text("payload_json").notNull(),
    signature: text("signature").notNull(),
  },
  (table) => [
    uniqueIndex("catalog_snapshots_tier_seq_idx").on(table.tier, table.seq),
  ],
);

export const auditLog = pgTable(
  "audit_log",
  {
    id: text("id").primaryKey(),
    actorUserId: text("actor_user_id").references(() => user.id, { onDelete: "set null" }),
    action: text("action").notNull(),
    targetType: text("target_type").notNull(),
    targetId: text("target_id").notNull(),
    detail: jsonb("detail").$type<Record<string, unknown>>().notNull().default({}),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("audit_log_created_at_idx").on(table.createdAt)],
);

export const vaultKeys = pgTable("vault_keys", {
  userId: text("user_id")
    .primaryKey()
    .references(() => user.id, { onDelete: "cascade" }),
  keyVersion: integer("key_version").notNull(),
  wrappedKey: text("wrapped_key").notNull(),
  createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
});

export const vaultCursors = pgTable("vault_cursors", {
  userId: text("user_id")
    .primaryKey()
    .references(() => user.id, { onDelete: "cascade" }),
  revision: bigint("revision", { mode: "number" }).notNull().default(0),
});

export const vaultItems = pgTable(
  "vault_items",
  {
    userId: text("user_id")
      .notNull()
      .references(() => user.id, { onDelete: "cascade" }),
    itemId: text("item_id").notNull(),
    kind: text("kind").notNull(),
    version: integer("version").notNull(),
    revision: bigint("revision", { mode: "number" }).notNull(),
    deleted: boolean("deleted").notNull().default(false),
    data: text("data").notNull(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ columns: [table.userId, table.itemId] }),
    uniqueIndex("vault_items_user_revision_idx").on(table.userId, table.revision),
  ],
);

export const vaultAuditEvents = pgTable(
  "vault_audit_events",
  {
    id: bigserial("id", { mode: "number" }).primaryKey(),
    userId: text("user_id")
      .notNull()
      .references(() => user.id, { onDelete: "cascade" }),
    event: text("event").notNull(),
    itemCount: integer("item_count").notNull().default(0),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("vault_audit_events_user_idx").on(table.userId, table.id)],
);

export const schema = {
  user,
  anonInstallLinks,
  session,
  account,
  verification,
  plugins,
  pluginReleases,
  pluginArtifacts,
  pluginRevocations,
  catalogSnapshots,
  auditLog,
  vaultKeys,
  vaultCursors,
  vaultItems,
  vaultAuditEvents,
};
