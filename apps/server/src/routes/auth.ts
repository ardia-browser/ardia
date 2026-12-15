import { randomUUID, timingSafeEqual } from "node:crypto";
import { desc, eq } from "drizzle-orm";
import { Elysia } from "elysia";
import { z } from "zod";
import {
  backfillLegacyInstalls,
  commitPendingBackfillClaim,
  legacyDisplayNameForInstall,
  linkOrClaimLegacyInstallForUser,
  listLinkedInstallIds,
  normalizeLegacyInstallId,
} from "../auth/anon-migration.ts";
import { getSessionUser, lookupAuthUserById, type AppAuth } from "../auth/index.ts";
import {
  canManageRoles,
  evaluateAdminAccess,
  isAppRole,
  type AppRole,
} from "../auth/rbac.ts";
import type { ServerConfig } from "../config.ts";
import type { AppDatabase } from "../db/client.ts";
import { anonInstallLinks, auditLog, user as userTable } from "../db/schema.ts";
import { UNVERIFIED_RECLAIM_MS, validVaultSignUpEmail } from "../vault/kdf.ts";
import type { VaultRepository } from "../vault/repository.ts";
import { BodyBudget, RateLimiter, bounded, clientIp, forwardedHeaders, json, type RequestWithIp } from "../vault/security.ts";

const RESEND_PATH = "/api/auth/send-verification-email";
const SIGN_UP_PATH = "/api/auth/sign-up/email";
export const RESENDS_PER_WINDOW = 3;
export const RESEND_WINDOW_MS = 10 * 60_000;
export const SIGN_UPS_PER_WINDOW = 5;
export const SIGN_UP_WINDOW_MS = 60 * 60_000;

const updateRoleSchema = z.object({
  role: z.enum(["owner", "admin", "member"]),
});

const preferencesSchema = z.object({
  analyticsOptIn: z.boolean(),
});

const legacyPlatformSchema = z.enum(["desktop", "macos", "linux", "windows", "ios", "android", "web"]);

const migrateAnonSchema = z.object({
  installId: z.string().min(6).max(64),
  platform: legacyPlatformSchema.default("desktop"),
  analyticsOptIn: z.boolean().optional(),
  anonToken: z.string().min(1).max(512).optional(),
});

const batchBackfillSchema = z.object({
  installs: z
    .array(
      z.object({
        installId: z.string().min(6).max(64),
        platform: legacyPlatformSchema.optional(),
        analyticsOptIn: z.boolean().optional(),
      }),
    )
    .min(1)
    .max(500),
});

async function resolveAnonTokenUserId(auth: AppAuth, anonToken: string | undefined): Promise<string | null> {
  if (!anonToken) return null;
  const proven = await getSessionUser(auth, new Headers({ authorization: `Bearer ${anonToken}` }));
  return proven?.isAnonymous ? proven.id : null;
}

const MIGRATE_ANON_WINDOW_MS = 60_000;
const MIGRATE_ANON_MAX_PER_WINDOW = 10;

export function createFixedWindowLimiter(windowMs: number, max: number, now: () => number = Date.now) {
  const hits = new Map<string, { windowStart: number; count: number }>();
  return (key: string): boolean => {
    const current = now();
    if (hits.size > 10_000) {
      for (const [entryKey, entry] of hits) {
        if (current - entry.windowStart >= windowMs) hits.delete(entryKey);
      }
    }
    const entry = hits.get(key);
    if (!entry || current - entry.windowStart >= windowMs) {
      hits.set(key, { windowStart: current, count: 1 });
      return true;
    }
    entry.count++;
    return entry.count <= max;
  };
}

export function clientAddress(request: Request): string {
  return (
    request.headers.get("fly-client-ip")?.trim() ||
    request.headers.get("x-real-ip")?.trim() ||
    "unknown"
  );
}

function constantTimeEquals(a: string, b: string): boolean {
  const bufA = Buffer.from(a, "utf8");
  const bufB = Buffer.from(b, "utf8");
  if (bufA.length !== bufB.length) return false;
  return timingSafeEqual(bufA, bufB);
}

export function createAuthRoutes(deps: {
  db: AppDatabase;
  auth: AppAuth;
  config: ServerConfig;
  vaultRepo?: VaultRepository;
  now?: () => number;
  bodyReadTimeoutMs?: number;
}) {
  const { db, auth, config, vaultRepo } = deps;
  const now = deps.now ?? Date.now;
  const allowAnonMigration = createFixedWindowLimiter(MIGRATE_ANON_WINDOW_MS, MIGRATE_ANON_MAX_PER_WINDOW, now);
  const resends = new RateLimiter(RESENDS_PER_WINDOW, RESEND_WINDOW_MS, now);
  const signUps = new RateLimiter(SIGN_UPS_PER_WINDOW, SIGN_UP_WINDOW_MS, now);
  const authBodyBudget = new BodyBudget();

  const handleBetterAuth = async (request: RequestWithIp): Promise<Response> => {
    const pathname = new URL(request.url).pathname;
    const ip = clientIp(request, config.vaultClientIpHeader) ?? (clientAddress(request) !== "unknown" ? clientAddress(request) : null);
    if (request.method === "POST" && pathname === RESEND_PATH) {
      const resend = resends.take(ip ?? "unknown");
      if (!resend.ok) {
        return json(429, { error: "too many requests" }, { "retry-after": String(resend.retryAfter) });
      }
    }
    let checked: Awaited<ReturnType<typeof bounded>>;
    try {
      checked = await bounded(request, forwardedHeaders(request.headers, ip), {
        budget: authBodyBudget,
        client: ip ?? "unknown",
        timeoutMs: deps.bodyReadTimeoutMs,
      });
    } catch {
      return json(400, { error: "the request body was interrupted" });
    }
    if (!checked.ok) {
      return checked.status === 413
        ? json(413, { error: "the request is too large" })
        : checked.status === 408
          ? json(408, { error: "the request took too long" })
          : checked.status === 429
            ? json(429, { error: "too many concurrent requests" }, { "retry-after": "1" })
            : json(503, { error: "the server is busy" }, { "retry-after": "1" });
    }
    try {
      if (config.vaultRequireEmailVerification && vaultRepo && request.method === "POST" && pathname === SIGN_UP_PATH) {
        const email = await validVaultSignUpEmail(checked.request);
        if (email) {
          const signUpLimit = signUps.take(ip ?? "unknown");
          if (!signUpLimit.ok) {
            return json(429, { error: "too many requests" }, { "retry-after": String(signUpLimit.retryAfter) });
          }
          await vaultRepo.reclaimUnverified(email, new Date(now() - UNVERIFIED_RECLAIM_MS));
        }
      }
      return await auth.handler(checked.request);
    } finally {
      checked.release();
    }
  };

  return new Elysia({ name: "auth-routes" })
    .post("/api/auth/migrate-anon", async ({ body, request, set }) => {
      const parsed = migrateAnonSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid installId" };
      }
      const installId = normalizeLegacyInstallId(parsed.data.installId);
      if (!installId) {
        set.status = 400;
        return { error: "installId must be 6-64 alphanumeric, dash, or underscore characters" };
      }

      const actor = await getSessionUser(auth, request.headers);
      if (!allowAnonMigration(actor ? `user:${actor.id}` : `ip:${clientAddress(request)}`)) {
        set.status = 429;
        return { error: "rate_limited" };
      }
      if (actor) {
        const result = await linkOrClaimLegacyInstallForUser(
          db,
          actor,
          installId,
          parsed.data.platform,
          parsed.data.analyticsOptIn,
          await resolveAnonTokenUserId(auth, parsed.data.anonToken),
        );
        if (!result.ok) {
          set.status = result.status;
          return { error: result.error };
        }
        const refreshed = await lookupAuthUserById(db, actor.id);
        return {
          migrated: result.migrated,
          alreadyLinked: result.alreadyLinked,
          mergedFromAnonUserId: result.mergedFromAnonUserId,
          installId,
          legacyDisplayName: result.legacyDisplayName,
          linkedInstallIds: result.linkedInstallIds,
          user: refreshed,
        };
      }

      const existing = await db
        .select()
        .from(anonInstallLinks)
        .where(eq(anonInstallLinks.installId, installId))
        .limit(1);
      if (existing[0]) {
        if (existing[0].pendingClaim) {
          const backfilledUserId = existing[0].userId;
          const context = await auth.$context;
          let session: { token: string } | null = null;
          try {
            session = await context.internalAdapter.createSession(backfilledUserId);
          } catch {
            session = null;
          }
          if (!session) {
            set.status = 500;
            return { error: "Failed to create session for backfilled install" };
          }
          let claimed = false;
          try {
            claimed = await commitPendingBackfillClaim(db, {
              installId,
              userId: backfilledUserId,
              platform: parsed.data.platform,
              analyticsOptIn: parsed.data.analyticsOptIn,
            });
          } catch (error) {
            await context.internalAdapter.deleteSession(session.token).catch(() => {});
            throw error;
          }
          if (!claimed) {
            await context.internalAdapter.deleteSession(session.token).catch(() => {});
            set.status = 409;
            return {
              error: "install_already_migrated",
              message: "This installId has already been migrated. Present your session or sign in.",
            };
          }
          const claimedUser = await lookupAuthUserById(db, backfilledUserId);
          return new Response(
            JSON.stringify({
              migrated: true,
              alreadyLinked: false,
              installId,
              legacyDisplayName: existing[0].legacyDisplayName,
              analyticsOptIn: claimedUser?.analyticsOptIn ?? true,
              token: session.token,
              linkedInstallIds: await listLinkedInstallIds(db, backfilledUserId),
              user: claimedUser,
            }),
            {
              status: 201,
              headers: {
                "content-type": "application/json; charset=utf-8",
                "set-auth-token": session.token,
              },
            },
          );
        }
        set.status = 409;
        return {
          error: "install_already_migrated",
          message: "This installId has already been migrated. Present your session or sign in.",
        };
      }

      const anonResponse = await auth.api.signInAnonymous({
        headers: request.headers,
        asResponse: true,
      });
      if (!anonResponse.ok) {
        set.status = 500;
        return { error: "Failed to initialize anonymous Better Auth session" };
      }
      const anonPayload = (await anonResponse.json()) as {
        token?: string;
        user?: { id?: string };
      };
      const createdUserId = anonPayload.user?.id;
      if (!createdUserId) {
        set.status = 500;
        return { error: "Anonymous session did not return a user id" };
      }

      const displayName = legacyDisplayNameForInstall(installId);
      const now = new Date();
      const analyticsOptIn = parsed.data.analyticsOptIn ?? true;

      try {
        await db.transaction(async (tx) => {
          await tx.insert(anonInstallLinks).values({
            installId,
            userId: createdUserId,
            platform: parsed.data.platform,
            legacyDisplayName: displayName,
            migratedFromLegacy: true,
            linkedAt: now,
          });
          await tx
            .update(userTable)
            .set({
              name: displayName,
              analyticsOptIn,
              legacyInstallId: installId,
              migratedFromLegacyAt: now,
              updatedAt: now,
            })
            .where(eq(userTable.id, createdUserId));
          await tx.insert(auditLog).values({
            id: randomUUID(),
            actorUserId: createdUserId,
            action: "auth.anon.migrate",
            targetType: "anon_install",
            targetId: installId,
            detail: {
              platform: parsed.data.platform,
              legacyDisplayName: displayName,
              analyticsOptIn,
            },
          });
        });
      } catch (error) {
        await db.delete(userTable).where(eq(userTable.id, createdUserId)).catch(() => {});
        const code =
          (error as { code?: string; cause?: { code?: string } } | null)?.code ??
          (error as { cause?: { code?: string } } | null)?.cause?.code;
        if (code === "23505") {
          set.status = 409;
          return { error: "install_already_migrated" };
        }
        set.status = 500;
        return { error: "Failed to finalize anonymous migration" };
      }

      const migratedUser = await lookupAuthUserById(db, createdUserId);
      const responseHeaders = new Headers({ "content-type": "application/json; charset=utf-8" });
      for (const cookie of anonResponse.headers.getSetCookie()) {
        responseHeaders.append("set-cookie", cookie);
      }
      const authToken = anonResponse.headers.get("set-auth-token") ?? anonPayload.token ?? null;
      if (authToken) {
        responseHeaders.set("set-auth-token", authToken);
      }

      return new Response(
        JSON.stringify({
          migrated: true,
          alreadyLinked: false,
          installId,
          legacyDisplayName: displayName,
          analyticsOptIn,
          token: authToken,
          linkedInstallIds: [installId],
          user: migratedUser,
        }),
        { status: 201, headers: responseHeaders },
      );
    })
    .all("/api/auth", ({ request }) => handleBetterAuth(request as RequestWithIp))
    .all("/api/auth/*", ({ request }) => handleBetterAuth(request as RequestWithIp))
    .get("/api/me", async ({ request }) => {
      const actor = await getSessionUser(auth, request.headers);
      const linkedInstallIds = actor ? await listLinkedInstallIds(db, actor.id) : [];
      return {
        authenticated: Boolean(actor),
        user: actor,
        linkedInstallIds,
        viewer: evaluateAdminAccess(actor),
      };
    })
    .patch("/api/me/preferences", async ({ body, request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      if (!actor) {
        set.status = 401;
        return { error: "Authentication required" };
      }
      const parsed = preferencesSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid preferences" };
      }
      await db
        .update(userTable)
        .set({
          analyticsOptIn: parsed.data.analyticsOptIn,
          updatedAt: new Date(),
        })
        .where(eq(userTable.id, actor.id));
      return {
        ok: true,
        analyticsOptIn: parsed.data.analyticsOptIn,
      };
    })
    .get("/api/internal/auth/user/:id", async ({ params, request, set }) => {
      const token = request.headers.get("x-ardia-internal-secret") ?? "";
      if (!token || !constantTimeEquals(token, config.internalAuthSecret)) {
        set.status = 401;
        return { error: "Unauthorized" };
      }
      const found = await lookupAuthUserById(db, params.id);
      if (!found) {
        set.status = 404;
        return { error: "User not found" };
      }
      return { user: found, viewer: evaluateAdminAccess(found) };
    })
    .post("/api/admin/auth/migrate-legacy-installs", async ({ body, request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      const verdict = evaluateAdminAccess(actor);
      if (verdict.state !== "allowed") {
        set.status = verdict.state === "signed-out" ? 401 : 403;
        return { error: "Admin or owner role required" };
      }
      const parsed = batchBackfillSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid backfill payload" };
      }
      const result = await backfillLegacyInstalls(db, actor!.id, parsed.data.installs);
      return { ok: true, ...result };
    })
    .get("/api/admin/users", async ({ request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      const verdict = evaluateAdminAccess(actor);
      if (verdict.state !== "allowed") {
        set.status = verdict.state === "signed-out" ? 401 : 403;
        return { error: "Admin or owner role required" };
      }
      const rows = await db
        .select({
          id: userTable.id,
          name: userTable.name,
          email: userTable.email,
          role: userTable.role,
          emailVerified: userTable.emailVerified,
          isAnonymous: userTable.isAnonymous,
          analyticsOptIn: userTable.analyticsOptIn,
          legacyInstallId: userTable.legacyInstallId,
          migratedFromLegacyAt: userTable.migratedFromLegacyAt,
          banned: userTable.banned,
          createdAt: userTable.createdAt,
        })
        .from(userTable)
        .orderBy(desc(userTable.createdAt))
        .limit(200);
      return { users: rows };
    })
    .patch("/api/admin/users/:id/role", async ({ params, body, request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      if (!canManageRoles(actor)) {
        set.status = actor ? 403 : 401;
        return { error: "Owner role required to change user roles" };
      }
      const parsed = updateRoleSchema.safeParse(body);
      if (!parsed.success) {
        set.status = 400;
        return { error: parsed.error.issues[0]?.message ?? "Invalid role" };
      }
      const target = await lookupAuthUserById(db, params.id);
      if (!target) {
        set.status = 404;
        return { error: "User not found" };
      }
      if (target.isAnonymous) {
        set.status = 400;
        return { error: "Cannot assign privileged roles to an anonymous user" };
      }
      const nextRole: AppRole = parsed.data.role;
      if (!isAppRole(nextRole)) {
        set.status = 400;
        return { error: "Invalid role" };
      }
      if (nextRole !== "member" && !target.emailVerified) {
        set.status = 400;
        return { error: "Cannot assign privileged roles to an unverified user" };
      }
      if (target.id === actor!.id && nextRole !== "owner") {
        set.status = 400;
        return { error: "Owners cannot demote themselves" };
      }
      await db
        .update(userTable)
        .set({ role: nextRole, updatedAt: new Date() })
        .where(eq(userTable.id, target.id));
      await db.insert(auditLog).values({
        id: randomUUID(),
        actorUserId: actor!.id,
        action: "user.role.update",
        targetType: "user",
        targetId: target.id,
        detail: { previousRole: target.role, nextRole },
      });
      return { ok: true, id: target.id, role: nextRole };
    })
    .get("/api/admin/audit", async ({ request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      const verdict = evaluateAdminAccess(actor);
      if (verdict.state !== "allowed") {
        set.status = verdict.state === "signed-out" ? 401 : 403;
        return { error: "Admin or owner role required" };
      }
      const rows = await db
        .select()
        .from(auditLog)
        .orderBy(desc(auditLog.createdAt))
        .limit(100);
      return { entries: rows };
    });
}
