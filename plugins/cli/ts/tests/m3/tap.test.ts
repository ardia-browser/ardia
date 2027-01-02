import { afterEach, describe, expect, test } from "bun:test";
import { type Subprocess, spawn } from "bun";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const TAP = path.join(path.dirname(new URL(import.meta.url).pathname), "tap.ts");
const SECRET = "s3cret-PW-123";
const USER = "alice-user";
const cleanups: (() => void | Promise<void>)[] = [];

afterEach(async () => {
  const errors: unknown[] = [];
  for (const cleanup of cleanups.splice(0).reverse()) {
    try {
      await cleanup();
    } catch (error) {
      errors.push(error);
    }
  }
  if (errors.length > 0) throw errors[0];
});

type Upstream = { port: number; received: Record<string, unknown>[] };

function fakeChromium(): Upstream {
  const received: Record<string, unknown>[] = [];
  const server: ReturnType<typeof Bun.serve> = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch(request, srv): Response | undefined {
      const url = new URL(request.url);
      if (url.pathname === "/json/version") return Response.json({ Browser: "fake", webSocketDebuggerUrl: `ws://127.0.0.1:${server.port}/devtools/browser/fake` });
      if (srv.upgrade(request, { data: undefined })) return undefined;
      return new Response("no", { status: 404 });
    },
    websocket: {
      message(socket, data) {
        const message = JSON.parse(String(data)) as Record<string, unknown>;
        received.push(message);
        socket.send(JSON.stringify({ id: message["id"], result: {}, ...(message["sessionId"] ? { sessionId: message["sessionId"] } : {}) }));
      },
    },
  });
  cleanups.push(() => server.stop(true));
  return { port: server.port as number, received };
}

async function until(check: () => boolean, timeoutMs = 5000, stepMs = 10): Promise<boolean> {
  const deadline = performance.now() + timeoutMs;
  while (performance.now() < deadline) {
    if (check()) return true;
    await new Promise((resolve) => setTimeout(resolve, stepMs));
  }
  return check();
}

async function stopTap(tap: Subprocess<"ignore", "pipe", "pipe">): Promise<void> {
  if (tap.exitCode !== null || tap.signalCode !== null) return;
  try {
    tap.kill("SIGTERM");
  } catch {}
  const timer = setTimeout(() => {
    try {
      tap.kill("SIGKILL");
    } catch {}
  }, 2000);
  try {
    await tap.exited;
  } finally {
    clearTimeout(timer);
  }
}

async function readFirstLine(stream: ReadableStream<Uint8Array>, timeoutMs = 10_000): Promise<{ line: string; timedOut: boolean }> {
  const reader = stream.getReader();
  const decoder = new TextDecoder();
  let text = "";
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    void reader.cancel().catch(() => {});
  }, timeoutMs);
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) {
        text += decoder.decode();
        break;
      }
      text += decoder.decode(value, { stream: true });
      const newline = text.indexOf("\n");
      if (newline >= 0) return { line: text.slice(0, newline), timedOut: false };
    }
    return { line: text, timedOut };
  } finally {
    clearTimeout(timer);
    reader.releaseLock();
  }
}

async function startTap(args: string[]): Promise<{ out: string; port: number; process: Subprocess<"ignore", "pipe", "pipe"> }> {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "d3-tap-"));
  const out = path.join(folder, "transcript.jsonl");
  const tap = spawn([process.execPath, TAP, "--listen", "0", "--out", out, ...args], { stdout: "pipe", stderr: "pipe" });
  cleanups.push(async () => {
    await stopTap(tap);
    fs.rmSync(folder, { recursive: true, force: true });
  });
  const { line, timedOut } = await readFirstLine(tap.stdout);
  let listening: unknown;
  if (!timedOut) {
    try {
      listening = (JSON.parse(line) as { listening?: unknown }).listening;
    } catch {}
  }
  if (timedOut || typeof listening !== "number" || !Number.isInteger(listening) || listening <= 0) {
    await stopTap(tap);
    const stderr = await new Response(tap.stderr).text();
    throw new Error(`tap failed to start (exit=${tap.exitCode ?? "none"} signal=${tap.signalCode ?? "none"} timedOut=${timedOut}): stdout=${JSON.stringify(line)} stderr=${JSON.stringify(stderr)}`);
  }
  return { out, port: listening, process: tap };
}

async function control(port: number, pathname: string, body: unknown = {}): Promise<Record<string, unknown>> {
  return (await (await fetch(`http://127.0.0.1:${port}${pathname}`, { method: "POST", body: JSON.stringify(body) })).json()) as Record<string, unknown>;
}

async function client(port: number): Promise<WebSocket> {
  const socket = new WebSocket(`ws://127.0.0.1:${port}/devtools/browser/tap`);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  cleanups.push(() => socket.close());
  return socket;
}

describe("tap listens on an ephemeral port and reports startup errors", () => {
  test("--listen 0 binds distinct free ports and writes the bound port to /json/version and meta", async () => {
    const upstream = fakeChromium();
    const first = await startTap(["--upstream", String(upstream.port)]);
    const second = await startTap(["--upstream", String(upstream.port)]);
    expect(first.port).toBeGreaterThan(0);
    expect(second.port).toBeGreaterThan(0);
    expect(second.port).not.toBe(first.port);
    const info = (await (await fetch(`http://127.0.0.1:${first.port}/json/version`)).json()) as { webSocketDebuggerUrl: string };
    expect(info.webSocketDebuggerUrl).toBe(`ws://127.0.0.1:${first.port}/devtools/browser/tap`);
    const meta = JSON.parse(fs.readFileSync(first.out, "utf8").split("\n")[0] as string) as { listen: number };
    expect(meta.listen).toBe(first.port);
  });

  test("an early exit reports stderr in the startup error", async () => {
    await expect(startTap([])).rejects.toThrow("--upstream or --replay are required");
  });
});

describe("the tap keeps each session's send order", () => {
  test("requests behind a held one on its session wait for it; other sessions don't", async () => {
    const upstream = fakeChromium();
    const tap = await startTap(["--upstream", String(upstream.port)]);
    const socket = await client(tap.port);
    await control(tap.port, "/tap/fault", { kind: "hold", method: "Fetch.enable", at: 1 });
    socket.send(JSON.stringify({ id: 1, method: "Fetch.enable", sessionId: "S", params: {} }));
    socket.send(JSON.stringify({ id: 2, method: "Fetch.disable", sessionId: "S", params: {} }));
    socket.send(JSON.stringify({ id: 3, method: "Runtime.evaluate", sessionId: "T", params: { expression: "1" } }));
    expect(await until(() => upstream.received.some((message) => message["id"] === 3))).toBe(true);
    expect(upstream.received.map((message) => message["id"])).toEqual([3]);
    expect((await control(tap.port, "/tap/release")).released).toBe(true);
    expect(await until(() => upstream.received.length >= 3)).toBe(true);
    expect(upstream.received.map((message) => message["id"])).toEqual([3, 1, 2]);
  });

  test("a dropped reply holds nothing back", async () => {
    const upstream = fakeChromium();
    const tap = await startTap(["--upstream", String(upstream.port)]);
    const socket = await client(tap.port);
    const replies: Record<string, unknown>[] = [];
    socket.onmessage = (event) => replies.push(JSON.parse(String(event.data)) as Record<string, unknown>);
    await control(tap.port, "/tap/fault", { kind: "drop", method: "Fetch.enable", at: 1 });
    socket.send(JSON.stringify({ id: 1, method: "Fetch.enable", sessionId: "S", params: {} }));
    socket.send(JSON.stringify({ id: 2, method: "Fetch.disable", sessionId: "S", params: {} }));
    expect(await until(() => upstream.received.length >= 2 && replies.some((message) => message["id"] === 2))).toBe(true);
    expect(upstream.received.map((message) => message["id"])).toEqual([1, 2]);
    expect(replies.map((message) => message["id"])).toEqual([2]);
  });
});

describe("recordings never hold credentials", () => {
  const auth = {
    id: 4,
    method: "Fetch.continueWithAuth",
    sessionId: "S",
    params: { requestId: "R1", authChallengeResponse: { response: "ProvideCredentials", username: USER, password: SECRET } },
  };
  const others = [
    { id: 5, method: "Network.setExtraHTTPHeaders", sessionId: "S", params: { headers: { Authorization: `Basic ${SECRET}`, "X-Plain": "kept" } } },
    { id: 6, method: "Network.setCookie", params: { name: "sid", value: SECRET, domain: "x.test" } },
    { id: 7, method: "Storage.setCookies", params: { cookies: [{ name: "sid", value: SECRET, domain: "x.test" }] } },
    { id: 8, method: "Fetch.continueRequest", sessionId: "S", params: { requestId: "R2", headers: [{ name: "Cookie", value: `sid=${SECRET}` }] } },
  ];

  test("a continueWithAuth reaches Chromium whole and is written redacted, and a replay of it still matches", async () => {
    const upstream = fakeChromium();
    const live = await startTap(["--upstream", String(upstream.port)]);
    const socket = await client(live.port);
    const liveAnswers: unknown[] = [];
    socket.onmessage = (event) => liveAnswers.push(JSON.parse(String(event.data)));
    for (const message of [auth, ...others]) socket.send(JSON.stringify(message));
    expect(await until(() => liveAnswers.length >= 1 + others.length)).toBe(true);
    expect(JSON.stringify(upstream.received)).toContain(SECRET);
    const written = fs.readFileSync(live.out, "utf8");
    expect(written).not.toContain(SECRET);
    expect(written).not.toContain(USER);
    expect(written).toContain("<REDACTED>");
    expect(written).toContain("X-Plain");
    socket.close();
    await stopTap(live.process);
    const replayed = await startTap(["--replay", live.out]);
    const again = await client(replayed.port);
    const answers: unknown[] = [];
    again.onmessage = (event) => answers.push(JSON.parse(String(event.data)));
    for (const message of [auth, ...others]) again.send(JSON.stringify(message));
    expect(await until(() => answers.length >= 1 + others.length)).toBe(true);
    const state = (await (await fetch(`http://127.0.0.1:${replayed.port}/tap/state`)).json()) as { failures: string[] };
    expect(state.failures).toEqual([]);
    expect(answers).toHaveLength(1 + others.length);
    expect(fs.readFileSync(replayed.out, "utf8")).not.toContain(SECRET);
  });
});
