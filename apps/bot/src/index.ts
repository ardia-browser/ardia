import { createServer } from "node:http";
import { startDiscordBotRuntime, type DiscordBotRuntime } from "./runtime.js";

async function main(): Promise<void> {
  let runtime: DiscordBotRuntime | undefined;
  const runtimeStart = startDiscordBotRuntime();

  const healthPort = Number.parseInt(process.env.PORT || "", 10);
  const healthServer = Number.isFinite(healthPort) && healthPort > 0
    ? createServer((req, res) => {
        if (req.url === "/health" || req.url === "/") {
          res.writeHead(200, { "Content-Type": "application/json" });
          res.end(JSON.stringify({ ok: true, ready: runtime?.isReady() ?? false, model: runtime?.modelId ?? null }));
          return;
        }
        res.writeHead(404);
        res.end();
      })
    : undefined;

  let shuttingDown = false;
  const shutdown = async (signal: string) => {
    if (shuttingDown) return;
    shuttingDown = true;
    console.log(`Shutting down (${signal})...`);
    healthServer?.close();
    const started = await runtimeStart.catch(() => undefined);
    await started?.stop();
    process.exit(0);
  };

  process.on("SIGINT", () => void shutdown("SIGINT"));
  process.on("SIGTERM", () => void shutdown("SIGTERM"));

  runtime = await runtimeStart;
  if (healthServer) {
    healthServer.listen(healthPort, "0.0.0.0");
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
