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
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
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

async function readFirstLine(stream: ReadableStream<Uint8Array>): Promise<string> {
  const reader = stream.getReader();
  const decoder = new TextDecoder();
  let buffered = "";
  try {
    while (true) {
      const { value, done } = await reader.read();
      if (value) buffered += decoder.decode(value, { stream: true });
      const newline = buffered.indexOf("\n");
      if (newline !== -1) return buffered.slice(0, newline).replace(/\r$/, "");
      if (done) {
        buffered += decoder.decode();
        return buffered.replace(/\r?\n$/, "");
      }
    }
  } finally {
    reader.releaseLock();
  }
}

async function waitFor(check: () => boolean | Promise<boolean>, timeoutMs = 10_000): Promise<void> {
  const deadline = performance.now() + timeoutMs;
  while (performance.now() < deadline) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  if (!(await check())) throw new Error(`condition not met within ${timeoutMs}ms`);
}

async function startTap(args: string[]): Promise<{ out: string; port: number; process: Subprocess<"ignore", "pipe", "pipe"> }> {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "d3-tap-"));
  const out = path.join(folder, "transcript.jsonl");
  const tap = spawn([process.execPath, TAP, "--listen", "0", "--out", out, ...args], { stdout: "pipe", stderr: "pipe" });
  cleanups.push(async () => {
    if (tap.exitCode === null) tap.kill();
    await tap.exited;
    fs.rmSync(folder, { recursive: true, force: true });
  });
  const line = await readFirstLine(tap.stdout);
  if (!line.includes("listening")) {
    const stderr = await new Response(tap.stderr).text();
    const code = await tap.exited;
    throw new Error(`tap failed to start (exit ${code}): stdout=${JSON.stringify(line)} stderr=${stderr.trim()}`);
  }
  const parsed = JSON.parse(line) as { listening?: unknown };
  expect(typeof parsed.listening === "number" && parsed.listening > 0).toBe(true);
  return { out, port: parsed.listening as number, process: tap };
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

describe("the tap keeps each session's send order", () => {
  test("requests behind a held one on its session wait for it; other sessions don't", async () => {
    const upstream = fakeChromium();
    const tap = await startTap(["--upstream", String(upstream.port)]);
    const socket = await client(tap.port);
    await waitFor(async () => Number((await control(tap.port, "/tap/state"))["connections"]) === 1);
    await control(tap.port, "/tap/fault", { kind: "hold", method: "Fetch.enable", at: 1 });
    socket.send(JSON.stringify({ id: 1, method: "Fetch.enable", sessionId: "S", params: {} }));
    socket.send(JSON.stringify({ id: 2, method: "Fetch.disable", sessionId: "S", params: {} }));
    socket.send(JSON.stringify({ id: 3, method: "Runtime.evaluate", sessionId: "T", params: { expression: "1" } }));
    await waitFor(async () => {
      if (upstream.received.length < 1) return false;
      const state = await control(tap.port, "/tap/state");
      return state["held"] === true && Number(state["requests"]) >= 3;
    });
    expect(upstream.received.map((message) => message["id"])).toEqual([3]);
    expect((await control(tap.port, "/tap/release")).released).toBe(true);
    await waitFor(() => upstream.received.length === 3);
    expect(upstream.received.map((message) => message["id"])).toEqual([3, 1, 2]);
  });

  test("a dropped reply holds nothing back", async () => {
    const upstream = fakeChromium();
    const tap = await startTap(["--upstream", String(upstream.port)]);
    const socket = await client(tap.port);
    const replies: Record<string, unknown>[] = [];
    socket.onmessage = (event) => replies.push(JSON.parse(String(event.data)) as Record<string, unknown>);
    await waitFor(async () => Number((await control(tap.port, "/tap/state"))["connections"]) === 1);
    await control(tap.port, "/tap/fault", { kind: "drop", method: "Fetch.enable", at: 1 });
    socket.send(JSON.stringify({ id: 1, method: "Fetch.enable", sessionId: "S", params: {} }));
    socket.send(JSON.stringify({ id: 2, method: "Fetch.disable", sessionId: "S", params: {} }));
    await waitFor(() => upstream.received.length === 2 && replies.length === 1);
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
    await waitFor(async () => Number((await control(live.port, "/tap/state"))["connections"]) === 1);
    for (const message of [auth, ...others]) socket.send(JSON.stringify(message));
    await waitFor(() => liveAnswers.length === 1 + others.length);
    expect(JSON.stringify(upstream.received)).toContain(SECRET);
    const written = fs.readFileSync(live.out, "utf8");
    expect(written).not.toContain(SECRET);
    expect(written).not.toContain(USER);
    expect(written).toContain("<REDACTED>");
    expect(written).toContain("X-Plain");
    socket.close();
    live.process.kill();
    await live.process.exited;
    const replayed = await startTap(["--replay", live.out]);
    const again = await client(replayed.port);
    const answers: unknown[] = [];
    again.onmessage = (event) => answers.push(JSON.parse(String(event.data)));
    await waitFor(async () => Number((await control(replayed.port, "/tap/state"))["connections"]) === 1);
    for (const message of [auth, ...others]) again.send(JSON.stringify(message));
    await waitFor(() => answers.length === 1 + others.length);
    const state = (await (await fetch(`http://127.0.0.1:${replayed.port}/tap/state`)).json()) as { failures: string[] };
    expect(state.failures).toEqual([]);
    expect(answers).toHaveLength(1 + others.length);
    expect(fs.readFileSync(replayed.out, "utf8")).not.toContain(SECRET);
  });
});

describe("tap listener binding", () => {
  test("ephemeral --listen 0 writes the bound port to meta and /json/version, supports concurrent taps, and rejects invalid --listen values", async () => {
    const upstream = fakeChromium();
    const [a, b] = await Promise.all([
      startTap(["--upstream", String(upstream.port)]),
      startTap(["--upstream", String(upstream.port)]),
    ]);
    expect(a.port).toBeGreaterThan(0);
    expect(b.port).toBeGreaterThan(0);
    expect(a.port).not.toBe(b.port);
    const version = (await (await fetch(`http://127.0.0.1:${a.port}/json/version`)).json()) as { webSocketDebuggerUrl: string };
    expect(version.webSocketDebuggerUrl).toBe(`ws://127.0.0.1:${a.port}/devtools/browser/tap`);
    const meta = JSON.parse(fs.readFileSync(a.out, "utf8").split("\n")[0] as string) as { k: string; listen: number };
    expect(meta.k).toBe("meta");
    expect(meta.listen).toBe(a.port);
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), "d3-tap-bad-"));
    cleanups.push(() => fs.rmSync(folder, { recursive: true, force: true }));
    const out = path.join(folder, "out.jsonl");
    for (const extra of [["--listen", ""], ["--listen", "-1"], ["--listen", "abc"], []]) {
      const bad = spawn([process.execPath, TAP, ...extra, "--out", out, "--upstream", String(upstream.port)], { stdout: "pipe", stderr: "pipe" });
      expect(await bad.exited).toBe(64);
    }
  });
});
