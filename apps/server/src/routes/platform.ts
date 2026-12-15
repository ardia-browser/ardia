import { Elysia } from "elysia";
import type { ServerConfig } from "../config.ts";
import type { BotController } from "./bot.ts";

export function createPlatformRoutes(deps: { config: ServerConfig; bot: BotController }) {
  const { config, bot } = deps;

  return new Elysia({ name: "platform-routes" })
    .get("/health", () => ({
      ok: true,
      service: "ardia-server",
      bot: bot.status(),
    }))
    .get("/healthz", () => ({
      ok: true,
      service: "ardia-server",
      bot: bot.status(),
    }))
    .all("/admin", ({ set }) => {
      if (config.dashboardPublicUrl) {
        return Response.redirect(`${config.dashboardPublicUrl}/`, 302);
      }
      set.status = 404;
      return { error: "Dashboard not configured" };
    })
    .all("/admin/*", ({ request, set }) => {
      if (config.dashboardPublicUrl) {
        const incoming = new URL(request.url);
        const subPath = incoming.pathname.replace(/^\/admin/, "") || "/";
        return Response.redirect(`${config.dashboardPublicUrl}${subPath}${incoming.search}`, 302);
      }
      set.status = 404;
      return { error: "Dashboard not configured" };
    })
    .all("*", ({ set }) => {
      set.status = 404;
      return { error: "Not found" };
    });
}
