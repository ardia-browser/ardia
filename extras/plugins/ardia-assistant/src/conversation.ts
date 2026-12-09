export type Message = { role: "user" | "assistant"; text: string; error?: boolean };

export function appendAssistant(messages: Message[], text: string, error = false): Message[] {
  const last = messages[messages.length - 1];
  if (last && last.role === "assistant" && !last.error) {
    return [...messages.slice(0, -1), { ...last, text: last.text + text }];
  }
  return [...messages, { role: "assistant", text, error }];
}

export function setAssistantText(messages: Message[], text: string, error = false): Message[] {
  const last = messages[messages.length - 1];
  if (!last || last.role !== "assistant") return messages;
  if (last.text === text && (last.error === true) === error) return messages;
  return [...messages.slice(0, -1), { ...last, text, error }];
}

export function withoutPendingReply(messages: Message[]): Message[] {
  const last = messages[messages.length - 1];
  const pending = !!last && last.role === "assistant" && !last.error && last.text === "";
  return pending ? messages.slice(0, -1) : messages;
}

export function turnsOf(messages: Message[]): { role: "user" | "assistant"; text: string }[] {
  const turns: { role: "user" | "assistant"; text: string }[] = [];
  for (const message of messages) {
    if (message.error) continue;
    const trimmed = message.text.trim();
    if (!trimmed) continue;
    turns.push({ role: message.role, text: trimmed });
  }
  return turns;
}
