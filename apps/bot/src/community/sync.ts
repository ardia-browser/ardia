import { ChannelType, SnowflakeUtil, type AnyThreadChannel, type ForumChannel, type Guild } from "discord.js";
import { REPOSITORY } from "../repository.js";
import type { CommunityConfig } from "./config.js";
import { getIssue, type GitHubIssue } from "./github.js";

const MAX_GITHUB_CHECKS = 25;
const DAY_MS = 86_400_000;

export function trackedIssueNumber(texts: string[]): number | undefined {
  const pattern = new RegExp(`github\\.com/${REPOSITORY.replace("/", "\\/")}/issues/(\\d+)`);
  for (const text of [...texts].reverse()) {
    const match = text.match(pattern);
    if (match?.[1]) return Number.parseInt(match[1], 10);
  }
  return undefined;
}

export type SyncAction = "fixed" | "not_planned" | undefined;

export function syncAction(issue: Pick<GitHubIssue, "state" | "state_reason">): SyncAction {
  if (issue.state !== "closed") return undefined;
  return issue.state_reason === "not_planned" ? "not_planned" : "fixed";
}

export type CleanupAction = "close-needs-info" | "archive-fixed" | undefined;

export function cleanupAction(input: { tagNames: string[]; lastActivity: Date; now: Date; staleDays: number; needsInfoTag: string; fixedTag: string }): CleanupAction {
  const idleDays = (input.now.getTime() - input.lastActivity.getTime()) / DAY_MS;
  if (idleDays < input.staleDays) return undefined;
  if (input.tagNames.includes(input.fixedTag)) return "archive-fixed";
  if (input.tagNames.includes(input.needsInfoTag)) return "close-needs-info";
  return undefined;
}

function lastActivity(thread: AnyThreadChannel): Date {
  const id = thread.lastMessageId;
  return id ? new Date(SnowflakeUtil.timestampFrom(id)) : thread.createdAt ?? new Date();
}

async function applyIssueStatus(thread: AnyThreadChannel, forum: ForumChannel, config: CommunityConfig, budget: { left: number }): Promise<void> {
  const tagName = (id: string) => forum.availableTags.find((tag) => tag.id === id)?.name ?? "";
  const tagId = (name: string) => forum.availableTags.find((tag) => tag.name === name)?.id;
  const names = thread.appliedTags.map(tagName);
  if (!names.includes(config.trackedTag) || names.includes(config.fixedTag) || budget.left <= 0) return;

  const botId = thread.client.user.id;
  const messages = await thread.messages.fetch({ limit: 50 }).catch(() => undefined);
  const texts = [...(messages?.values() ?? [])].filter((message) => message.author.id === botId).map((message) => message.content).reverse();
  const number = trackedIssueNumber(texts);
  if (!number) return;
  budget.left--;
  const issue = await getIssue(number, config.githubToken);
  const action = syncAction(issue);
  if (!action) return;

  const drop = new Set([config.trackedTag, config.confirmedTag, config.needsInfoTag, config.possibleDuplicateTag].map(tagId));
  const kept = thread.appliedTags.filter((id) => !drop.has(id));
  if (action === "fixed") {
    const reporter = thread.ownerId && thread.ownerId !== botId ? thread.ownerId : undefined;
    await thread.send({
      content: `🛠️ **Fixed!** [#${number}](<${issue.html_url}>) ships in an upcoming build.${reporter ? ` Thanks <@${reporter}> 🙌` : ""}`,
      allowedMentions: { parse: [], users: reporter ? [reporter] : [] },
    });
    const fixed = tagId(config.fixedTag);
    await thread.setAppliedTags([...kept, ...(fixed ? [fixed] : [])].slice(0, 5)).catch(() => undefined);
  } else {
    await thread.send({ content: `🚫 Closed on GitHub as not planned ([#${number}](<${issue.html_url}>)).`, allowedMentions: { parse: [] } });
    await thread.setAppliedTags(kept).catch(() => undefined);
  }
}

async function cleanUp(thread: AnyThreadChannel, forum: ForumChannel, config: CommunityConfig, now: Date): Promise<void> {
  const tagNames = thread.appliedTags.map((id) => forum.availableTags.find((tag) => tag.id === id)?.name ?? "");
  const action = cleanupAction({
    tagNames,
    lastActivity: lastActivity(thread),
    now,
    staleDays: config.staleDays,
    needsInfoTag: config.needsInfoTag,
    fixedTag: config.fixedTag,
  });
  if (action === "close-needs-info") {
    await thread.send({
      content: "💤 Closing for now, we're still missing a few details. Reply anytime and it reopens.",
      allowedMentions: { parse: [] },
    });
  }
  if (action) await thread.setArchived(true).catch(() => undefined);
}

export async function syncForum(guild: Guild, config: CommunityConfig, now = new Date()): Promise<void> {
  const forum = guild.channels.cache.find(
    (channel): channel is ForumChannel => channel.type === ChannelType.GuildForum && channel.name === config.bugsForum,
  );
  if (!forum) return;
  const active = await forum.threads.fetchActive();
  const budget = { left: MAX_GITHUB_CHECKS };
  for (const thread of active.threads.values()) {
    if (thread.parentId !== forum.id) continue;
    try {
      await applyIssueStatus(thread, forum, config, budget);
      await cleanUp(thread, forum, config, now);
    } catch (error) {
      console.error("Failed to sync forum post", thread.id, error instanceof Error ? error.message : error);
    }
  }
}
