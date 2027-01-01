export type SocketPort = {
  open: (url: string, headers: Record<string, string>) => Promise<number>;
  send: (id: number, text: string) => Promise<unknown>;
  close: (id: number) => void;
  onMessage: (listener: (event: { id: number; data: string }) => void) => void;
  onClosed: (listener: (event: { id: number; code?: number; reason?: string; error?: string }) => void) => void;
};

type Handler = { message: (data: string) => void; closed: (why: string) => void };
type Call = { value: (values: unknown[]) => void; exit: (error: Error | null, value: unknown) => void; timer: unknown };

const PART = "\u001e";
const MAX_FRAME = 64 * 1024 * 1024;
const CALL_TIMEOUT = 30000;
export const PING_EVERY = 10000;
export const SILENT_AFTER = 30000;

export class SocketHub {
  readonly port: SocketPort;
  private readonly handlers = new Map<number, Handler>();
  private readonly early = new Map<number, string>();

  constructor(port: SocketPort) {
    this.port = port;
    port.onMessage((event) => this.handlers.get(event.id)?.message(event.data));
    port.onClosed((event) => {
      const why = event.error || event.reason || "the connection closed";
      const handler = this.handlers.get(event.id);
      this.handlers.delete(event.id);
      if (handler) handler.closed(why);
      else {
        if (this.early.size > 32) this.early.clear();
        this.early.set(event.id, why);
      }
    });
  }

  attach(id: number, handler: Handler): void {
    const gone = this.early.get(id);
    this.early.delete(id);
    if (gone !== undefined) handler.closed(gone);
    else this.handlers.set(id, handler);
  }

  detach(id: number): void {
    if (this.handlers.delete(id)) this.port.close(id);
  }
}

function clip(text: string): string {
  return text.length > 300 ? `${text.slice(0, 299)}…` : text;
}

export function failureOf(exit: { cause?: unknown }): Error {
  for (const cause of Array.isArray(exit.cause) ? exit.cause : []) {
    if (cause?._tag === "Fail" && typeof cause.error?.message === "string") return new Error(clip(cause.error.message));
    if (cause?._tag === "Fail") return new Error("T3 Code couldn't do that.");
    if (cause?._tag === "Die") return new Error("T3 Code didn't understand that request. Update T3 Code and Ardia's T3 Code plugin.");
  }
  return new Error("T3 Code stopped that request.");
}

export class Rpc {
  private readonly hub: SocketHub;
  private readonly calls = new Map<string, Call>();
  private readonly onDown: (why: string) => void;
  private socket: number | null = null;
  private next = 1;
  private parts: string[] = [];
  private held = 0;
  private heartbeat: ReturnType<typeof setInterval> | null = null;
  private heardAt = Date.now();
  private down = false;

  constructor(hub: SocketHub, onDown: (why: string) => void) {
    this.hub = hub;
    this.onDown = onDown;
  }

  async open(url: string, headers: Record<string, string>): Promise<void> {
    const id = await this.hub.port.open(url, headers);
    if (this.down) {
      this.hub.port.close(id);
      return;
    }
    this.socket = id;
    this.heardAt = Date.now();
    this.hub.attach(id, { message: (data) => this.receive(data), closed: (why) => this.fail(why) });
    if (!this.down) this.heartbeat = setInterval(() => this.beat(Date.now()), PING_EVERY);
  }

  beat(now: number): void {
    if (now - this.heardAt > SILENT_AFTER) this.fail("T3 Code stopped answering");
    else this.write({ _tag: "Ping" });
  }

  call(tag: string, payload: unknown, timeoutMs = CALL_TIMEOUT): Promise<any> {
    return new Promise((resolve, reject) => {
      const id = this.request(tag, payload, () => {}, (error, value) => (error ? reject(error) : resolve(value)));
      const call = this.calls.get(id);
      if (!call) return;
      call.timer = setTimeout(() => {
        this.calls.delete(id);
        reject(new Error("T3 Code took too long to answer."));
      }, timeoutMs);
    });
  }

  stream(tag: string, payload: unknown, onValue: (value: any) => void, onEnd: (error: Error | null) => void): () => void {
    const id = this.request(tag, payload, (values) => values.forEach(onValue), (error) => onEnd(error));
    return () => {
      if (this.calls.delete(id)) this.write({ _tag: "Interrupt", requestId: id, interruptors: [] });
    };
  }

  close(): void {
    this.end("closed");
  }

  private request(tag: string, payload: unknown, value: Call["value"], exit: Call["exit"]): string {
    const id = String(this.next++);
    if (this.down || this.socket === null) {
      exit(new Error("T3 Code isn't connected."), null);
      return id;
    }
    this.calls.set(id, { value, exit, timer: null });
    this.write({ _tag: "Request", id, tag, payload, headers: [] });
    return id;
  }

  private write(message: unknown): void {
    if (this.socket === null) return;
    this.hub.port.send(this.socket, JSON.stringify(message)).catch(() => this.fail("the connection closed"));
  }

  private receive(data: string): void {
    if (this.down) return;
    this.heardAt = Date.now();
    if (data.startsWith(PART)) {
      this.held += data.length;
      if (this.held > MAX_FRAME) return this.fail("T3 Code sent too much data at once");
      this.parts.push(data.slice(1));
      return;
    }
    const text = this.parts.length ? this.parts.join("") + data : data;
    this.parts = [];
    this.held = 0;
    let decoded: unknown;
    try {
      decoded = JSON.parse(text);
    } catch {
      return this.fail("T3 Code sent something unreadable");
    }
    for (const message of Array.isArray(decoded) ? decoded : [decoded]) this.take(message);
  }

  private take(message: any): void {
    if (message?._tag === "Defect" || message?._tag === "ClientProtocolError") return this.fail("T3 Code refused the connection");
    const id = String(message?.requestId ?? "");
    const call = this.calls.get(id);
    if (message?._tag === "Chunk") {
      if (!call) return;
      if (Array.isArray(message.values)) call.value(message.values);
      this.write({ _tag: "Ack", requestId: id });
    } else if (message?._tag === "Exit" && call) {
      this.calls.delete(id);
      if (call.timer !== null) clearTimeout(call.timer as ReturnType<typeof setTimeout>);
      if (message.exit?._tag === "Success") call.exit(null, message.exit.value);
      else call.exit(failureOf(message.exit ?? {}), null);
    }
  }

  private fail(why: string): void {
    if (this.down) return;
    this.end(why);
    this.onDown(why);
  }

  private end(why: string): void {
    if (this.down) return;
    this.down = true;
    if (this.heartbeat !== null) clearInterval(this.heartbeat);
    if (this.socket !== null) this.hub.detach(this.socket);
    const calls = [...this.calls.values()];
    this.calls.clear();
    for (const call of calls) {
      if (call.timer !== null) clearTimeout(call.timer as ReturnType<typeof setTimeout>);
      call.exit(new Error(`Lost the connection to T3 Code: ${why}.`), null);
    }
  }
}
