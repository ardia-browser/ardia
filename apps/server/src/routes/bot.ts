import type { DiscordBotRuntime } from "../../../bot/src/runtime-types.ts";
import { Elysia } from "elysia";
import { getSessionUser, type AppAuth } from "../auth/index.ts";
import { evaluateAdminAccess } from "../auth/rbac.ts";
import type { ServerConfig } from "../config.ts";

export type BotStatus = {
  enabled: boolean;
  ready: boolean;
  startedAt: string | null;
  model: string | null;
  error: string | null;
};

export type BotController = {
  start(): Promise<void>;
  stop(): Promise<void>;
  status(): BotStatus;
};

export function createStandbyBotController(enabled = false): BotController {
  let startedAt: string | null = null;
  return {
    async start() {
      startedAt = new Date().toISOString();
    },
    async stop() {
      startedAt = null;
    },
    status() {
      return {
        enabled,
        ready: false,
        startedAt,
        model: null,
        error: null,
      };
    },
  };
}

export function createEmbeddedBotController(
  config: ServerConfig,
  retry: {
    initialMs: number;
    maxMs: number;
    schedule?: (run: () => void, delayMs: number) => () => void;
  } = { initialMs: 5_000, maxMs: 300_000 },
): BotController {
  if (!config.discordBotEnabled) {
    return createStandbyBotController(false);
  }

  let runtime: DiscordBotRuntime | null = null;
  let starting: Promise<void> | null = null;
  let stopRequested = false;
  let startedAt: string | null = null;
  let lastError: string | null = null;
  const schedule =
    retry.schedule ??
    ((run: () => void, delayMs: number) => {
      const timer = setTimeout(run, delayMs);
      timer.unref?.();
      return () => clearTimeout(timer);
    });
  let cancelRetry: (() => void) | null = null;
  let retryDelayMs = retry.initialMs;

  const scheduleRetry = () => {
    if (stopRequested || cancelRetry) return;
    const delay = retryDelayMs;
    retryDelayMs = Math.min(retryDelayMs * 2, retry.maxMs);
    cancelRetry = schedule(() => {
      cancelRetry = null;
      if (stopRequested || runtime || starting) return;
      starting = launch().finally(() => {
        starting = null;
      });
    }, delay);
  };

  const launch = async () => {
    try {
      const specifier =
        process.env.DISCORD_BOT_RUNTIME_MODULE ??
        new URL("../../../bot/src/runtime.ts", import.meta.url).href;
      const mod = (await import(specifier)) as {
        startDiscordBotRuntime: () => Promise<DiscordBotRuntime>;
      };
      const started = await mod.startDiscordBotRuntime();
      if (stopRequested) {
        await started.stop();
        return;
      }
      runtime = started;
      startedAt = new Date().toISOString();
      lastError = null;
      retryDelayMs = retry.initialMs;
    } catch (error) {
      lastError = error instanceof Error ? error.message : String(error);
      console.error(`[server] discord bot failed to start: ${lastError}`);
      scheduleRetry();
    }
  };

  return {
    async start() {
      if (runtime) return;
      if (!starting) {
        stopRequested = false;
        starting = launch().finally(() => {
          starting = null;
        });
      }
      await starting;
    },
    async stop() {
      stopRequested = true;
      if (cancelRetry) {
        cancelRetry();
        cancelRetry = null;
      }
      if (starting) await starting;
      if (!runtime) return;
      const current = runtime;
      runtime = null;
      startedAt = null;
      await current.stop();
    },
    status() {
      return {
        enabled: true,
        ready: runtime?.isReady() ?? false,
        startedAt,
        model: runtime?.modelId ?? null,
        error: lastError,
      };
    },
  };
}

export function createBotRoutes(deps: { auth: AppAuth; bot: BotController }) {
  const { auth, bot } = deps;

  return new Elysia({ name: "bot-routes" })
    .get("/api/bot/health", () => {
      const current = bot.status();
      return {
        ok: !current.enabled || current.ready,
        enabled: current.enabled,
        ready: current.ready,
      };
    })
    .get("/api/admin/bot/status", async ({ request, set }) => {
      const actor = await getSessionUser(auth, request.headers);
      const verdict = evaluateAdminAccess(actor);
      if (verdict.state !== "allowed") {
        set.status = verdict.state === "signed-out" ? 401 : 403;
        return { error: "Admin or owner role required" };
      }
      return { bot: bot.status() };
    });
}
