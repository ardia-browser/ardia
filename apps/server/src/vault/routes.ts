import { Elysia, t } from "elysia";
import type { AppAuth } from "../auth/index.ts";
import type { ServerConfig } from "../config.ts";
import { decoyKdf, parseKdf } from "./kdf.ts";
import {
  DEFAULT_PAGE,
  InvalidChange,
  KINDS,
  MAX_BATCH,
  MAX_ENVELOPE_CHARS,
  MAX_PAGE,
  MAX_RESPONSE_BYTES,
  MAX_WRAPPED_KEY_CHARS,
  MIN_WRAPPED_KEY_CHARS,
  envelopeBytes,
  wrappedKeyProblem,
  type Applied,
  type Change,
  type Envelope,
  type VaultRepository,
} from "./repository.ts";
import {
  BodyBudget,
  RateLimiter,
  bounded,
  clientIp,
  forwardedHeaders,
  json,
  securedVaultResponse,
  type RequestWithIp,
} from "./security.ts";

export type VaultRouteOptions = {
  auth: AppAuth;
  repo: VaultRepository;
  config: ServerConfig;
  perUserPerMinute?: number;
  perIpPerMinute?: number;
  maxInflightBodyBytes?: number;
  maxInflightClientBytes?: number;
  maxInflightBodies?: number;
  maxInflightPerClient?: number;
  bodyReadTimeoutMs?: number;
  now?: () => number;
};

type SignedIn = NonNullable<Awaited<ReturnType<AppAuth["api"]["getSession"]>>>;
type DeviceSession = Awaited<ReturnType<AppAuth["api"]["listSessions"]>>[number];

const Kind = t.Union(KINDS.map((kind) => t.Literal(kind)));
const ItemId = t.String({ pattern: "^[A-Za-z0-9_-]{16,64}$" });
const Data = t.String({ minLength: 40, maxLength: MAX_ENVELOPE_CHARS, pattern: "^[A-Za-z0-9_-]+$" });
const Version = t.Integer({ minimum: 0, maximum: 2_147_483_646 });
const ChangeBody = t.Object(
  { id: ItemId, kind: Kind, expectedVersion: Version, data: Data, deleted: t.Optional(t.Boolean()) },
  { additionalProperties: false },
);

export const QUOTA_EXCEEDED = "vault storage quota exceeded";
export const VERIFY_FIRST = "verify your email address first; the link is in your inbox";

function refused(result: Exclude<Applied, { ok: true }>): Response {
  if (result.reason === "quota") return json(413, { error: QUOTA_EXCEEDED });
  return json(409, {
    error: "the vault changed on another device",
    conflicts: result.conflicts,
    stale: result.stale,
    conflictsTruncated: result.stale.length > 0,
    missing: result.missing,
  });
}

function required(session: SignedIn | null): SignedIn {
  if (!session) throw new Error("the vault routes need a session");
  return session;
}

function deviceOf(found: DeviceSession, current: SignedIn) {
  return {
    id: found.id,
    createdAt: new Date(found.createdAt).toISOString(),
    expiresAt: new Date(found.expiresAt).toISOString(),
    userAgent: found.userAgent ? found.userAgent.slice(0, 200) : null,
    current: found.id === current.session.id,
  };
}

function invalid(error: unknown): Response {
  if (error instanceof InvalidChange) return json(400, { error: error.message });
  throw error;
}

export function createVaultRoutes(options: VaultRouteOptions) {
  const { auth, repo, config } = options;
  const now = options.now ?? Date.now;
  const perUser = new RateLimiter(options.perUserPerMinute ?? 300, 60_000, now);
  const perIp = new RateLimiter(options.perIpPerMinute ?? 600, 60_000, now);
  const bodyBudget = new BodyBudget({
    maxBytes: options.maxInflightBodyBytes,
    maxClientBytes: options.maxInflightClientBytes,
    maxActive: options.maxInflightBodies,
    maxPerClient: options.maxInflightPerClient,
  });
  const https = config.publicUrl.startsWith("https://");
  const requireEmailVerification = config.vaultRequireEmailVerification;

  const signedIn = async (request: Request): Promise<SignedIn | null> =>
    (await auth.api.getSession({ headers: request.headers })) ?? null;

  const inner = new Elysia({ prefix: "/api/v1", normalize: false })
    .onError(({ code }) => {
      if (code === "VALIDATION" || code === "PARSE") return json(400, { error: "the request isn't valid" });
      if (code === "NOT_FOUND") return json(404, { error: "not found" });
      return json(500, { error: "the vault server hit a problem" });
    })
    .post(
      "/prelogin",
      async ({ body }) => {
        const email = body.email.trim().toLowerCase();
        const kdf = parseKdf(await repo.kdfForEmail(email)) ?? decoyKdf(config.betterAuthSecret, email);
        return { kdf };
      },
      { body: t.Object({ email: t.String({ minLength: 3, maxLength: 320 }) }) },
    )
    .group("/vault", (app) =>
      app
        .resolve(async ({ request }) => ({ session: await signedIn(request) }))
        .onBeforeHandle(({ session }) => {
          if (!session) return json(401, { error: "sign in first" });
          const rawUser = session.user as Record<string, unknown>;
          if (rawUser.isAnonymous === true) return json(401, { error: "sign in first" });
          const allowed = perUser.take(session.user.id);
          if (!allowed.ok) return json(429, { error: "too many requests" }, { "retry-after": String(allowed.retryAfter) });
          if (requireEmailVerification && !session.user.emailVerified) return json(403, { error: VERIFY_FIRST });
        })
        .get("/session", ({ session }) => {
          const user = required(session);
          return {
            userId: user.user.id,
            email: user.user.email,
            sessionId: user.session.id,
            expiresAt: new Date(user.session.expiresAt).toISOString(),
          };
        })
        .get("/key", async ({ session }) => {
          const user = required(session);
          const key = await repo.getKey(user.user.id);
          if (!key) return json(404, { error: "this account has no vault key yet" });
          const kdf = parseKdf(await repo.kdfForEmail(user.user.email));
          return { ...key, kdf };
        })
        .put(
          "/key",
          async ({ session, body }) => {
            const user = required(session);
            const problem = wrappedKeyProblem(body.wrappedKey);
            if (problem) return json(400, { error: problem });
            if (body.expectedKeyVersion !== 0) {
              return json(409, {
                error: "the vault key is write-once and can't be replaced",
                current: await repo.getKey(user.user.id),
              });
            }
            const written = await repo.createKey(user.user.id, body.wrappedKey);
            if (!written.ok) return json(409, { error: "this account already has a vault key", current: written.current });
            return { keyVersion: written.keyVersion };
          },
          {
            body: t.Object(
              {
                expectedKeyVersion: Version,
                wrappedKey: t.String({
                  minLength: MIN_WRAPPED_KEY_CHARS,
                  maxLength: MAX_WRAPPED_KEY_CHARS,
                  pattern: "^[A-Za-z0-9_-]+$",
                }),
              },
              { additionalProperties: false },
            ),
          },
        )
        .get(
          "/items",
          async ({ session, query }) => {
            const user = required(session);
            return repo.listItems(user.user.id, query.since ?? 0, query.limit ?? DEFAULT_PAGE, MAX_RESPONSE_BYTES);
          },
          {
            query: t.Object({
              since: t.Optional(t.Numeric({ minimum: 0, maximum: Number.MAX_SAFE_INTEGER })),
              limit: t.Optional(t.Numeric({ minimum: 1, maximum: MAX_PAGE })),
            }),
          },
        )
        .put(
          "/items/:id",
          async ({ session, params, body }) => {
            const user = required(session);
            try {
              const result = await repo.applyChanges(user.user.id, [
                { id: params.id, kind: body.kind, expectedVersion: body.expectedVersion, data: body.data, deleted: false },
              ]);
              if (!result.ok) return refused(result);
              return { item: result.applied[0] };
            } catch (error) {
              return invalid(error);
            }
          },
          {
            params: t.Object({ id: ItemId }),
            body: t.Object({ kind: Kind, expectedVersion: Version, data: Data }, { additionalProperties: false }),
          },
        )
        .delete(
          "/items/:id",
          async ({ session, params, body }) => {
            const user = required(session);
            try {
              const result = await repo.applyChanges(user.user.id, [
                { id: params.id, kind: body.kind ?? null, expectedVersion: body.version, data: body.data, deleted: true },
              ]);
              if (!result.ok) {
                return result.reason === "conflict" && result.missing.length ? json(404, { error: "no such item" }) : refused(result);
              }
              return { item: result.applied[0] };
            } catch (error) {
              return invalid(error);
            }
          },
          {
            params: t.Object({ id: ItemId }),
            body: t.Object({ version: Version, data: Data, kind: t.Optional(Kind) }, { additionalProperties: false }),
          },
        )
        .post(
          "/sync",
          async ({ session, body }) => {
            const user = required(session);
            let applied: Envelope[] = [];
            if (body.changes.length) {
              try {
                const changes: Change[] = body.changes.map((change) => ({ ...change, deleted: change.deleted ?? false }));
                const result = await repo.applyChanges(user.user.id, changes);
                if (!result.ok) return refused(result);
                applied = result.applied;
              } catch (error) {
                return invalid(error);
              }
            }
            const spent = applied.reduce((total, envelope) => total + envelopeBytes(envelope), 0);
            const page = await repo.listItems(user.user.id, body.since, MAX_PAGE, Math.max(0, MAX_RESPONSE_BYTES - spent));
            return { applied, ...page };
          },
          {
            body: t.Object(
              { since: t.Integer({ minimum: 0, maximum: Number.MAX_SAFE_INTEGER }), changes: t.Array(ChangeBody, { maxItems: MAX_BATCH }) },
              { additionalProperties: false },
            ),
          },
        )
        .get("/devices", async ({ session, request }) => {
          const user = required(session);
          const sessions = await auth.api.listSessions({ headers: request.headers });
          return { devices: sessions.map((found) => deviceOf(found, user)) };
        })
        .delete(
          "/devices/:sessionId",
          async ({ session, request, params }) => {
            const user = required(session);
            const sessions = await auth.api.listSessions({ headers: request.headers });
            const target = sessions.find((found) => found.id === params.sessionId);
            if (!target) return json(404, { error: "no such device" });
            await auth.api.revokeSession({ headers: request.headers, body: { token: target.token } });
            await repo.audit(user.user.id, "device.revoked", 0);
            return { revoked: true, current: target.id === user.session.id };
          },
          { params: t.Object({ sessionId: t.String({ minLength: 1, maxLength: 128 }) }) },
        ),
    );

  const dispatch = async (request: RequestWithIp): Promise<Response> => {
    const ip = clientIp(request, config.vaultClientIpHeader);
    const limited = perIp.take(ip ?? "unknown");
    if (!limited.ok) {
      return securedVaultResponse(json(429, { error: "too many requests" }, { "retry-after": String(limited.retryAfter) }), https);
    }
    let checked: Awaited<ReturnType<typeof bounded>>;
    try {
      checked = await bounded(request, forwardedHeaders(request.headers, ip), {
        budget: bodyBudget,
        client: ip ?? "unknown",
        timeoutMs: options.bodyReadTimeoutMs,
      });
    } catch {
      return securedVaultResponse(json(400, { error: "the request body was interrupted" }), https);
    }
    if (!checked.ok) {
      const errorResponse =
        checked.status === 413
          ? json(413, { error: "the request is too large" })
          : checked.status === 408
            ? json(408, { error: "the request took too long" })
            : checked.status === 429
              ? json(429, { error: "too many concurrent requests" }, { "retry-after": "1" })
              : json(503, { error: "the vault server is busy" }, { "retry-after": "1" });
      return securedVaultResponse(errorResponse, https);
    }
    let response: Response;
    try {
      response = await inner.handle(checked.request);
    } catch {
      response = json(500, { error: "the vault server hit a problem" });
    } finally {
      checked.release();
    }
    return securedVaultResponse(response, https);
  };

  return new Elysia({ name: "vault-routes" })
    .all("/api/v1/prelogin", ({ request }) => dispatch(request as RequestWithIp))
    .all("/api/v1/vault", ({ request }) => dispatch(request as RequestWithIp))
    .all("/api/v1/vault/*", ({ request }) => dispatch(request as RequestWithIp));
}
