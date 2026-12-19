import type { ViewContext } from "ardia/ui";
import { LiquidGlass, Markdown, TextInput } from "ardia/widgets";
import { active, activeChanged, updated } from "ardia/tabs";
import { call } from "ardia/browser";
import { get as storageGet, set as storageSet } from "ardia/storage";
import { get as secretGet, set as secretSet } from "ardia/secrets";
import { fired } from "ardia/shortcuts";
import { fetch, chunk, end, close } from "ardia/net";

import { setAssistantText, turnsOf, withoutPendingReply, type Message } from "./conversation.ts";
import { listModels } from "./models.ts";
import { hostOf, textOf, type Page } from "./page.ts";
import {
  build,
  contextBlock,
  endpointProblem,
  providerOf,
  settingsFor,
  PROVIDERS,
  type Settings,
} from "./providers.ts";
import { chunk as chunkInto, end as endInto, start, type Pending } from "./stream.ts";

const SETTINGS_KEY = "settings";
const PAGE_KEY = "page-text";
const KEY_NAME = "api-key";
const PAGE_LIMIT = 8000;
const SNAPSHOT_BYTES = 32768;
const TIMEOUT_MS = 300000;

const EXAMPLES = [
  "Summarize this page in three bullets",
  "What is this page about?",
  "What should I do on this page?",
];

type TabInfo = {
  id: string;
  url: string;
  title: string;
  loading: boolean;
  private: boolean;
} | null;

function messageOf(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

function readSettings(value: unknown): Settings | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (typeof record.provider !== "string") return null;
  return {
    provider: record.provider as Settings["provider"],
    endpoint: typeof record.endpoint === "string" ? record.endpoint : "",
    model: typeof record.model === "string" ? record.model : "",
  };
}

function Bubble(props: { message: Message }) {
  const message = props.message;
  if (message.role === "user") {
    return (
      <div class="flex flex-row justify-end w-full">
        <div class="relative max-w-[85%] rounded-xl overflow-hidden">
          <LiquidGlass radius={14} />
          <div class="relative px-3 py-2 text-sm text-foreground whitespace-normal">{message.text}</div>
        </div>
      </div>
    );
  }
  if (message.error) {
    return <div class="w-full text-sm text-danger whitespace-normal">{message.text}</div>;
  }
  if (!message.text) {
    return <div class="w-full text-sm text-muted">Thinking…</div>;
  }
  return (
    <div class="w-full">
      <Markdown source={message.text} />
    </div>
  );
}

function Thread(props: { messages: Message[]; onAsk: (text: string) => void }) {
  if (props.messages.length === 0) {
    return (
      <div class="flex flex-col flex-1 min-h-0 items-center justify-center gap-3 px-5 py-6">
        <div class="text-sm text-foreground text-center">Ask about the page you are on.</div>
        <div class="text-xs text-muted text-center whitespace-normal">
          The assistant sees the tab's title and address. Turn on Page to share the page's text too.
        </div>
        <div class="flex flex-col gap-2 w-full">
          {EXAMPLES.map((example) => (
            <div
              key={example}
              class="px-3 py-2 rounded-lg text-xs text-foreground bg-surface border border-border cursor-pointer whitespace-normal"
              onClick={() => props.onAsk(example)}
            >
              {example}
            </div>
          ))}
        </div>
      </div>
    );
  }
  return (
    <div class="flex flex-col flex-1 min-h-0 gap-3 px-3 py-3 overflow-y-scroll">
      {props.messages.map((message, index) => (
        <Bubble key={index} message={message} />
      ))}
    </div>
  );
}

function Field(props: {
  label: string;
  value: string;
  placeholder: string;
  onChange: (value: string) => void;
}) {
  return (
    <div class="flex flex-col gap-1">
      <div class="text-xs text-muted">{props.label}</div>
      <TextInput
        value={props.value}
        placeholder={props.placeholder}
        onChange={(value: string) => props.onChange(value)}
      />
    </div>
  );
}

function SettingsSheet(props: {
  settings: Settings;
  endpoint: string;
  model: string;
  keyDraft: string;
  hasKey: boolean;
  models: string[];
  notice: string;
  onProvider: (id: string) => void;
  onEndpoint: (value: string) => void;
  onModel: (value: string) => void;
  onKey: (value: string) => void;
  onLoadModels: () => void;
  onSave: () => void;
  onClose: () => void;
}) {
  const settings = props.settings;
  const provider = providerOf(settings.provider);
  return (
    <div class="flex flex-col flex-1 min-h-0 gap-3 px-3 py-3 overflow-y-scroll">
      <div class="flex flex-col gap-1">
        <div class="text-xs text-muted">Provider</div>
        <div class="flex flex-row gap-2">
          {PROVIDERS.map((choice) => (
            <div
              key={choice.id}
              class={
                "px-2 py-1 rounded-md text-xs cursor-pointer border whitespace-normal " +
                (choice.id === settings.provider
                  ? "bg-accent text-accent-foreground border-accent"
                  : "bg-surface text-muted border-border")
              }
              onClick={() => props.onProvider(choice.id)}
            >
              {choice.label}
            </div>
          ))}
        </div>
      </div>
      <Field
        label="Address"
        value={props.endpoint}
        placeholder={provider.defaultEndpoint}
        onChange={props.onEndpoint}
      />
      <Field
        label="Model"
        value={props.model}
        placeholder={provider.defaultModel}
        onChange={props.onModel}
      />
      <div class="flex flex-col gap-1">
        <div class="text-xs text-muted">API key</div>
        <TextInput
          value={props.keyDraft}
          placeholder={provider.keyHint}
          onChange={(value: string) => props.onKey(value)}
        />
        <div class="text-xs text-muted whitespace-normal">
          {props.hasKey ? "A key is saved in your Keychain. " : ""}
          Leave this empty to keep the saved one. The field is not masked.
        </div>
      </div>
      <div class="flex flex-row items-center gap-2">
        <div
          class="px-2 py-1 rounded-md text-xs text-foreground bg-surface-hover border border-border cursor-pointer shrink-0"
          onClick={props.onLoadModels}
        >
          Find models
        </div>
        {props.notice ? <div class="text-xs text-muted truncate">{props.notice}</div> : null}
      </div>
      {props.models.length > 0 ? (
        <div class="flex flex-col gap-1 max-h-40 overflow-y-scroll">
          {props.models.map((name) => (
            <div
              key={name}
              class="px-2 py-1 rounded-md text-xs text-foreground bg-surface border border-border cursor-pointer truncate"
              onClick={() => props.onModel(name)}
            >
              {name}
            </div>
          ))}
        </div>
      ) : null}
      <div class="flex flex-row items-center gap-2">
        <div
          class="px-3 py-1 rounded-md text-xs text-accent-foreground bg-accent cursor-pointer shrink-0"
          onClick={props.onSave}
        >
          Save
        </div>
        <div
          class="px-3 py-1 rounded-md text-xs text-foreground bg-surface-hover border border-border cursor-pointer shrink-0"
          onClick={props.onClose}
        >
          Close
        </div>
      </div>
    </div>
  );
}

export default function AssistantPanel(_props: {}, cx: ViewContext<{}>) {
  const [tab, setTab] = cx.useState<TabInfo>(() => active());
  const [messages, setMessages] = cx.useState<Message[]>([]);
  const [draft, setDraft] = cx.useState<string>("");
  const [busy, setBusy] = cx.useState<boolean>(false);
  const [settings, setSettings] = cx.useState<Settings>(() => settingsFor("anthropic", null));
  const [pageText, setPageText] = cx.useState<boolean>(false);
  const [editing, setEditing] = cx.useState<boolean>(false);
  const [endpoint, setEndpoint] = cx.useState<string>("");
  const [model, setModel] = cx.useState<string>("");
  const [keyDraft, setKeyDraft] = cx.useState<string>("");
  const [hasKey, setHasKey] = cx.useState<boolean>(false);
  const [models, setModels] = cx.useState<string[]>([]);
  const [notice, setNotice] = cx.useState<string>("");
  const pending = cx.useRef<Pending | null>(null);
  const wired = cx.useRef<boolean>(false);
  const loaded = cx.useRef<boolean>(false);
  const touched = cx.useRef<boolean>(false);

  const settle = (run: Pending, kind: "chunk" | "end", data: string, error: string | null) => {
    if (kind === "chunk") {
      chunkInto(run, data);
      setMessages((all) => setAssistantText(all, run.text));
      return;
    }
    const outcome = endInto(run, error);
    setMessages((all) => setAssistantText(all, outcome.text, outcome.error));
    pending.current = null;
    setBusy(false);
  };

  function stop() {
    const run = pending.current;
    if (!run) return;
    run.stopped = true;
    if (run.id !== null) {
      try {
        close(run.id);
      } catch {
        pending.current = null;
        setBusy(false);
        return;
      }
    }
    pending.current = null;
    setBusy(false);
    setMessages((all) => withoutPendingReply(all));
  }

  function newChat() {
    stop();
    setDraft("");
    setMessages([]);
  }

  if (!loaded.current) {
    loaded.current = true;
    void (async () => {
      const stored = readSettings(await storageGet(SETTINGS_KEY));
      const withPage = await storageGet(PAGE_KEY);
      const saved = (await secretGet(KEY_NAME)) ?? "";
      setPageText(withPage === true);
      setHasKey(saved.length > 0);
      if (touched.current) return;
      const next = settingsFor(stored ? stored.provider : "anthropic", stored);
      setSettings(next);
      setEndpoint(next.endpoint);
      setModel(next.model);
    })();
  }

  if (!wired.current) {
    wired.current = true;
    activeChanged.on((next: TabInfo) => setTab(next));
    updated.on((next: TabInfo) =>
      setTab((current) => (current && next && current.id === next.id ? next : current)),
    );
    chunk.on((event: { id: number; data: string }) => {
      const run = pending.current;
      if (!run || run.id === null || event.id !== run.id) return;
      settle(run, "chunk", event.data, null);
    });
    end.on((event: { id: number; error: string | null }) => {
      const run = pending.current;
      if (!run || run.id === null || event.id !== run.id) return;
      settle(run, "end", "", event.error);
    });
    fired.on((event: { command: string }) => {
      if (event.command === "ardia-assistant.new") {
        newChat();
      } else if (event.command === "ardia-assistant.stop") {
        stop();
      }
    });
  }

  const send = async (text: string) => {
    const prompt = text.trim();
    if (!prompt || busy || pending.current !== null) return;
    const provider = providerOf(settings.provider);
    const run = start(provider);
    pending.current = run;
    setDraft("");
    setBusy(true);
    const key = (await secretGet(KEY_NAME)) ?? "";
    if (run.stopped) return;
    if (provider.needsKey && !key) {
      pending.current = null;
      setBusy(false);
      setEditing(true);
      setNotice("Add your API key first.");
      setMessages((all) => [
        ...all,
        {
          role: "assistant",
          text: "Add your API key in the settings below, then ask again.",
          error: true,
        },
      ]);
      return;
    }
    const blocked = endpointProblem(provider, settings.endpoint, key);
    if (blocked) {
      pending.current = null;
      setBusy(false);
      setEditing(true);
      setNotice(blocked);
      setMessages((all) => [...all, { role: "assistant", text: blocked, error: true }]);
      return;
    }
    setMessages((all) => [...all, { role: "user", text: prompt }, { role: "assistant", text: "" }]);
    const turns = [...turnsOf(messages), { role: "user" as const, text: prompt }];
    const page: Page = { url: tab ? tab.url : "", title: tab ? tab.title : "", text: "" };
    if (pageText && tab && !tab.private && tab.url) {
      try {
        const snapshot = await call("tabs.snapshot", {
          tab: tab.id,
          maxRefs: 400,
          maxTextBytes: SNAPSHOT_BYTES,
        });
        page.text = textOf(snapshot, PAGE_LIMIT);
      } catch {
        page.text = "";
      }
    }
    if (run.stopped) return;
    const request = build(provider, settings.endpoint, settings.model, key, turns, contextBlock(page));
    let reply: { id?: number; status: number };
    try {
      reply = await fetch(request.url, {
        method: "POST",
        headers: request.headers,
        body: request.body,
        stream: true,
        timeoutMs: TIMEOUT_MS,
      });
    } catch (error) {
      if (pending.current !== run) return;
      pending.current = null;
      setBusy(false);
      setMessages((all) => setAssistantText(all, messageOf(error), true));
      return;
    }
    if (run.stopped) {
      if (reply.id !== undefined) close(reply.id);
      return;
    }
    run.id = reply.id ?? null;
    run.status = reply.status;
    run.refused = reply.status < 200 || reply.status >= 300;
  };

  const chooseProvider = (id: string) => {
    const next = settingsFor(id, null);
    touched.current = true;
    setSettings(next);
    setEndpoint(next.endpoint);
    setModel(next.model);
    setModels([]);
    setNotice("");
  };

  const editEndpoint = (value: string) => {
    touched.current = true;
    setEndpoint(value);
  };

  const editModel = (value: string) => {
    touched.current = true;
    setModel(value);
  };

  const togglePage = () => {
    const next = !pageText;
    setPageText(next);
    void storageSet(PAGE_KEY, next);
  };

  const save = async () => {
    const provider = providerOf(settings.provider);
    const next: Settings = {
      provider: provider.id,
      endpoint: endpoint.trim() || provider.defaultEndpoint,
      model: model.trim() || provider.defaultModel,
    };
    if (keyDraft.trim()) {
      await secretSet(KEY_NAME, keyDraft.trim());
      setKeyDraft("");
      setHasKey(true);
    }
    await storageSet(SETTINGS_KEY, next);
    setSettings(next);
    setEditing(false);
    setNotice("");
  };

  const findModels = async () => {
    const provider = providerOf(settings.provider);
    const key = (await secretGet(KEY_NAME)) ?? "";
    setNotice("Looking for models…");
    try {
      const found = await listModels(provider, endpoint.trim() || provider.defaultEndpoint, key);
      setModels(found);
      setNotice(found.length ? `${found.length} models` : "No models found");
    } catch (error) {
      setModels([]);
      setNotice(messageOf(error));
    }
  };

  const provider = providerOf(settings.provider);
  const host = tab ? hostOf(tab.url) : "No tab";

  return (
    <div class="flex flex-col size-full bg-background text-foreground">
      <div class="flex flex-row items-center gap-2 px-3 py-2 shrink-0 border-b border-border">
        <div
          class={
            "size-2 rounded-full shrink-0 " +
            (tab ? (tab.loading ? "bg-warning" : "bg-success") : "bg-muted")
          }
        />
        <div class="text-xs text-muted truncate min-w-0 flex-1">{host}</div>
        <div
          class="px-2 py-1 rounded-md text-xs text-foreground bg-surface-hover border border-border cursor-pointer shrink-0"
          onClick={() => newChat()}
        >
          New
        </div>
        <div
          class="px-2 py-1 rounded-md text-xs text-foreground bg-surface-hover border border-border cursor-pointer shrink-0"
          onClick={() => {
            setEndpoint(settings.endpoint);
            setModel(settings.model);
            setNotice("");
            setEditing(true);
          }}
        >
          Settings
        </div>
      </div>
      <div class="flex flex-row items-center gap-2 px-3 py-1 shrink-0 border-b border-border">
        <div
          class={
            "px-2 py-1 rounded-full text-xs cursor-pointer shrink-0 border " +
            (pageText
              ? "bg-accent text-accent-foreground border-accent"
              : "bg-surface text-muted border-border")
          }
          onClick={togglePage}
        >
          Page
        </div>
        <div class="text-xs text-muted truncate min-w-0 flex-1">{settings.model}</div>
        <div class="text-xs text-muted truncate shrink-0">{provider.label}</div>
      </div>
      {editing ? (
        <SettingsSheet
          settings={settings}
          endpoint={endpoint}
          model={model}
          keyDraft={keyDraft}
          hasKey={hasKey}
          models={models}
          notice={notice}
          onProvider={chooseProvider}
          onEndpoint={editEndpoint}
          onModel={editModel}
          onKey={setKeyDraft}
          onLoadModels={() => void findModels()}
          onSave={() => void save()}
          onClose={() => setEditing(false)}
        />
      ) : (
        <>
          <Thread messages={messages} onAsk={(text: string) => void send(text)} />
          <div class="relative shrink-0 m-3 rounded-2xl overflow-hidden">
            <LiquidGlass radius={18} />
            <div class="relative flex flex-row items-center gap-2 p-2">
              <div class="flex-1 min-w-0">
                <TextInput
                  placeholder={busy ? "The assistant is answering…" : "Ask about this tab…"}
                  value={draft}
                  onChange={(value: string) => setDraft(value)}
                  onSubmit={(value: string) => {
                    void send(value);
                  }}
                />
              </div>
              {busy ? (
                <div
                  class="px-3 py-1 rounded-full bg-surface-hover text-xs text-foreground cursor-pointer shrink-0"
                  onClick={() => stop()}
                >
                  Stop
                </div>
              ) : null}
            </div>
          </div>
        </>
      )}
    </div>
  );
}
