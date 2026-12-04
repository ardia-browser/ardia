import { ChannelType, type AnyThreadChannel, type Message } from "discord.js";
import type { SupportAssistant } from "../assistant.js";
import { splitDiscordMessage } from "../discord.js";
import { createDiscordSearchTools } from "../discordSearch.js";
import type { CommunityConfig } from "./config.js";
import { extractReportOffer } from "./report.js";

const NO_CLEAR_ANSWER = "I couldn't find a clear answer";
const FOOTER = "-# 🤖 Automatic answer. Not quite it? Reply here and someone from the community will help.";

export function forumQuestion(title: string, content: string): string {
  return `${title}\n\n${content}`.trim();
}

export function autoAnswerText(answer: string): string | undefined {
  const text = extractReportOffer(answer).text.trim();
  if (!text || text.startsWith(NO_CLEAR_ANSWER)) return undefined;
  return `${text}\n\n${FOOTER}`;
}

export async function answerQuestion(assistant: SupportAssistant, starter: Message, title: string): Promise<string | undefined> {
  const search = createDiscordSearchTools(starter);
  const result = await assistant.answer({
    guildId: starter.guildId ?? undefined,
    channelId: starter.channelId,
    channelType: "forum_question",
    userId: starter.author.id,
    messageId: starter.id,
    question: forumQuestion(title, starter.content),
    tools: search.tools,
    canSearchGitHub: async () => true,
    canUseDiscordContext: search.canShare,
  });
  if (!await search.canShare()) return undefined;
  return autoAnswerText(result.text);
}

async function starterMessage(thread: AnyThreadChannel): Promise<Message | undefined> {
  for (let attempt = 0; attempt < 3; attempt++) {
    const starter = await thread.fetchStarterMessage().catch(() => null);
    if (starter) return starter;
    await new Promise((resolve) => setTimeout(resolve, 1_000));
  }
  return undefined;
}

export async function handleNewQuestion(thread: AnyThreadChannel, config: CommunityConfig, assistant?: SupportAssistant): Promise<void> {
  const forum = thread.parent;
  if (!assistant || forum?.type !== ChannelType.GuildForum || forum.name !== config.questionsForum) return;
  const starter = await starterMessage(thread);
  if (!starter) return;
  const text = await answerQuestion(assistant, starter, thread.name).catch((error) => {
    console.error("Automatic answer failed", error instanceof Error ? error.name : "UnknownError");
    return undefined;
  });
  if (!text) return;
  for (const chunk of splitDiscordMessage(text)) {
    await thread.send({ content: chunk, allowedMentions: { parse: [] } });
  }
}
