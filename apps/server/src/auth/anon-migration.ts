import { randomUUID } from "node:crypto";
import { and, eq } from "drizzle-orm";
import type { AppDatabase } from "../db/client.ts";
import {
  anonInstallLinks,
  auditLog,
  plugins,
  user as userTable,
} from "../db/schema.ts";
import type { AuthUser } from "./rbac.ts";

const IDENTITY_ADJECTIVES = [
  "Agile", "Amber", "Amiable", "Astute", "Arctic", "Artful", "Autumn", "Azure",
  "Balmy", "Beaming", "Blissful", "Bold", "Bouncy", "Brave", "Breezy", "Bright",
  "Brisk", "Bubbly", "Buoyant", "Calm", "Candid", "Carefree", "Charming", "Cheerful",
  "Chipper", "Classy", "Clever", "Coastal", "Cordial", "Cosmic", "Cozy", "Crimson",
  "Curious", "Dapper", "Daring", "Dazzling", "Dreamy", "Eager", "Earnest", "Elated",
  "Electric", "Elegant", "Epic", "Fabled", "Fair", "Fearless", "Festive", "Fluent",
  "Fond", "Friendly", "Frosty", "Gallant", "Gentle", "Gilded", "Glad", "Gleaming",
  "Glowing", "Golden", "Graceful", "Grand", "Happy", "Hardy", "Harmonic", "Hearty",
  "Helpful", "Honest", "Hopeful", "Humble", "Jaunty", "Jolly", "Jovial", "Joyful",
  "Keen", "Kind", "Lively", "Loyal", "Lucky", "Lunar", "Magic", "Mellow",
  "Merry", "Mighty", "Misty", "Modest", "Mossy", "Nimble", "Noble", "Northern",
  "Ocean", "Peppy", "Placid", "Playful", "Plucky", "Polite", "Proud", "Quick",
  "Quiet", "Radiant", "Rapid", "Ready", "Regal", "Rosy", "Royal", "Rustic",
  "Serene", "Silver", "Sincere", "Snowy", "Solar", "Sparkly", "Spirited", "Steady",
  "Stellar", "Sterling", "Sunny", "Swift", "Tidy", "Tranquil", "Trusty", "Upbeat",
  "Valiant", "Velvet", "Vivid", "Warm", "Wise", "Witty", "Zany", "Zesty",
] as const;

const IDENTITY_ANIMALS = [
  "Albatross", "Alpaca", "Antelope", "Armadillo", "Badger", "Beaver", "Bison", "Bluebird",
  "Bobcat", "Buffalo", "Bunny", "Butterfly", "Camel", "Canary", "Capybara", "Caribou",
  "Cheetah", "Chickadee", "Chinchilla", "Chipmunk", "Cockatoo", "Condor", "Cardinal", "Cougar",
  "Coyote", "Crane", "Cricket", "Dingo", "Dolphin", "Dove", "Dragonfly", "Duckling",
  "Eagle", "Egret", "Elephant", "Elk", "Falcon", "Fawn", "Ferret", "Finch",
  "Firefly", "Flamingo", "Fox", "Gazelle", "Gecko", "Gibbon", "Giraffe", "Goldfinch",
  "Gopher", "Gorilla", "Grouse", "Hare", "Hawk", "Hedgehog", "Heron", "Hummingbird",
  "Ibex", "Ibis", "Iguana", "Impala", "Jackrabbit", "Jaguar", "Jay", "Kangaroo",
  "Kestrel", "Kingfisher", "Kitten", "Kiwi", "Koala", "Ladybug", "Lark", "Lemur",
  "Leopard", "Lion", "Llama", "Lobster", "Lynx", "Macaw", "Magpie", "Manatee",
  "Marmot", "Marten", "Meerkat", "Mink", "Mongoose", "Moose", "Narwhal", "Newt",
  "Nightingale", "Ocelot", "Octopus", "Oriole", "Osprey", "Ostrich", "Otter", "Owl",
  "Panda", "Panther", "Parrot", "Pelican", "Penguin", "Pheasant", "Platypus", "Puffin",
  "Puma", "Quail", "Quokka", "Rabbit", "Raccoon", "Raven", "Reindeer", "Robin",
  "Salmon", "Seahorse", "Seal", "Sparrow", "Squirrel", "Starling", "Stork", "Swallow",
  "Swan", "Tiger", "Toucan", "Turtle", "Walrus", "Whale", "Wombat", "Wren",
] as const;

export const LEGACY_INSTALL_ID_RE = /^[0-9a-zA-Z][0-9a-zA-Z_-]{5,63}$/;

export type LegacyPlatform = "desktop" | "macos" | "linux" | "windows" | "ios" | "android" | "web";

function fnv1a32(text: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

function sequence(seed: number) {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x9e3779b9) >>> 0;
    let z = state;
    z = Math.imul(z ^ (z >>> 16), 0x85ebca6b);
    z = Math.imul(z ^ (z >>> 13), 0xc2b2ae35);
    return (z ^ (z >>> 16)) >>> 0;
  };
}

export function legacyDisplayNameForInstall(installId: string): string {
  const next = sequence(fnv1a32(installId.trim().toLowerCase()));
  const adjective = IDENTITY_ADJECTIVES[next() % IDENTITY_ADJECTIVES.length]!;
  const animal = IDENTITY_ANIMALS[next() % IDENTITY_ANIMALS.length]!;
  return `${adjective} ${animal}`;
}

export function normalizeLegacyInstallId(raw: string): string | null {
  const trimmed = raw.trim();
  if (!LEGACY_INSTALL_ID_RE.test(trimmed)) return null;
  return trimmed;
}

export async function listLinkedInstallIds(db: AppDatabase, userId: string): Promise<string[]> {
  const rows = await db
    .select({ installId: anonInstallLinks.installId })
    .from(anonInstallLinks)
    .where(eq(anonInstallLinks.userId, userId));
  return rows.map((r) => r.installId);
}

type QueryExecutor = Pick<AppDatabase, "select" | "insert" | "update" | "delete">;

async function transferAnonOwnershipInTx(
  tx: QueryExecutor,
  fromAnonUserId: string,
  toUserId: string,
): Promise<{ transferredInstalls: number }> {
  if (fromAnonUserId === toUserId) return { transferredInstalls: 0 };
  const [fromRows, toRows, linked] = await Promise.all([
    tx.select().from(userTable).where(eq(userTable.id, fromAnonUserId)).limit(1),
    tx.select().from(userTable).where(eq(userTable.id, toUserId)).limit(1),
    tx.select().from(anonInstallLinks).where(eq(anonInstallLinks.userId, fromAnonUserId)),
  ]);
  const fromUser = fromRows[0];
  const toUser = toRows[0];

  await tx
    .update(anonInstallLinks)
    .set({ userId: toUserId })
    .where(eq(anonInstallLinks.userId, fromAnonUserId));
  await tx
    .update(plugins)
    .set({ ownerUserId: toUserId })
    .where(eq(plugins.ownerUserId, fromAnonUserId));
  await tx
    .update(auditLog)
    .set({ actorUserId: toUserId })
    .where(eq(auditLog.actorUserId, fromAnonUserId));

  if (fromUser && toUser) {
    const patch: Partial<typeof userTable.$inferInsert> = {
      updatedAt: new Date(),
    };
    if (!toUser.legacyInstallId && fromUser.legacyInstallId) {
      await tx
        .update(userTable)
        .set({ legacyInstallId: null })
        .where(eq(userTable.id, fromAnonUserId));
      patch.legacyInstallId = fromUser.legacyInstallId;
      patch.migratedFromLegacyAt = fromUser.migratedFromLegacyAt ?? new Date();
    }
    if (fromUser.analyticsOptIn === false) {
      patch.analyticsOptIn = false;
    }
    await tx.update(userTable).set(patch).where(eq(userTable.id, toUserId));
  }

  return { transferredInstalls: linked.length };
}

export async function transferAnonOwnership(
  db: AppDatabase,
  fromAnonUserId: string,
  toUserId: string,
): Promise<{ transferredInstalls: number }> {
  if (fromAnonUserId === toUserId) return { transferredInstalls: 0 };
  return db.transaction((tx) => transferAnonOwnershipInTx(tx, fromAnonUserId, toUserId));
}

export type LegacyInstallBackfillItem = {
  installId: string;
  platform?: LegacyPlatform;
  analyticsOptIn?: boolean;
};

export async function backfillLegacyInstalls(
  db: AppDatabase,
  actorUserId: string,
  items: LegacyInstallBackfillItem[],
): Promise<{
  migrated: number;
  skipped: number;
  invalid: string[];
}> {
  let migrated = 0;
  let skipped = 0;
  const invalid: string[] = [];

  for (const item of items) {
    const installId = normalizeLegacyInstallId(item.installId);
    if (!installId) {
      invalid.push(item.installId);
      continue;
    }
    const existing = await db
      .select()
      .from(anonInstallLinks)
      .where(eq(anonInstallLinks.installId, installId))
      .limit(1);
    if (existing[0]) {
      skipped++;
      continue;
    }

    const now = new Date();
    const userId = randomUUID();
    const displayName = legacyDisplayNameForInstall(installId);
    const email = `anon-${installId.toLowerCase()}@anon.ardia.dev`;
    const analyticsOptIn = item.analyticsOptIn ?? true;

    const insertedItem = await db.transaction(async (tx) => {
      const createdUsers = await tx
        .insert(userTable)
        .values({
          id: userId,
          name: displayName,
          email,
          emailVerified: false,
          role: "member",
          isAnonymous: true,
          analyticsOptIn,
          legacyInstallId: installId,
          migratedFromLegacyAt: now,
          createdAt: now,
          updatedAt: now,
        })
        .onConflictDoNothing()
        .returning();
      if (createdUsers.length === 0) return false;
      const linked = await tx
        .insert(anonInstallLinks)
        .values({
          installId,
          userId,
          platform: item.platform ?? "desktop",
          legacyDisplayName: displayName,
          migratedFromLegacy: true,
          pendingClaim: true,
          linkedAt: now,
        })
        .onConflictDoNothing()
        .returning();
      if (linked.length === 0) {
        await tx.delete(userTable).where(eq(userTable.id, userId));
        return false;
      }
      return true;
    });
    if (!insertedItem) {
      skipped++;
      continue;
    }

    migrated++;
  }

  await db.insert(auditLog).values({
    id: randomUUID(),
    actorUserId,
    action: "auth.anon.backfill",
    targetType: "user",
    targetId: "batch",
    detail: { total: items.length, migrated, skipped, invalidCount: invalid.length },
  });

  return { migrated, skipped, invalid };
}

export async function linkOrClaimLegacyInstallForUser(
  db: AppDatabase,
  actor: AuthUser,
  installId: string,
  platform: LegacyPlatform,
  analyticsOptIn: boolean | undefined,
  provenAnonUserId: string | null,
): Promise<
  | {
      ok: true;
      migrated: boolean;
      alreadyLinked: boolean;
      mergedFromAnonUserId: string | null;
      legacyDisplayName: string;
      linkedInstallIds: string[];
    }
  | { ok: false; status: 409; error: string }
> {
  const displayName = legacyDisplayNameForInstall(installId);
  const existingRows = await db
    .select()
    .from(anonInstallLinks)
    .where(eq(anonInstallLinks.installId, installId))
    .limit(1);
  const existing = existingRows[0];

  if (!existing) {
    const now = new Date();
    const linked = await db.transaction(async (tx) => {
      const inserted = await tx
        .insert(anonInstallLinks)
        .values({
          installId,
          userId: actor.id,
          platform,
          legacyDisplayName: displayName,
          migratedFromLegacy: true,
          linkedAt: now,
        })
        .onConflictDoNothing()
        .returning();
      if (inserted.length === 0) return false;
      const patch: Partial<typeof userTable.$inferInsert> = { updatedAt: now };
      if (!actor.legacyInstallId) {
        patch.legacyInstallId = installId;
        patch.migratedFromLegacyAt = now;
      }
      if (typeof analyticsOptIn === "boolean") {
        patch.analyticsOptIn = analyticsOptIn;
      }
      await tx.update(userTable).set(patch).where(eq(userTable.id, actor.id));
      await tx.insert(auditLog).values({
        id: randomUUID(),
        actorUserId: actor.id,
        action: "auth.anon.link",
        targetType: "anon_install",
        targetId: installId,
        detail: { platform, legacyDisplayName: displayName },
      });
      return true;
    });
    if (!linked) {
      return linkOrClaimLegacyInstallForUser(db, actor, installId, platform, analyticsOptIn, provenAnonUserId);
    }
    const linkedInstallIds = await listLinkedInstallIds(db, actor.id);
    return {
      ok: true,
      migrated: true,
      alreadyLinked: false,
      mergedFromAnonUserId: null,
      legacyDisplayName: displayName,
      linkedInstallIds,
    };
  }

  if (existing.userId === actor.id) {
    if (typeof analyticsOptIn === "boolean") {
      await db
        .update(userTable)
        .set({ analyticsOptIn, updatedAt: new Date() })
        .where(eq(userTable.id, actor.id));
    }
    const linkedInstallIds = await listLinkedInstallIds(db, actor.id);
    return {
      ok: true,
      migrated: false,
      alreadyLinked: true,
      mergedFromAnonUserId: null,
      legacyDisplayName: existing.legacyDisplayName,
      linkedInstallIds,
    };
  }

  const ownerRows = await db
    .select()
    .from(userTable)
    .where(eq(userTable.id, existing.userId))
    .limit(1);
  const previousOwner = ownerRows[0];
  if (
    previousOwner &&
    previousOwner.isAnonymous &&
    !actor.isAnonymous &&
    provenAnonUserId === previousOwner.id
  ) {
    await db.transaction(async (tx) => {
      await transferAnonOwnershipInTx(tx, previousOwner.id, actor.id);
      if (typeof analyticsOptIn === "boolean") {
        await tx
          .update(userTable)
          .set({ analyticsOptIn, updatedAt: new Date() })
          .where(eq(userTable.id, actor.id));
      }
      await tx.delete(userTable).where(eq(userTable.id, previousOwner.id));
      await tx.insert(auditLog).values({
        id: randomUUID(),
        actorUserId: actor.id,
        action: "auth.anon.claim",
        targetType: "anon_install",
        targetId: installId,
        detail: { mergedFromAnonUserId: previousOwner.id, platform },
      });
    });
    const linkedInstallIds = await listLinkedInstallIds(db, actor.id);
    return {
      ok: true,
      migrated: true,
      alreadyLinked: false,
      mergedFromAnonUserId: previousOwner.id,
      legacyDisplayName: existing.legacyDisplayName,
      linkedInstallIds,
    };
  }

  return {
    ok: false,
    status: 409,
    error: "install_already_claimed",
  };
}

export class BackfillAlreadyClaimedError extends Error {
  constructor() {
    super("install_already_migrated");
  }
}

export async function commitPendingBackfillClaim(
  db: AppDatabase,
  opts: {
    installId: string;
    userId: string;
    platform: string;
    analyticsOptIn?: boolean;
  },
): Promise<boolean> {
  try {
    await db.transaction(async (tx) => {
      const rows = await tx
        .update(anonInstallLinks)
        .set({ pendingClaim: false })
        .where(
          and(
            eq(anonInstallLinks.installId, opts.installId),
            eq(anonInstallLinks.userId, opts.userId),
            eq(anonInstallLinks.pendingClaim, true),
          ),
        )
        .returning();
      if (rows.length === 0) {
        throw new BackfillAlreadyClaimedError();
      }
      const now = new Date();
      const patch: Partial<typeof userTable.$inferInsert> = { updatedAt: now };
      if (typeof opts.analyticsOptIn === "boolean") {
        patch.analyticsOptIn = opts.analyticsOptIn;
      }
      await tx.update(userTable).set(patch).where(eq(userTable.id, opts.userId));
      await tx.insert(auditLog).values({
        id: randomUUID(),
        actorUserId: opts.userId,
        action: "auth.anon.claim-backfill",
        targetType: "anon_install",
        targetId: opts.installId,
        detail: { platform: opts.platform },
      });
    });
    return true;
  } catch (error) {
    if (error instanceof BackfillAlreadyClaimedError) return false;
    throw error;
  }
}
