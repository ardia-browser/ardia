import { DONE } from "./sse.ts";

export type ProviderId = "anthropic" | "openai" | "local";
export type Provider = {
  id: ProviderId;
  label: string;
  needsKey: boolean;
  defaultEndpoint: string;
  defaultModel: string;
  keyHint: string;
};

export const PROVIDERS: Provider[] = [
  {
    id: "anthropic",
    label: "Anthropic",
    needsKey: true,
    defaultEndpoint: "https://api.anthropic.com/v1/messages",
    defaultModel: "claude-sonnet-4-5",
    keyHint: "sk-ant-…",
  },
  {
    id: "openai",
    label: "OpenAI",
    needsKey: true,
    defaultEndpoint: "https://api.openai.com/v1/responses",
    defaultModel: "gpt-6-luna",
    keyHint: "sk-…",
  },
  {
    id: "local",
    label: "Local",
    needsKey: false,
    defaultEndpoint: "http://127.0.0.1:11434/v1/chat/completions",
    defaultModel: "llama3.2",
    keyHint: "optional",
  },
];

export type Settings = {
  provider: ProviderId;
  endpoint: string;
  model: string;
};

export type Turn = { role: "user" | "assistant"; text: string };

export type Built = {
  url: string;
  headers: Record<string, string>;
  body: string;
};

export const SYSTEM =
  "You are the assistant inside the Ardia browser. Answer in the language the user writes in. " +
  "Keep answers short and practical. Use Markdown when it helps. " +
  "When the user is on a page, answer about that page and say plainly when you cannot see it.";

export const MAX_TOKENS = 4096;

export function providerOf(id: string): Provider {
  for (const provider of PROVIDERS) {
    if (provider.id === id) return provider;
  }
  return PROVIDERS[0];
}

export function effectiveEndpoint(provider: Provider, endpoint: string): string {
  return endpoint.trim() || provider.defaultEndpoint;
}

export function endpointProblem(provider: Provider, endpoint: string, key: string): string | null {
  const target = effectiveEndpoint(provider, endpoint);
  const parts = partsOf(target);
  if (!parts) return "That address isn't a valid URL.";
  if (parts.scheme !== "https" && parts.scheme !== "http") {
    return "The address has to use http or https.";
  }
  if (!parts.host) return "That address isn't a valid URL.";
  if (parts.scheme === "http" && key && !isLoopback(parts.host)) {
    return "An API key needs an https address.";
  }
  return null;
}

function partsOf(endpoint: string): { scheme: string; host: string } | null {
  const match = /^([a-z][a-z0-9+.-]*):\/\/([^/?#]*)/i.exec(endpoint.trim());
  if (!match) return null;
  return { scheme: match[1].toLowerCase(), host: match[2].toLowerCase() };
}

function hostOnly(host: string): string {
  if (host.startsWith("[")) {
    const end = host.indexOf("]");
    return end < 0 ? host : host.slice(0, end + 1);
  }
  const colon = host.lastIndexOf(":");
  return colon < 0 ? host : host.slice(0, colon);
}

function isLoopback(host: string): boolean {
  const name = hostOnly(host);
  if (name === "localhost" || name === "[::1]" || name === "::1") return true;
  if (name === "0.0.0.0" || name === "[::]") return true;
  return /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(name);
}

export function settingsFor(id: string, saved: Settings | null): Settings {
  const provider = providerOf(id);
  const fallback: Settings = {
    provider: provider.id,
    endpoint: provider.defaultEndpoint,
    model: provider.defaultModel,
  };
  if (!saved || saved.provider !== provider.id) return fallback;
  return {
    provider: provider.id,
    endpoint: saved.endpoint ? saved.endpoint : fallback.endpoint,
    model: saved.model ? saved.model : fallback.model,
  };
}

export function contextBlock(page: { url: string; title: string; text: string }): string {
  const lines: string[] = [];
  if (page.title) lines.push(`Title: ${page.title}`);
  if (page.url) lines.push(`Address: ${page.url}`);
  if (page.text) lines.push(`Page text:\n${page.text}`);
  if (lines.length === 0) return "";
  return `The user is looking at this page in Ardia.\n${lines.join("\n")}`;
}

export function build(
  provider: Provider,
  endpoint: string,
  model: string,
  key: string,
  turns: Turn[],
  context: string,
): Built {
  const system = context ? `${SYSTEM}\n\n${context}` : SYSTEM;
  const headers: Record<string, string> = {
    "content-type": "application/json",
    accept: "text/event-stream",
  };
  const url = effectiveEndpoint(provider, endpoint);
  if (provider.id === "anthropic") {
    headers["x-api-key"] = key;
    headers["anthropic-version"] = "2023-06-01";
    return {
      url,
      headers,
      body: JSON.stringify({
        model,
        max_tokens: MAX_TOKENS,
        stream: true,
        system,
        messages: turns.map((turn) => ({ role: turn.role, content: turn.text })),
      }),
    };
  }
  if (key) headers.authorization = `Bearer ${key}`;
  if (provider.id === "openai") {
    return {
      url,
      headers,
      body: JSON.stringify({
        model,
        instructions: system,
        input: turns.map((turn) => ({ role: turn.role, content: turn.text })),
        store: false,
        stream: true,
      }),
    };
  }
  return {
    url,
    headers,
    body: JSON.stringify({
      model,
      messages: [
        { role: "system", content: system },
        ...turns.map((turn) => ({ role: turn.role, content: turn.text })),
      ],
      stream: true,
    }),
  };
}

export type StreamEvent =
  | { kind: "text"; text: string }
  | { kind: "error"; text: string }
  | { kind: "done" };

export function parseEvent(provider: Provider, payload: string): StreamEvent | null {
  const trimmed = payload.trim();
  if (trimmed === DONE) return { kind: "done" };
  if (!trimmed) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return null;
  }
  const event = object(parsed);
  if (provider.id === "anthropic") {
    const type = text(event.type);
    if (type === "content_block_delta") {
      const delta = text(object(event.delta).text);
      return delta ? { kind: "text", text: delta } : null;
    }
    if (type === "message_stop") return { kind: "done" };
    if (type === "error") {
      const message = text(object(event.error).message);
      return { kind: "error", text: message || "Anthropic reported an error." };
    }
    return null;
  }
  if (provider.id === "openai") {
    const type = text(event.type);
    if (type === "response.output_text.delta") {
      const delta = text(event.delta);
      return delta ? { kind: "text", text: delta } : null;
    }
    if (type === "response.completed" || type === "response.incomplete") {
      return { kind: "done" };
    }
    if (type === "response.failed" || type === "error") {
      const message =
        text(object(object(event.response).error).message) || text(event.message);
      return { kind: "error", text: message || "OpenAI reported an error." };
    }
    return null;
  }
  const failure = object(event.error);
  if (Object.keys(failure).length > 0) {
    const message = text(failure.message);
    return { kind: "error", text: message || "The model reported an error." };
  }
  if (typeof event.error === "string" && event.error) {
    return { kind: "error", text: event.error };
  }
  const choices = Array.isArray(event.choices) ? event.choices : [];
  const first = object(choices[0]);
  const delta = text(object(first.delta).content);
  if (delta) return { kind: "text", text: delta };
  if (text(first.finish_reason)) return { kind: "done" };
  return null;
}

export function modelsUrl(endpoint: string): string {
  const trimmed = endpoint.trim().replace(/\/+$/, "");
  for (const suffix of ["/chat/completions", "/completions", "/responses", "/messages"]) {
    if (trimmed.endsWith(suffix)) {
      return `${trimmed.slice(0, trimmed.length - suffix.length)}/models`;
    }
  }
  const cut = trimmed.lastIndexOf("/");
  if (cut < 0) return `${trimmed}/models`;
  return `${trimmed.slice(0, cut)}/models`;
}

export function failureOf(status: number, body: string): string {
  const trimmed = body.trim();
  if (!trimmed) return `The request failed with status ${status}.`;
  try {
    const parsed = JSON.parse(trimmed);
    const event = object(parsed);
    const message =
      text(object(event.error).message) ||
      (typeof event.error === "string" ? event.error : "") ||
      text(event.message) ||
      text(event.detail);
    if (message) return message;
  } catch {
    return trimmed.slice(0, 400);
  }
  return trimmed.slice(0, 400);
}

export function modelNames(reply: string): string[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(reply);
  } catch {
    return [];
  }
  const data = object(parsed).data;
  if (!Array.isArray(data)) return [];
  const names: string[] = [];
  for (const item of data) {
    const id = text(object(item).id);
    if (id && !names.includes(id)) names.push(id);
  }
  names.sort();
  return names;
}

function object(value: unknown): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return {};
  return value as Record<string, unknown>;
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}
