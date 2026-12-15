import { createServerApp } from "./app.ts";
import { createAuth } from "./auth/index.ts";
import { loadConfig } from "./config.ts";
import { createPgliteDatabase, createPostgresDatabase } from "./db/client.ts";
import { runMigrations } from "./db/migrate.ts";
import { seedOfficialMarketplace } from "./db/seed.ts";
import { createEmbeddedBotController } from "./routes/bot.ts";

async function main() {
  const config = loadConfig();
  const dbHandle = config.databaseUrl
    ? createPostgresDatabase(config.databaseUrl)
    : await createPgliteDatabase(config.pgliteDir ?? undefined);

  await runMigrations(dbHandle.sql);
  await seedOfficialMarketplace(dbHandle.db, {
    officialKey: config.officialKey,
    communityKey: config.communityKey,
  });

  const auth = createAuth(dbHandle.db, config);
  const bot = createEmbeddedBotController(config);
  const app = createServerApp({ db: dbHandle.db, sql: dbHandle.sql, auth, config, bot });

  app.listen({ hostname: config.host, port: config.port });
  console.log(
    `[server] listening on http://${config.host}:${config.port} (db: ${config.databaseUrl ? "postgres" : "pglite"}, bot: ${config.discordBotEnabled ? "enabled" : "standby"})`,
  );

  if (config.discordBotEnabled) {
    void bot.start();
  }

  let closing = false;
  const shutdown = async (signal: string) => {
    if (closing) return;
    closing = true;
    console.log(`[server] shutting down (${signal})`);
    await bot.stop().catch(() => undefined);
    await app.stop().catch(() => undefined);
    await dbHandle.close().catch(() => undefined);
    process.exit(0);
  };

  process.on("SIGINT", () => void shutdown("SIGINT"));
  process.on("SIGTERM", () => void shutdown("SIGTERM"));
}

main().catch((error) => {
  console.error("[server] fatal startup error:", error);
  process.exit(1);
});
