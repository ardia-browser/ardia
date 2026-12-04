import {
  ButtonStyle,
  ChannelType,
  ComponentType,
  MessageFlags,
  type AnyThreadChannel,
  type AutocompleteInteraction,
  type ChatInputCommandInteraction,
  type ForumChannel,
} from "discord.js";
import { REPOSITORY_URL } from "../repository.js";
import type { CommunityConfig } from "./config.js";
import { forumCandidates, parsePostId, rankPosts } from "./forum.js";
import { createIssue, getIssue } from "./github.js";

const GITHUB_LABELS: Record<string, string> = {
  Windows: "windows",
  Linux: "linux",
  iOS: "ios",
  Android: "android",
};

export type ForumThread = AnyThreadChannel & { parent: ForumChannel };

export function forumThread(interaction: { channel: ChatInputCommandInteraction["channel"] }, forums: string[]): ForumThread | undefined {
  const channel = interaction.channel;
  if (!channel?.isThread()) return undefined;
  const parent = channel.parent;
  if (parent?.type !== ChannelType.GuildForum || !forums.includes(parent.name)) return undefined;
  return channel as ForumThread;
}

export function tagIds(thread: ForumThread, add: string[], remove: string[] = []): string[] {
  const id = (name: string) => thread.parent.availableTags.find((tag) => tag.name === name)?.id;
  const removed = new Set(remove.map(id));
  const kept = thread.appliedTags.filter((tag) => !removed.has(tag));
  const added = add.map(id).filter((tag): tag is string => Boolean(tag) && !kept.includes(tag as string));
  return [...kept, ...added].slice(0, 5);
}

export function issueLabels(tagNames: string[]): string[] {
  return ["bug", ...tagNames.flatMap((name) => GITHUB_LABELS[name] ?? [])];
}

export function issueBody(content: string, threadUrl: string): string {
  return `${content.trim()}\n\n---\nReported on Discord: ${threadUrl}`;
}

export function newIssueUrl(title: string, threadUrl: string, labels: string[]): string {
  const params = new URLSearchParams({
    title: title.slice(0, 80),
    body: `Reported on Discord, details there: ${threadUrl}`,
    labels: labels.join(","),
  });
  return `${REPOSITORY_URL}/issues/new?${params}`;
}

export async function handleDuplicate(interaction: ChatInputCommandInteraction, config: CommunityConfig): Promise<void> {
  const thread = forumThread(interaction, [config.bugsForum, config.ideasForum]);
  if (!thread) {
    await interaction.reply({ content: `Use this inside a post in #${config.bugsForum} or #${config.ideasForum}.`, flags: MessageFlags.Ephemeral });
    return;
  }
  const originalId = parsePostId(interaction.options.getString("of", true));
  const target = originalId ? await interaction.guild?.channels.fetch(originalId).catch(() => null) : null;
  if (!target?.isThread() || target.id === thread.id || target.parentId !== thread.parentId) {
    await interaction.reply({ content: "Pick another post from the same forum: type a few words of its title, or paste its link.", flags: MessageFlags.Ephemeral });
    return;
  }
  const original = target;

  await interaction.deferReply({ flags: MessageFlags.Ephemeral });
  await closeAsDuplicate(thread, original, config);
  await interaction.editReply(`Closed and linked to <#${original.id}>.`);
}

export async function closeAsDuplicate(thread: ForumThread, original: AnyThreadChannel, config: CommunityConfig, others: AnyThreadChannel[] = []): Promise<void> {
  for (const post of [original, ...others]) {
    await post.send({ content: `➕ One more report: <#${thread.id}>`, allowedMentions: { parse: [] } }).catch(() => undefined);
  }
  await thread.send({
    content: `♻️ Merged into <#${original.id}>. Drop a 👍 and any extra details there!`,
    allowedMentions: { parse: [] },
  });
  await thread.setAppliedTags(tagIds(thread, [config.duplicateTag], [config.possibleDuplicateTag])).catch(() => undefined);
  await thread.setLocked(true).catch(() => undefined);
  await thread.setArchived(true).catch(() => undefined);
}

export async function suggestOriginals(interaction: AutocompleteInteraction, config: CommunityConfig): Promise<void> {
  const thread = forumThread(interaction, [config.bugsForum, config.ideasForum]);
  if (!thread) {
    await interaction.respond([]);
    return;
  }
  const posts = rankPosts(interaction.options.getFocused(), await forumCandidates(thread.parent, thread.id));
  await interaction.respond(posts.map((post) => ({ name: post.title.slice(0, 100), value: post.id })));
}

export async function markTracked(thread: ForumThread, url: string, config: CommunityConfig): Promise<void> {
  await thread.send({ content: `🔗 Now tracked on GitHub: <${url}>`, allowedMentions: { parse: [] } });
  await thread.setAppliedTags(tagIds(thread, [config.trackedTag], [config.needsInfoTag, config.possibleDuplicateTag])).catch(() => undefined);
}

export async function handleIssue(interaction: ChatInputCommandInteraction, config: CommunityConfig): Promise<void> {
  const thread = forumThread(interaction, [config.bugsForum]);
  if (!thread) {
    await interaction.reply({
      content: `Use this inside a post in #${config.bugsForum}. Feature ideas stay in Discord or GitHub Discussions.`,
      flags: MessageFlags.Ephemeral,
    });
    return;
  }

  if (interaction.options.getSubcommand() === "link") {
    await interaction.deferReply({ flags: MessageFlags.Ephemeral });
    const url = await getIssue(interaction.options.getInteger("number", true), config.githubToken).then((issue) => issue.html_url).catch(() => undefined);
    if (!url) {
      await interaction.editReply("I couldn't find that issue on GitHub.");
      return;
    }
    await markTracked(thread, url, config);
    await interaction.editReply("Linked.");
    return;
  }

  await interaction.deferReply({ flags: MessageFlags.Ephemeral });
  const starter = await thread.fetchStarterMessage().catch(() => null);
  const tagNames = thread.appliedTags.map((id) => thread.parent.availableTags.find((tag) => tag.id === id)?.name ?? "");
  const body = issueBody(starter?.content ?? "", thread.url);
  const labels = issueLabels(tagNames);

  if (!config.githubToken) {
    await interaction.editReply({
      components: [
        {
          type: ComponentType.Container,
          components: [
            { type: ComponentType.TextDisplay, content: "No GitHub token is set, so open the issue yourself (it's prefilled), then run `/issue link` with its number." },
            {
              type: ComponentType.ActionRow,
              components: [{ type: ComponentType.Button, style: ButtonStyle.Link, label: "Open prefilled issue", url: newIssueUrl(thread.name, thread.url, labels) }],
            },
          ],
        },
      ],
      flags: MessageFlags.IsComponentsV2,
    });
    return;
  }

  const issue = await createIssue(config.githubToken, { title: thread.name, body, labels });
  await markTracked(thread, issue.html_url, config);
  await interaction.editReply(`Created #${issue.number}.`);
}
