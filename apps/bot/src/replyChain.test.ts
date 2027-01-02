import assert from "node:assert/strict";
import test from "node:test";
import { ChannelType, Events, type Message } from "discord.js";
import type { SupportAssistant, SupportRequestContext } from "./assistant.js";
import { loadConfig } from "./config.js";
import { createDiscordBot } from "./discord.js";

const sam = { id: "2", displayName: "Sam" };
const reference = (messageId: string) => ({ messageId, channelId: "9" });
const gone = async () => { throw new Error("Unknown Message"); };

async function ask(message: object): Promise<SupportRequestContext> {
  const { promise, resolve, reject } = Promise.withResolvers<SupportRequestContext>();
  const answer = async (request: SupportRequestContext) => {
    resolve(request);
    return { text: "Yes." };
  };
  const client = createDiscordBot(loadConfig({}), { answer } as unknown as SupportAssistant);
  Object.assign(client, { user: { id: "1" } });
  client.emit(Events.MessageCreate, {
    id: "12",
    content: "<@1> is this possible?",
    author: { id: "3", bot: false },
    channelId: "9",
    channel: { type: ChannelType.DM, isThread: () => false },
    mentions: { has: () => true },
    reference: reference("11"),
    reply: async ({ content }: { content: string }) => reject(new Error(content)),
    ...message,
  } as unknown as Message<true>);
  return promise;
}

test("a deleted message further up keeps the message being replied to", async () => {
  const parent = { content: "Can I split the view?", author: sam, reference: reference("10"), fetchReference: gone };
  const { history } = await ask({ fetchReference: async () => parent });
  assert.deepEqual(history, [{ role: "user", content: "Sam: Can I split the view?" }]);
});

test("a tag without a question asks the message being replied to when an older one is deleted", async () => {
  const parent = { content: "Can I split the view?", author: sam, reference: reference("10"), fetchReference: gone };
  const { question, history } = await ask({ content: "<@1>", fetchReference: async () => parent });
  assert.equal(question, "Can I split the view?");
  assert.deepEqual(history, []);
});

test("a reply to a deleted message in a thread keeps the thread's messages", async () => {
  const messages = { fetch: async () => new Map([["8", { content: "Split view is in the menu.", author: sam }]]) };
  const { history } = await ask({
    channel: { type: ChannelType.PublicThread, isThread: () => true, messages },
    fetchReference: gone,
  });
  assert.deepEqual(history, [{ role: "user", content: "Sam: Split view is in the menu." }]);
});
