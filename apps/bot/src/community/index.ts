import { Events, MessageFlags, type Client } from "discord.js";
import type { SupportAssistant } from "../assistant.js";
import type { ModelFactory } from "../model.js";
import { COMMANDS, handleCommand } from "./commands.js";
import type { CommunityConfig } from "./config.js";
import { handleConfirmation, parseConfirmation } from "./confirm.js";
import { handleNewForumPost, handlePostActivity, recheckPost } from "./forum.js";
import { handleNewQuestion } from "./questions.js";
import { REPORT_COMMAND, isReportModal, isReportOffer, openReportFromOffer, openReportModal, submitReport } from "./report.js";
import { syncForum } from "./sync.js";
import { suggestOriginals } from "./triage.js";

let maintaining = false;

async function maintain(client: Client<true>, config: CommunityConfig): Promise<void> {
  if (maintaining) return;
  maintaining = true;
  try {
    for (const guild of client.guilds.cache.values()) {
      if (config.guildId && guild.id !== config.guildId) continue;
      await syncForum(guild, config).catch((error) => console.error("Failed to sync forum", error instanceof Error ? error.message : error));
    }
  } finally {
    maintaining = false;
  }
}

export function registerCommunity(client: Client, config: CommunityConfig, createModel?: ModelFactory, assistant?: SupportAssistant): void {
  client.once(Events.ClientReady, async (readyClient) => {
    try {
      if (config.guildId) {
        await readyClient.application.commands.set(COMMANDS, config.guildId);
      } else {
        await readyClient.application.commands.set(COMMANDS);
      }
    } catch (error) {
      console.error("Failed to register community commands", error instanceof Error ? error.message : error);
    }

    if (config.maintenanceMinutes > 0) {
      const run = () => void maintain(readyClient, config);
      setTimeout(run, 30_000);
      setInterval(run, config.maintenanceMinutes * 60_000);
    }
  });

  client.on(Events.InteractionCreate, async (interaction) => {
    try {
      if (interaction.isAutocomplete()) {
        if (interaction.commandName === "duplicate") await suggestOriginals(interaction, config);
      } else if (interaction.isChatInputCommand()) {
        await handleCommand(interaction, config);
      } else if (interaction.isMessageContextMenuCommand() && interaction.commandName === REPORT_COMMAND) {
        await openReportModal(interaction);
      } else if (interaction.isButton() && isReportOffer(interaction.customId)) {
        await openReportFromOffer(interaction);
      } else if (interaction.isButton() && parseConfirmation(interaction.customId)) {
        await handleConfirmation(interaction, config);
      } else if (interaction.isModalSubmit() && isReportModal(interaction.customId)) {
        await submitReport(interaction, config);
      }
    } catch (error) {
      console.error("Failed to handle interaction", error instanceof Error ? error.message : error);
      if (interaction.isRepliable() && (interaction.deferred || interaction.replied)) {
        await interaction.editReply("Sorry, something went wrong. Try again in a moment.").catch(() => undefined);
      } else if (interaction.isRepliable()) {
        await interaction.reply({ content: "Sorry, something went wrong. Try again in a moment.", flags: MessageFlags.Ephemeral }).catch(() => undefined);
      }
    }
  });

  const recheck = (work: () => Promise<void>) =>
    work().catch((error) => console.error("Failed to recheck a forum post", error instanceof Error ? error.message : error));

  client.on(Events.MessageCreate, (message) => void recheck(() => handlePostActivity(message, config)));
  client.on(Events.MessageUpdate, (_old, message) => void recheck(async () => handlePostActivity(message.partial ? await message.fetch() : message, config)));
  client.on(Events.ThreadUpdate, (before, after) => {
    if (before.appliedTags.join() !== after.appliedTags.join()) void recheck(() => recheckPost(after, config));
  });

  client.on(Events.ThreadCreate, async (thread, newlyCreated) => {
    if (!newlyCreated) return;
    try {
      await handleNewForumPost(
        thread,
        config,
        config.aiDedupe && createModel ? createModel() : undefined,
        config.aiDedupe ? assistant : undefined,
      );
      await handleNewQuestion(thread, config, config.aiDedupe ? assistant : undefined);
    } catch (error) {
      console.error("Failed to check new forum post", error instanceof Error ? error.message : error);
    }
  });
}
