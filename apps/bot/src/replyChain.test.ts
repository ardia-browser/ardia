import assert from "node:assert/strict";
import test from "node:test";
import { ChannelType, Events, type Message } from "discord.js";
import type { SupportAssistant, SupportRequestContext } from "./assistant.js";
import { loadConfig } from "./config.js";
import { createDiscordBot } from "./discord.js";

test("a deleted message further up keeps the message being replied to", async () => {
  let asked: (context: SupportRequestContext) => void = () => {};
  const context = new Promise<SupportRequestContext>((resolve) => { asked = resolve; });
  const answer = async (request: SupportRequestContext) => {
    asked(request);
    return { text: "Yes." };
  };
  const client = createDiscordBot(loadConfig({}), { answer } as unknown as SupportAssistant);
  Object.assign(client, { user: { id: "1" } });
  const reference = (messageId: string) => ({ messageId, channelId: "9" });
  const parent = {
    content: "Can I split the view?",
    author: { id: "2", displayName: "Sam" },
    reference: reference("10"),
    fetchReference: async () => { throw new Error("Unknown Message"); },
  };
  const message = {
    id: "12",
    content: "<@1> is this possible?",
    author: { id: "3", bot: false },
    channelId: "9",
    channel: { type: ChannelType.DM, isThread: () => false },
    mentions: { has: () => true },
    reference: reference("11"),
    fetchReference: async () => parent,
    reply: async () => {},
  };
  client.emit(Events.MessageCreate, message as unknown as Message<true>);
  assert.deepEqual((await context).history, [{ role: "user", content: "Sam: Can I split the view?" }]);
});
