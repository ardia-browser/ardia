import { isWindowsPath, joinPath, messageOf } from "./client.ts";
import type { Exited, Output, ProcessPort } from "./client.ts";

export const DOWNLOAD_MS = 600000;
export const MOST_BYTES = 256 * 1024 * 1024;
export const WATCH_MS = 500;
export const MOST_TRIES = 40;

const DROPPED = new Set([18, 52, 55, 56, 92]);

export type DownloadPorts = {
  fetchToFile(url: string, path: string, options: { timeoutMs: number; maxBytes: number }): Promise<unknown>;
  mkdir(path: string): Promise<unknown>;
  rename(from: string, to: string): Promise<unknown>;
  removeAll(path: string): Promise<unknown>;
  sizes(dir: string): Promise<number[]>;
  commands: Commands;
  defer(run: () => void, ms: number): unknown;
  cancel(handle: unknown): void;
};

export type DownloadWatch = { wanted: () => boolean; onBytes: (bytes: number) => void };

export class HttpStatusError extends Error {
  readonly status: number;

  constructor(status: number) {
    super(statusMessage(status));
    this.name = "HttpStatusError";
    this.status = status;
  }
}

export async function removeLeftovers(storageDir: string, removeAll: (path: string) => Promise<unknown>): Promise<void> {
  await Promise.all(["documents", "tile-cache"].map((name) => removeAll(joinPath(storageDir, name)).catch(() => {})));
}

export function statusMessage(status: number): string {
  if (status === 401 || status === 403) return `The site refused to hand over this PDF (${status}). The original viewer may still show it.`;
  return status ? `The server answered ${status}, so the PDF couldn't be downloaded.` : "The PDF couldn't be downloaded.";
}

type Ran = { code: number | null; stdout: string };

export class Commands {
  private readonly port: ProcessPort;
  private readonly waiting = new Map<number, (ran: Ran) => void>();
  private readonly printed = new Map<number, string>();
  private readonly ended = new Map<number, number | null>();
  private starting = 0;

  constructor(port: ProcessPort) {
    this.port = port;
    port.onOutput((event: Output) => {
      if (event.stream === "stdout" && (this.starting > 0 || this.waiting.has(event.id))) this.printed.set(event.id, ((this.printed.get(event.id) ?? "") + event.data).slice(-256));
    });
    port.onExit((event: Exited) => {
      const done = this.waiting.get(event.id);
      if (done) {
        this.waiting.delete(event.id);
        done(this.take(event.id, event.code));
      } else if (this.starting > 0) this.ended.set(event.id, event.code);
    });
  }

  async run(command: string, args: string[], onStart: (id: number) => void): Promise<Ran> {
    this.starting++;
    let id: number;
    try {
      id = (await this.port.spawn(command, args)).id;
    } finally {
      this.starting--;
    }
    const code = this.ended.get(id);
    const over = this.ended.has(id);
    if (this.starting === 0) {
      this.ended.clear();
      for (const known of [...this.printed.keys()]) if (known !== id && !this.waiting.has(known)) this.printed.delete(known);
    }
    if (over) return this.take(id, code ?? null);
    onStart(id);
    return new Promise((resolve) => this.waiting.set(id, resolve));
  }

  stop(id: number): void {
    void this.port.kill(id).catch(() => {});
  }

  private take(id: number, code: number | null): Ran {
    const stdout = this.printed.get(id) ?? "";
    this.printed.delete(id);
    return { code, stdout };
  }
}

export function systemDownload(url: string, path: string): { command: string; args: string[] } {
  return {
    command: isWindowsPath(path) ? "C:\\Windows\\System32\\curl.exe" : "/usr/bin/curl",
    args: [
      "-q", "--silent", "--fail", "--location", "--globoff",
      "--proto", "=http,https", "--proto-redir", "=https", "--max-redirs", "10",
      "--connect-timeout", "15", "--max-time", `${DOWNLOAD_MS / 1000}`, "--max-filesize", `${MOST_BYTES}`,
      "--continue-at", "-", "--user-agent", "", "--write-out", "%{http_code}", "--output", path, "--url", url,
    ],
  };
}

export async function download(ports: DownloadPorts, url: string, path: string, watch: DownloadWatch): Promise<void> {
  const dir = `${path}.part`;
  const part = joinPath(dir, "document.pdf");
  let running: number | null = null;
  let over = false;
  let timer: unknown = null;
  const look = () => {
    timer = ports.defer(() => {
      timer = null;
      if (!watch.wanted()) {
        if (running !== null) ports.commands.stop(running);
        return;
      }
      void ports.sizes(dir).catch(() => []).then((sizes) => {
        if (over) return;
        if (watch.wanted()) watch.onBytes(Math.max(0, ...sizes));
        look();
      });
    }, WATCH_MS);
  };
  await ports.mkdir(dir);
  look();
  try {
    try {
      const result = (await ports.fetchToFile(url, part, { timeoutMs: DOWNLOAD_MS, maxBytes: MOST_BYTES })) as { status?: unknown } | null;
      const status = typeof result?.status === "number" ? result.status : 0;
      if (status < 200 || status >= 300) throw new HttpStatusError(status);
    } catch (error) {
      if (error instanceof HttpStatusError || !watch.wanted() || /timed out|exceeds|redirected/i.test(messageOf(error))) throw error;
      const { command, args } = systemDownload(url, part);
      let had = 0;
      for (let tries = 1; ; tries++) {
        const ran = await ports.commands.run(command, args, (id) => (running = id)).catch(() => null);
        running = null;
        const status = Number(/(\d{3})\s*$/.exec(ran?.stdout ?? "")?.[1] ?? 0);
        if (status >= 400) throw new HttpStatusError(status);
        if (ran?.code === 0 && status >= 200 && status < 300) break;
        const has = Math.max(0, ...(await ports.sizes(dir).catch(() => [])));
        const resumes = ran !== null && ran.code !== null && DROPPED.has(ran.code) && has > had;
        if (!resumes || tries >= MOST_TRIES || !watch.wanted()) throw has > 0 ? new Error("The connection kept dropping before the PDF finished downloading.") : error;
        had = has;
      }
    }
    await ports.rename(part, path);
  } finally {
    over = true;
    if (timer !== null) ports.cancel(timer);
    await ports.removeAll(dir).catch(() => {});
  }
}
