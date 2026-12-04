import type { LanguageModel } from "ai";
import type { SupportAssistant } from "../assistant.js";
import { ChannelType, MessageFlags, type AnyThreadChannel, type ForumChannel, type Message } from "discord.js";
import type { CommunityConfig } from "./config.js";
import { triageCard, updateMissingBlock } from "./confirm.js";
import { judgeDuplicates } from "./dedupe.js";
import { checkExistingFeature } from "./existing.js";
import { searchIssues, type GitHubIssue } from "./github.js";

export type MissingDetail = "platform" | "version" | "steps";

const STOP_WORDS = new Set([
  "a", "an", "the", "and", "or", "but", "is", "are", "was", "were", "be", "been", "it", "its", "in", "on", "at",
  "to", "of", "for", "with", "when", "i", "my", "me", "you", "your", "this", "that", "not", "no", "can", "cant",
  "doesnt", "dont", "does", "do", "anymore", "longer", "please", "add", "option", "ardia", "bug", "issue", "feature",
  "request", "would", "like", "have", "has", "get", "there", "some", "any", "all", "from", "by", "as", "if", "into",
  "work", "works", "working", "worked", "stop", "stops", "stopped", "again", "broken", "break", "breaks", "wrong", "problem",
  "tab", "tabs", "page", "pages", "browser", "window", "windows", "app", "update", "since",
]);

const SYNONYMS: Record<string, string> = {
  pip: "pip",
  "picture-in-picture": "pip",
  url: "link",
  links: "link",
  auto: "automat",
  automatic: "automat",
  automatically: "automat",
  crashes: "crash",
  crashing: "crash",
  crashed: "crash",
  mac: "macos",
  osx: "macos",
};

function stem(word: string): string {
  const mapped = SYNONYMS[word];
  if (mapped) return mapped;
  for (const suffix of ["ically", "ally", "ing", "ed", "es", "s"]) {
    if (word.length > suffix.length + 3 && word.endsWith(suffix)) return word.slice(0, -suffix.length);
  }
  return word;
}

export function searchWords(text: string, limit = 3): string[] {
  const words = text
    .toLowerCase()
    .replace(/[’']/g, "")
    .replace(/[^a-z0-9\s-]/g, " ")
    .split(/[\s-]+/)
    .filter((word) => word.length > 2 && !STOP_WORDS.has(word));
  return [...new Set(words)].sort((a, b) => b.length - a.length).slice(0, limit);
}

export async function searchGitHubCandidates(title: string, token?: string): Promise<GitHubIssue[]> {
  const words = searchWords(title);
  for (const count of [words.length, 2]) {
    if (count < 2) break;
    const found = await searchIssues(words.slice(0, count), token).catch(() => []);
    if (found.length) return found;
  }
  return [];
}

export async function resolveDuplicates(input: {
  post: { title: string; content: string };
  posts: Candidate[];
  issues: GitHubIssue[];
  model?: LanguageModel;
}): Promise<{ similar: SimilarPost[]; issues: SimilarIssue[]; judgedByModel: boolean }> {
  const strict = { similar: findSimilar(input.post.title, input.posts), issues: similarIssues(input.post.title, input.issues), judgedByModel: false };
  if (!input.model) return strict;
  const loosePosts = findSimilar(input.post.title, input.posts, 8, { minShared: 1, minScore: 0.2 });
  const looseIssues = input.issues.slice(0, 5);
  const ids = await judgeDuplicates(input.model, input.post, [
    ...loosePosts.map((post) => ({ id: `post:${post.id}`, title: post.title })),
    ...looseIssues.map((issue) => ({ id: `issue:${issue.number}`, title: issue.title })),
  ]);
  if (!ids) return strict;
  const chosen = new Set(ids);
  return {
    similar: loosePosts.filter((post) => chosen.has(`post:${post.id}`)).slice(0, 3),
    issues: looseIssues
      .filter((issue) => chosen.has(`issue:${issue.number}`))
      .slice(0, 2)
      .map((issue) => ({ number: issue.number, title: issue.title, url: issue.html_url, closed: issue.state === "closed" })),
    judgedByModel: true,
  };
}

export function keywords(text: string): Set<string> {
  const normalized = text
    .toLowerCase()
    .replace(/picture[\s-]in[\s-]picture/g, "pip")
    .replace(/[’']/g, "")
    .replace(/[^a-z0-9\s-]/g, " ");
  return new Set(
    normalized
      .split(/[\s-]+/)
      .filter((word) => word.length > 1 && !STOP_WORDS.has(word))
      .map(stem),
  );
}

export interface Candidate {
  id: string;
  title: string;
}

export interface SimilarPost extends Candidate {
  score: number;
  shared: string[];
}

export function findSimilar(title: string, candidates: Candidate[], limit = 3, threshold = { minShared: 2, minScore: 0.4 }): SimilarPost[] {
  const target = keywords(title);
  if (target.size === 0) return [];
  return candidates
    .map((candidate) => {
      const words = keywords(candidate.title);
      const shared = [...target].filter((word) => words.has(word));
      const score = words.size ? shared.length / Math.min(target.size, words.size) : 0;
      return { ...candidate, score, shared };
    })
    .filter((candidate) => candidate.shared.length >= threshold.minShared && candidate.score >= threshold.minScore)
    .sort((a, b) => b.score - a.score)
    .slice(0, limit);
}

export function parsePostId(input: string): string | undefined {
  const match = input.trim().match(/(?:channels\/\d+\/|<#)?(\d{17,20})>?\/?$/);
  return match?.[1];
}

export function rankPosts(query: string, candidates: Candidate[], limit = 25): Candidate[] {
  const words = [...keywords(query)];
  if (!words.length) return candidates.slice(0, limit);
  return candidates
    .map((candidate) => {
      const title = keywords(candidate.title);
      const hits = words.filter((word) => [...title].some((t) => t.startsWith(word) || word.startsWith(t))).length;
      return { candidate, hits };
    })
    .filter(({ hits }) => hits > 0)
    .sort((a, b) => b.hits - a.hits)
    .slice(0, limit)
    .map(({ candidate }) => candidate);
}

export function missingBugDetails(input: { tagNames: string[]; content: string; platformTags: string[]; askPlatform?: boolean }): MissingDetail[] {
  const missing: MissingDetail[] = [];
  if (input.askPlatform !== false && !input.tagNames.some((name) => input.platformTags.includes(name))) missing.push("platform");
  const hasVersion = /\b\d+\.\d+(\.\d+)?\b/.test(input.content) || input.tagNames.includes("Nightly");
  if (!hasVersion) missing.push("version");
  if (input.content.trim().length < 80) missing.push("steps");
  return missing;
}

export interface SimilarIssue {
  number: number;
  title: string;
  url: string;
  closed: boolean;
}

export function similarIssues(title: string, issues: GitHubIssue[], limit = 2): SimilarIssue[] {
  const byId = new Map(issues.map((issue) => [String(issue.number), issue]));
  return findSimilar(title, issues.map((issue) => ({ id: String(issue.number), title: issue.title })), limit).flatMap((match) => {
    const issue = byId.get(match.id);
    return issue ? [{ number: issue.number, title: issue.title, url: issue.html_url, closed: issue.state === "closed" }] : [];
  });
}

async function starterContent(thread: AnyThreadChannel): Promise<string> {
  for (let attempt = 0; attempt < 3; attempt++) {
    const starter = await thread.fetchStarterMessage().catch(() => null);
    if (starter) return starter.content;
    await new Promise((resolve) => setTimeout(resolve, 1_000));
  }
  return "";
}

export async function forumCandidates(forum: ForumChannel, excludeId: string): Promise<Candidate[]> {
  const [active, archived] = await Promise.all([
    forum.threads.fetchActive().catch(() => undefined),
    forum.threads.fetchArchived({ limit: 100 }).catch(() => undefined),
  ]);
  const threads = [...(active?.threads.values() ?? []), ...(archived?.threads.values() ?? [])];
  return threads
    .filter((thread) => thread.parentId === forum.id && thread.id !== excludeId)
    .map((thread) => ({ id: thread.id, title: thread.name }));
}

export async function handleNewForumPost(thread: AnyThreadChannel, config: CommunityConfig, model?: LanguageModel, assistant?: SupportAssistant): Promise<void> {
  const forum = thread.parent;
  if (!forum || forum.type !== ChannelType.GuildForum) return;
  const kind = forum.name === config.bugsForum ? "bug" : forum.name === config.ideasForum ? "idea" : undefined;
  if (!kind) return;

  const tagName = (id: string) => forum.availableTags.find((tag) => tag.id === id)?.name ?? "";
  const tagId = (name: string) => forum.availableTags.find((tag) => tag.name === name)?.id;
  const tagNames = thread.appliedTags.map(tagName);

  const content = await starterContent(thread);
  const missing = kind === "bug" ? missingBugDetails({ tagNames, content, platformTags: config.platformTags, askPlatform: config.askPlatform }) : [];
  const { similar, issues } = await resolveDuplicates({
    post: { title: thread.name, content },
    posts: await forumCandidates(forum, thread.id),
    issues: kind === "bug" ? await searchGitHubCandidates(thread.name, config.githubToken) : [],
    model,
  });

  const existing = kind === "idea" && assistant
    ? await checkExistingFeature(assistant, {
      title: thread.name,
      content,
      guildId: thread.guildId,
      channelId: thread.id,
      userId: thread.ownerId ?? "unknown",
      messageId: thread.id,
    })
    : undefined;
  const card = triageCard({ kind, missing, posts: similar, issues, existing });
  if (!card) return;
  await thread.send({ components: card, flags: MessageFlags.IsComponentsV2, allowedMentions: { parse: [] } });

  const extra = [
    missing.length ? tagId(config.needsInfoTag) : undefined,
    similar.length || issues.length ? tagId(config.possibleDuplicateTag) : undefined,
  ].filter((id): id is string => Boolean(id) && !thread.appliedTags.includes(id as string));
  if (extra.length) {
    await thread.setAppliedTags([...thread.appliedTags, ...extra].slice(0, 5)).catch(() => undefined);
  }
}

export async function recheckPost(thread: AnyThreadChannel, config: CommunityConfig): Promise<void> {
  const forum = thread.parent;
  if (forum?.type !== ChannelType.GuildForum || forum.name !== config.bugsForum) return;
  const botId = thread.client.user.id;
  const messages = await thread.messages.fetch({ limit: 50 }).catch(() => undefined);
  const card = [...(messages?.values() ?? [])].reverse().find((message) => message.author.id === botId && message.flags.has(MessageFlags.IsComponentsV2));
  if (!card) return;

  const starter = await thread.fetchStarterMessage().catch(() => null);
  const replies = [...(messages?.values() ?? [])].filter((message) => message.author.id === thread.ownerId && message.id !== thread.id);
  const content = [starter?.content ?? "", ...replies.map((message) => message.content)].join("\n");
  const tagNames = thread.appliedTags.map((id) => forum.availableTags.find((tag) => tag.id === id)?.name ?? "");
  const missing = missingBugDetails({ tagNames, content, platformTags: config.platformTags, askPlatform: config.askPlatform });

  const updated = updateMissingBlock(card.components.map((component) => component.toJSON()), missing);
  if (updated) await card.edit({ components: updated });

  const needsInfo = forum.availableTags.find((tag) => tag.name === config.needsInfoTag)?.id;
  if (!needsInfo || !updated) return;
  const hasTag = thread.appliedTags.includes(needsInfo);
  if (!missing.length && hasTag) await thread.setAppliedTags(thread.appliedTags.filter((id) => id !== needsInfo)).catch(() => undefined);
  if (missing.length && !hasTag) await thread.setAppliedTags([...thread.appliedTags, needsInfo].slice(0, 5)).catch(() => undefined);
}

export async function handlePostActivity(message: Message, config: CommunityConfig): Promise<void> {
  const thread = message.channel;
  if (!thread.isThread() || message.author?.id === thread.client.user.id) return;
  if (message.id !== thread.id && message.author?.id !== thread.ownerId) return;
  await recheckPost(thread, config);
}
