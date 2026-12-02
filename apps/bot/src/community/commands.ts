import {
  ApplicationCommandOptionType,
  ApplicationCommandType,
  MessageFlags,
  PermissionFlagsBits,
  type APIMessageTopLevelComponent,
  type ChatInputCommandInteraction,
  type RESTPostAPIApplicationCommandsJSONBody,
  type RESTPostAPIChatInputApplicationCommandsJSONBody,
} from "discord.js";
import { downloadCard, helpCard } from "./cards.js";
import type { CommunityConfig } from "./config.js";
import { REPORT_COMMAND } from "./report.js";
import { handleDuplicate, handleIssue } from "./triage.js";

const shareOption = {
  type: ApplicationCommandOptionType.Boolean,
  name: "share",
  description: "Post it in the channel for everyone (default: only you see it)",
  required: false,
} as const;

const STAFF = String(PermissionFlagsBits.ManageThreads);

export const PUBLIC_COMMANDS: RESTPostAPIChatInputApplicationCommandsJSONBody[] = [
  { name: "help", description: "Everything the Ardia bot can do" },
  { name: "download", description: "Get Ardia: Mac, Windows, Linux, iPhone (TestFlight), Android, nightly", options: [shareOption] },
];

export const STAFF_COMMANDS: RESTPostAPIChatInputApplicationCommandsJSONBody[] = [
  {
    name: "duplicate",
    description: "Close this post as a duplicate of another one",
    default_member_permissions: STAFF,
    options: [{
      type: ApplicationCommandOptionType.String,
      name: "of",
      description: "The original post: type a few words of its title, or paste its link",
      required: true,
      autocomplete: true,
    }],
  },
  {
    name: "issue",
    description: "Track this bug on GitHub",
    default_member_permissions: STAFF,
    options: [
      { type: ApplicationCommandOptionType.Subcommand, name: "create", description: "Open a GitHub issue from this post" },
      {
        type: ApplicationCommandOptionType.Subcommand,
        name: "link",
        description: "Link this post to an existing GitHub issue",
        options: [{ type: ApplicationCommandOptionType.Integer, name: "number", description: "Issue number", required: true, min_value: 1 }],
      },
    ],
  },
];

export const COMMANDS: RESTPostAPIApplicationCommandsJSONBody[] = [
  ...PUBLIC_COMMANDS,
  ...STAFF_COMMANDS,
  { type: ApplicationCommandType.Message, name: REPORT_COMMAND },
];

export function commandCard(name: string, isStaff = false): APIMessageTopLevelComponent[] | undefined {
  switch (name) {
    case "help":
      return helpCard({ commands: PUBLIC_COMMANDS, staffCommands: isStaff ? STAFF_COMMANDS : [], reportCommand: REPORT_COMMAND });
    case "download":
      return downloadCard();
    default:
      return undefined;
  }
}

export async function handleCommand(interaction: ChatInputCommandInteraction, config: CommunityConfig): Promise<boolean> {
  if (interaction.commandName === "duplicate") {
    await handleDuplicate(interaction, config);
    return true;
  }
  if (interaction.commandName === "issue") {
    await handleIssue(interaction, config);
    return true;
  }
  const isStaff = interaction.memberPermissions?.has(PermissionFlagsBits.ManageThreads) ?? false;
  const components = commandCard(interaction.commandName, isStaff);
  if (!components) return false;
  const share = interaction.commandName !== "help" && (interaction.options.getBoolean("share") ?? false);
  await interaction.reply({
    components,
    flags: share ? MessageFlags.IsComponentsV2 : MessageFlags.IsComponentsV2 | MessageFlags.Ephemeral,
    allowedMentions: { parse: [] },
  });
  return true;
}
