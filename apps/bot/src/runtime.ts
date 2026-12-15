import { Events } from "discord.js";
import { SupportAssistant, SYSTEM_PROMPT } from "./assistant.js";
import { loadConfig } from "./config.js";
import { createDiscordBot } from "./discord.js";
import { createBotModel } from "./model.js";
import { createReleaseStatusTracker } from "./releaseStatus.js";
import { RepositoryCache } from "./repository.js";
import { shutdownTelemetry, startTelemetry } from "./telemetry.js";
import type { DiscordBotRuntime } from "./runtime-types.js";

export type { DiscordBotRuntime } from "./runtime-types.js";

export async function startDiscordBotRuntime(): Promise<DiscordBotRuntime> {
  const config = loadConfig();
  if (!config.discordBotToken) {
    throw new Error("DISCORD_BOT_TOKEN is required to start the Discord bot");
  }

  startTelemetry(config);

  const model = createBotModel(config, SYSTEM_PROMPT);
  const repository = new RepositoryCache();
  const assistant = new SupportAssistant(config, model, repository);
  const client = createDiscordBot(config, assistant);
  const releaseStatus = createReleaseStatusTracker(client, config);
  client.once(Events.ClientReady, () => releaseStatus?.start());

  try {
    await client.login(config.discordBotToken);
  } catch (error) {
    releaseStatus?.stop();
    await client.destroy();
    await repository.close().catch(() => undefined);
    await shutdownTelemetry().catch(() => undefined);
    throw error;
  }
  void repository.warm();

  let stopped = false;

  return {
    modelId: config.modelId,
    isReady: () => client.isReady(),
    async stop() {
      if (stopped) return;
      stopped = true;
      releaseStatus?.stop();
      await client.destroy();
      await repository.close().catch(() => undefined);
      await shutdownTelemetry().catch(() => undefined);
    },
  };
}
