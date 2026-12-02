import {
  ButtonStyle,
  ChannelType,
  ComponentType,
  MessageFlags,
  PermissionFlagsBits,
  type ButtonInteraction,
  TextInputStyle,
  type ForumChannel,
  type MessageContextMenuCommandInteraction,
  type ModalSubmitInteraction,
} from "discord.js";
import type { CommunityConfig } from "./config.js";

export const REPORT_COMMAND = "Report as bug";
const MODAL_PREFIX = "report-bug:";

export function guessPlatformTag(input: { channelName?: string; roleNames: string[]; platformTags: string[] }): string | undefined {
  const fromChannel = input.platformTags.find((tag) => tag.toLowerCase() === input.channelName?.toLowerCase());
  if (fromChannel) return fromChannel;
  const fromRoles = input.platformTags.filter((tag) => input.roleNames.includes(tag));
  return fromRoles.length === 1 ? fromRoles[0] : undefined;
}

export function reportTitle(content: string): string {
  const firstLine = content.replace(/<[@#&!]*\d+>/g, "").split("\n").find((line) => line.trim())?.trim() ?? "";
  return firstLine.length > 90 ? `${firstLine.slice(0, 87).trimEnd()}…` : firstLine;
}

export function reportBody(input: { details: string; authorId: string; messageUrl: string; reporterId: string }): string {
  const credit = input.authorId === input.reporterId
    ? `Reported by <@${input.authorId}>`
    : `Reported by <@${input.authorId}>, moved here by <@${input.reporterId}>`;
  return `${input.details.trim()}\n\n-# ${credit} · [original message](${input.messageUrl})`;
}

export function reportModal(message: { channelId: string; id: string; content: string }) {
  return {
    custom_id: `${MODAL_PREFIX}${message.channelId}:${message.id}`,
    title: "Report as bug",
    components: [
      {
        type: ComponentType.ActionRow as const,
        components: [{
          type: ComponentType.TextInput as const,
          custom_id: "title",
          label: "Title: the bug in one line",
          style: TextInputStyle.Short,
          max_length: 100,
          required: true,
          value: reportTitle(message.content) || undefined,
        }],
      },
      {
        type: ComponentType.ActionRow as const,
        components: [{
          type: ComponentType.TextInput as const,
          custom_id: "details",
          label: "Version, steps, expected vs actual",
          style: TextInputStyle.Paragraph,
          max_length: 3_500,
          required: true,
          value: message.content.slice(0, 3_500) || undefined,
        }],
      },
    ],
  };
}

export async function openReportModal(interaction: MessageContextMenuCommandInteraction): Promise<void> {
  await interaction.showModal(reportModal(interaction.targetMessage));
}

const OFFER_MARKER = /\n?\s*\[report-bug\]\s*$/i;
const FROM_PREFIX = "report-from:";

export function extractReportOffer(text: string): { text: string; offer: boolean } {
  const offer = OFFER_MARKER.test(text);
  return { text: offer ? text.replace(OFFER_MARKER, "").trimEnd() : text, offer };
}

export function reportOfferButton(channelId: string, messageId: string) {
  return [{
    type: ComponentType.ActionRow as const,
    components: [{
      type: ComponentType.Button as const,
      style: ButtonStyle.Primary as const,
      label: "Report as bug",
      emoji: { name: "🐛" },
      custom_id: `${FROM_PREFIX}${channelId}:${messageId}`,
    }],
  }];
}

export function isReportOffer(customId: string): boolean {
  return customId.startsWith(FROM_PREFIX);
}

export async function openReportFromOffer(interaction: ButtonInteraction): Promise<void> {
  const [channelId, messageId] = interaction.customId.slice(FROM_PREFIX.length).split(":");
  const channel = channelId ? await interaction.guild?.channels.fetch(channelId).catch(() => null) : null;
  const message = channel?.isTextBased() && messageId ? await channel.messages.fetch(messageId).catch(() => null) : null;
  if (!message) {
    await interaction.reply({ content: "I couldn't find the original message anymore.", flags: MessageFlags.Ephemeral });
    return;
  }
  const allowed = interaction.user.id === message.author.id || interaction.memberPermissions?.has(PermissionFlagsBits.ManageThreads);
  if (!allowed) {
    await interaction.reply({ content: "Only the person who reported it or the team can file this one 🙂", flags: MessageFlags.Ephemeral });
    return;
  }
  await interaction.showModal(reportModal(message));
}

export function isReportModal(customId: string): boolean {
  return customId.startsWith(MODAL_PREFIX);
}

export async function submitReport(interaction: ModalSubmitInteraction, config: CommunityConfig): Promise<void> {
  await interaction.deferReply({ flags: MessageFlags.Ephemeral });
  const [channelId, messageId] = interaction.customId.slice(MODAL_PREFIX.length).split(":");
  const guild = interaction.guild;
  const forum = guild?.channels.cache.find(
    (channel): channel is ForumChannel => channel.type === ChannelType.GuildForum && channel.name === config.bugsForum,
  );
  if (!guild || !forum || !channelId || !messageId) {
    await interaction.editReply(`I couldn't find the #${config.bugsForum} forum.`);
    return;
  }

  const source = await guild.channels.fetch(channelId).catch(() => null);
  const original = source?.isTextBased() ? await source.messages.fetch(messageId).catch(() => null) : null;
  const member = await guild.members.fetch(original?.author.id ?? interaction.user.id).catch(() => null);
  const platform = guessPlatformTag({
    channelName: source?.name,
    roleNames: member?.roles.cache.map((role) => role.name) ?? [],
    platformTags: config.platformTags,
  });
  const tagId = forum.availableTags.find((tag) => tag.name === (platform ?? config.needsInfoTag))?.id;

  const post = await forum.threads.create({
    name: interaction.fields.getTextInputValue("title").slice(0, 100),
    message: {
      content: reportBody({
        details: interaction.fields.getTextInputValue("details"),
        authorId: original?.author.id ?? interaction.user.id,
        messageUrl: `https://discord.com/channels/${guild.id}/${channelId}/${messageId}`,
        reporterId: interaction.user.id,
      }),
      allowedMentions: { parse: [] },
    },
    appliedTags: tagId ? [tagId] : [],
  });

  await original?.reply({ content: `🐛 Reported in <#${post.id}>`, allowedMentions: { parse: [], repliedUser: false } }).catch(() => undefined);
  await interaction.editReply(`Done: <#${post.id}>${platform ? "" : ". Add a platform tag there so the team knows where it happens."}`);
}
