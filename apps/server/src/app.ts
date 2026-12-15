import { Elysia } from "elysia";
import type { AppAuth } from "./auth/index.ts";
import type { ServerConfig } from "./config.ts";
import type { AppDatabase, SqlRunner } from "./db/client.ts";
import type { HostResolver } from "./marketplace/ingest.ts";
import {
  createMarketplaceRoutes,
  runWebhookInBackground,
  type WebhookTaskRunner,
} from "./marketplace/routes.ts";
import { createMarketplaceUiRoutes } from "./marketplace/ui.ts";
import { createAuthRoutes } from "./routes/auth.ts";
import { createBotRoutes, createStandbyBotController, type BotController } from "./routes/bot.ts";
import { createPlatformRoutes } from "./routes/platform.ts";
import { PostgresVaultRepository } from "./vault/postgres.ts";
import type { VaultRepository } from "./vault/repository.ts";
import { createVaultRoutes } from "./vault/routes.ts";

export type VaultAppOptions = {
  perUserPerMinute?: number;
  perIpPerMinute?: number;
  maxInflightBodyBytes?: number;
  maxInflightClientBytes?: number;
  maxInflightBodies?: number;
  maxInflightPerClient?: number;
  bodyReadTimeoutMs?: number;
  now?: () => number;
};

export type ServerAppDeps = {
  db: AppDatabase;
  sql?: SqlRunner;
  vaultRepo?: VaultRepository;
  vaultOptions?: VaultAppOptions;
  auth: AppAuth;
  config: ServerConfig;
  bot?: BotController;
  fetcher?: typeof fetch;
  resolveHost?: HostResolver;
  runWebhookTask?: WebhookTaskRunner;
};

export function createServerApp(deps: ServerAppDeps) {
  const bot = deps.bot ?? createStandbyBotController(deps.config.discordBotEnabled);
  const vaultRepo = deps.vaultRepo ?? (deps.sql ? new PostgresVaultRepository(deps.sql) : undefined);

  const corsOrigins = new Set(deps.config.trustedOrigins);
  const isCorsPath = (pathname: string) =>
    pathname === "/api/me" ||
    pathname.startsWith("/api/me/") ||
    pathname.startsWith("/api/auth/") ||
    pathname === "/api/v1/prelogin" ||
    pathname.startsWith("/api/v1/vault/") ||
    pathname === "/api/v1/vault";
  const corsHeadersFor = (request: Request): Record<string, string> | null => {
    const origin = request.headers.get("origin");
    if (!origin || !corsOrigins.has(origin)) return null;
    if (!isCorsPath(new URL(request.url).pathname)) return null;
    return {
      "access-control-allow-origin": origin,
      "access-control-allow-credentials": "true",
      "access-control-expose-headers": "set-auth-token",
      vary: "Origin",
    };
  };

  const base = new Elysia({ name: "ardia-server" })
    .onRequest(({ request }) => {
      if (request.method !== "OPTIONS") return;
      const cors = corsHeadersFor(request);
      if (!cors) return;
      return new Response(null, {
        status: 204,
        headers: {
          ...cors,
          "access-control-allow-methods": "GET, POST, PUT, PATCH, DELETE, OPTIONS",
          "access-control-allow-headers": "content-type, authorization",
          "access-control-max-age": "600",
        },
      });
    })
    .mapResponse(({ request, response }) => {
      const cors = corsHeadersFor(request);
      if (!cors || !(response instanceof Response)) return;
      const headers = new Headers(response.headers);
      for (const [name, value] of Object.entries(cors)) headers.set(name, value);
      return new Response(response.body, {
        status: response.status,
        statusText: response.statusText,
        headers,
      });
    })
    .onError(({ request, set }) => {
      const cors = corsHeadersFor(request);
      if (cors) Object.assign(set.headers, cors);
    })
    .onAfterHandle(({ request, set }) => {
      const cors = corsHeadersFor(request);
      if (cors) Object.assign(set.headers, cors);
      set.headers["x-content-type-options"] = "nosniff";
      if (!new URL(request.url).pathname.startsWith("/api/v1/")) {
        set.headers["referrer-policy"] = "strict-origin-when-cross-origin";
      }
      set.headers["x-frame-options"] = "DENY";
    })
    .use(
      createAuthRoutes({
        db: deps.db,
        auth: deps.auth,
        config: deps.config,
        vaultRepo,
        now: deps.vaultOptions?.now,
        bodyReadTimeoutMs: deps.vaultOptions?.bodyReadTimeoutMs,
      }),
    )
    .use(createBotRoutes({ auth: deps.auth, bot }))
    .use(
      createMarketplaceRoutes({
        db: deps.db,
        auth: deps.auth,
        config: deps.config,
        fetcher: deps.fetcher,
        resolveHost: deps.resolveHost,
        runWebhookTask: deps.runWebhookTask ?? runWebhookInBackground,
      }),
    )
    .use(createMarketplaceUiRoutes({ db: deps.db, auth: deps.auth, config: deps.config }));

  if (vaultRepo) {
    return base
      .use(
        createVaultRoutes({
          auth: deps.auth,
          repo: vaultRepo,
          config: deps.config,
          ...deps.vaultOptions,
        }),
      )
      .use(createPlatformRoutes({ config: deps.config, bot }));
  }

  return base.use(createPlatformRoutes({ config: deps.config, bot }));
}
