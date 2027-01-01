import { Rpc } from "./rpc.ts";
import type { SocketHub } from "./rpc.ts";
import { SETTLED_PAGE, line, rows, sectionOf, threadOf, time } from "./threads.ts";
import type { Thread, Verb } from "./threads.ts";

export type HttpResult = { status: number; body?: string };
export type Http = (url: string, init?: { method?: string; headers?: Record<string, string>; body?: string; timeoutMs?: number }) => Promise<HttpResult>;
export type State = "connecting" | "online" | "offline" | "expired";
export type Events = { state: (state: State, problem: string) => void; threads: (threads: Thread[], unloaded: number) => void };

const PROTOCOL = 2;
const OLDER = "orchestration.getOlderSettledThreads";
const OLDER_PAGE = 50;
const RETRY = [1000, 2000, 5000, 10000, 30000];

export class ExpiredError extends Error {}

function json(result: HttpResult): any {
  try {
    return JSON.parse(result.body ?? "");
  } catch {
    return null;
  }
}

export function uuid(): string {
  const hex = Array.from({ length: 32 }, () => Math.floor(Math.random() * 16));
  hex[12] = 4;
  hex[16] = 8 + (hex[16] % 4);
  const text = hex.map((digit) => digit.toString(16)).join("");
  return [text.slice(0, 8), text.slice(8, 12), text.slice(12, 16), text.slice(16, 20), text.slice(20)].join("-");
}

const total = (counts: unknown): number => rows(counts).reduce((sum, row) => sum + (Number.isInteger(row.count) && row.count > 0 ? row.count : 0), 0);

const form = (values: Record<string, string>): string =>
  Object.entries(values)
    .map(([key, value]) => `${encodeURIComponent(key)}=${encodeURIComponent(value)}`)
    .join("&");

export async function redeem(http: Http, origin: string, code: string): Promise<string> {
  const result = await http(`${origin}/oauth/token`, {
    method: "POST",
    timeoutMs: 15000,
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: form({
      grant_type: "urn:ietf:params:oauth:grant-type:token-exchange",
      subject_token: code,
      subject_token_type: "urn:t3:params:oauth:token-type:environment-bootstrap",
      requested_token_type: "urn:ietf:params:oauth:token-type:access_token",
      client_label: "Ardia",
      client_device_type: "desktop",
    }),
  });
  const token = json(result)?.access_token;
  if (result.status !== 200 || typeof token !== "string") throw new Error("That code was already used or has expired. Create a new one with t3 pair.");
  return token;
}

export async function accepted(http: Http, origin: string, token: string): Promise<boolean> {
  const result = await http(`${origin}/api/auth/session`, { headers: { authorization: `Bearer ${token}` }, timeoutMs: 10000 }).catch(() => null);
  return result?.status === 200 && json(result)?.authenticated === true;
}

export async function pageCode(http: Http, origin: string, token: string): Promise<string> {
  const result = await http(`${origin}/api/auth/pairing-token`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ label: "Ardia tabs" }),
  });
  const code = json(result)?.credential;
  if (typeof code !== "string" || !/^[\w-]{8,256}$/.test(code)) throw new Error("T3 Code didn't let Ardia open its pages. Pair again with a code from t3 pair.");
  return code;
}

export class Client {
  private readonly http: Http;
  private readonly hub: SocketHub;
  private readonly origin: string;
  private readonly id: string;
  private readonly token: string;
  private readonly events: Events;
  private readonly threads = new Map<string, Thread>();
  private rpc: Rpc | null = null;
  private stopped = false;
  private attempt = 0;
  private cut = 0;
  private older = 0;
  private cursor: { settledAt: string; threadId?: string } | null = null;
  private settled = SETTLED_PAGE;
  private filling: Promise<void> = Promise.resolve();
  private waiting = 0;
  private retry: ReturnType<typeof setTimeout> | null = null;

  constructor(options: { http: Http; hub: SocketHub; origin: string; id: string; token: string; events: Events }) {
    this.http = options.http;
    this.hub = options.hub;
    this.origin = options.origin;
    this.id = options.id;
    this.token = options.token;
    this.events = options.events;
    void this.connect();
  }

  stop(): void {
    this.stopped = true;
    if (this.retry !== null) clearTimeout(this.retry);
    this.rpc?.close();
    this.rpc = null;
  }

  async act(threadId: string, verb: Verb): Promise<void> {
    if (!this.rpc) throw new Error("T3 Code isn't connected, so nothing changed.");
    const reason = verb === "unsettle" || verb === "unsnooze" ? { reason: "user" } : {};
    await this.rpc.call("orchestration.dispatchCommand", { type: `thread.${verb}`, commandId: uuid(), threadId, ...reason });
  }

  showSettled(count: number): Promise<void> {
    this.settled = count;
    if (!this.rpc) return Promise.reject(new Error("T3 Code isn't connected."));
    return this.fill(true);
  }

  private fill(recount: boolean): Promise<void> {
    this.waiting++;
    const work = this.filling.then(() => this.load(recount)).finally(() => {
      this.waiting--;
      this.tell();
    });
    this.filling = work.catch(() => {});
    return work;
  }

  private async load(recount: boolean): Promise<void> {
    const rpc = this.rpc;
    if (!rpc || !this.cut) return;
    if (recount) this.older = total(((await rpc.call(OLDER, { before: { settledAt: new Date(this.cut).toISOString() }, limit: 0 })) as any)?.counts);
    while (this.rpc === rpc && this.cursor && this.held() < this.settled) {
      const got = rows(((await rpc.call(OLDER, { before: this.cursor, limit: OLDER_PAGE })) as any)?.threads);
      if (this.rpc !== rpc) return;
      for (const raw of got) if (!this.threads.has(raw.id)) this.keep(raw);
      const last = got.at(-1);
      this.cursor = got.length === OLDER_PAGE && typeof last?.settledAt === "string" ? { settledAt: last.settledAt, threadId: last.id } : null;
    }
  }

  private held(): number {
    const now = Date.now();
    return [...this.threads.values()].filter((thread) => sectionOf(thread, now) === "settled").length;
  }

  private tell(): void {
    if (this.waiting || this.stopped) return;
    const threads = [...this.threads.values()];
    const loaded = threads.filter((thread) => thread.settled && thread.settledAt < this.cut).length;
    this.events.threads(threads, this.cursor ? Math.max(0, this.older - loaded) : 0);
  }

  private async connect(): Promise<void> {
    this.events.state("connecting", "");
    let rpc: Rpc | null = null;
    try {
      const found = json(await this.http(`${this.origin}/.well-known/t3/environment`, { timeoutMs: 5000 }));
      if (!found) throw new Error(`T3 Code isn't answering at ${this.origin.replace(/^https?:\/\//, "")}. Open it there and Ardia reconnects.`);
      if (found.environmentId !== this.id) throw new ExpiredError("A different T3 Code answers at this address now. Connect it again.");
      if (found.orchestrationProtocolVersion !== PROTOCOL) throw new ExpiredError("Update T3 Code and this plugin so they match.");
      const headers = { authorization: `Bearer ${this.token}` };
      const session = json(await this.http(`${this.origin}/api/auth/session`, { headers, timeoutMs: 10000 }));
      if (session?.authenticated === false) throw new ExpiredError("Access to this machine ended. Connect it again.");
      if (this.stopped) return;
      const opening = new Rpc(this.hub, (why) => this.dropped(opening, why));
      rpc = opening;
      this.rpc = opening;
      await opening.open(`${this.origin.replace(/^http/, "ws")}/ws?orchestrationProtocol=${PROTOCOL}&frameParts=1`, headers);
      if (this.stopped) return opening.close();
      const can = found.capabilities ?? {};
      const payload = { requestCompletionMarker: true, ...(can.shellThreadFamilies === true ? { omitIdleSubagents: true } : {}), ...(can.shellOlderSettled === true ? { omitOlderSettled: true } : {}) };
      opening.stream("orchestration.subscribeShell", payload, (value) => this.take(value), (error) => {
        opening.close();
        this.dropped(opening, error?.message ?? "the thread list ended");
      });
    } catch (error) {
      const why = error instanceof Error ? error.message : String(error);
      rpc?.close();
      this.rpc = null;
      if (this.stopped) return;
      if (error instanceof ExpiredError) this.events.state("expired", why);
      else this.again(why);
    }
  }

  private dropped(rpc: Rpc, why: string): void {
    if (this.rpc !== rpc) return;
    this.rpc = null;
    this.again(why);
  }

  private again(why: string): void {
    if (this.stopped) return;
    this.events.state("offline", line(why, 200));
    if (this.retry !== null) clearTimeout(this.retry);
    this.retry = setTimeout(() => void this.connect(), RETRY[Math.min(this.attempt++, RETRY.length - 1)]);
  }

  private take(value: any): void {
    if (value?.kind === "snapshot" && !Array.isArray(value.resolvedRepositoryIdentityRoots)) {
      this.threads.clear();
      for (const raw of rows(value.snapshot?.threads)) this.keep(raw);
      const older = value.snapshot?.olderSettled;
      this.cut = time(older?.before);
      this.older = total(older?.counts);
      this.cursor = this.cut && this.older ? { settledAt: older.before } : null;
      this.attempt = 0;
      this.events.state("online", "");
      return void this.fill(false).catch(() => {});
    } else if (value?.kind === "thread.updated") {
      if (value.location === "archive") this.threads.delete(value.thread?.id);
      else this.keep(value.thread);
    } else if (value?.kind === "thread.removed" && value.location !== "archive") this.threads.delete(value.threadId);
    else return;
    this.tell();
  }

  private keep(raw: any): void {
    const thread = threadOf(raw);
    if (thread) this.threads.set(thread.id, thread);
    else if (raw?.id) this.threads.delete(raw.id);
  }
}
