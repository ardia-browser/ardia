import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import http from "node:http";
import { connect } from "node:net";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import type { TestContext } from "node:test";
import { fileURLToPath } from "node:url";

import { allowedHost, assetPath, createHelper, forwardedHeaders, fromOwnPage, isServerPath } from "../serve.mjs";

async function stage(t: TestContext) {
  const web = mkdtempSync(join(tmpdir(), "t3w-"));
  mkdirSync(join(web, "assets"));
  writeFileSync(join(web, "index.html"), "<main>app</main>");
  writeFileSync(join(web, "assets/a.js"), "1");
  const server = http.createServer((request, response) => {
    let size = 0;
    request.on("data", (part) => (size += part.length));
    request.on("end", () => response.writeHead(200, { "set-cookie": "s=1" }).end(JSON.stringify({ url: request.url, host: request.headers.host, size })));
  });
  server.on("upgrade", (_, socket) => {
    socket.write("HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: upgrade\r\n\r\n");
    socket.pipe(socket);
  });
  await once(server.listen(0, "127.0.0.1"), "listening");
  const helper = createHelper({ port: 0, server: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, web, pair: (async () => "code-1234") as () => Promise<any> });
  const port = await helper.listen();
  t.after(() => {
    helper.close();
    server.closeAllConnections();
    server.close();
    rmSync(web, { recursive: true });
  });
  return { web, helper, port, base: `http://127.0.0.1:${port}` };
}

async function until(reader: ReadableStreamDefaultReader<Uint8Array>, wanted: string): Promise<string> {
  let text = "";
  while (!text.includes(wanted)) {
    const { value, done } = await reader.read();
    if (done) break;
    text += Buffer.from(value).toString();
  }
  return text;
}

test("only T3 Code's own paths reach the server", () => {
  for (const path of ["/api/x", "/ws", "/oauth/token", "/.well-known/t3/environment"]) assert.ok(isServerPath(path));
  for (const path of ["/", "/apix", "/assets/api", "/pair"]) assert.ok(!isServerPath(path));
});

test("asset paths can't leave the web folder", () => {
  assert.equal(assetPath("/w", "/assets/a.js"), "/w/assets/a.js");
  for (const path of ["/../x", "/%2e%2e/x", "/a/../../x", "/%00", "/..%5cx", "/%"]) assert.equal(assetPath("/w", path), null);
});

test("other host names are refused, so a rebound domain can't reach T3 Code", async (t) => {
  assert.ok(allowedHost("127.0.0.1:5", 5) && !allowedHost("evil.test:5", 5) && !allowedHost(undefined, 5));
  const { port } = await stage(t);
  const request = http.get({ host: "127.0.0.1", port, path: "/", headers: { host: `evil.test:${port}` } });
  const [response] = await once(request, "response");
  assert.equal(response.statusCode, 403);
  response.resume();
});

test("HTTPS machines see their own name and the page's name", () => {
  const headers = { host: "127.0.0.1:5" };
  assert.equal(forwardedHeaders(headers, new URL("http://127.0.0.1:3773")), headers);
  assert.deepEqual(forwardedHeaders(headers, new URL("https://desk.ts.net")), { host: "desk.ts.net", "x-forwarded-host": "127.0.0.1:5" });
});

test("the app, its routes and uploads work, and it can't be framed", async (t) => {
  const { base } = await stage(t);
  const page = await fetch(`${base}/env/thread`);
  assert.equal(await page.text(), "<main>app</main>");
  assert.equal(page.headers.get("x-frame-options"), "DENY");
  assert.equal((await fetch(`${base}/assets/missing.js`)).status, 404);
  const upload = await fetch(`${base}/api/up?x=1`, { method: "POST", body: Buffer.alloc(3_000_000) });
  assert.equal(upload.headers.get("set-cookie"), "s=1");
  assert.deepEqual(await upload.json(), { url: "/api/up?x=1", host: base.slice(7), size: 3_000_000 });
});

test("WebSockets pass through both ways", async (t) => {
  const { port } = await stage(t);
  const socket = connect(port, "127.0.0.1");
  socket.write(`GET /ws HTTP/1.1\r\nhost: 127.0.0.1:${port}\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n`);
  assert.match(String((await once(socket, "data"))[0]), /^HTTP\/1.1 101/);
  socket.write("ping");
  assert.equal(String((await once(socket, "data"))[0]), "ping");
  socket.destroy();
});

test("open pages hear theme changes and new builds", async (t) => {
  const { base, helper, web } = await stage(t);
  helper.paint({ dark: true, tokens: {} });
  const reader = (await fetch(`${base}/__ardia/events?page=${encodeURIComponent("/m/t")}`)).body!.getReader();
  assert.match(await until(reader, "event: build"), /event: theme\ndata: {"dark":true/);
  helper.paint({ dark: false, tokens: {} });
  assert.match(await until(reader, "false"), /"dark":false/);
  writeFileSync(join(web, "index.html"), "<main>new</main>");
  utimesSync(join(web, "index.html"), 1, 1);
  assert.match(await until(reader, "event: build\ndata: 1000"), /data: 1000/);
  assert.deepEqual(helper.pages(), ["/m/t"]);
  await reader.cancel();
});

test("only the plugin's own page gets a pairing code", async (t) => {
  const { base } = await stage(t);
  const own = { "sec-fetch-site": "same-origin", origin: base, host: base.slice(7) };
  assert.ok(fromOwnPage(own));
  for (const change of [{ "sec-fetch-site": "same-site" }, { "sec-fetch-site": "cross-site" }, { origin: "http://127.0.0.1:1" }, { origin: undefined }]) assert.ok(!fromOwnPage({ ...own, ...change }));
  assert.equal((await fetch(`${base}/__ardia/pair`, { method: "POST" })).status, 403);
  assert.equal((await fetch(`${base}/__ardia/pair`)).status, 403);
});

function start(t: TestContext, script: string, port: number) {
  const child = spawn(process.execPath, [script], { stdio: ["pipe", "pipe", "ignore"] });
  t.after(() => child.kill());
  child.stdin.write(`${JSON.stringify({ port, server: "http://127.0.0.1:9", web: tmpdir(), dev: "" })}\n`);
  return Promise.race([once(child.stdout, "data").then(([data]) => JSON.parse(String(data))), once(child, "exit").then(([code]) => ({ exited: code }))]);
}

test("it starts from a plugin folder reached through a link", async (t) => {
  const folder = mkdtempSync(join(tmpdir(), "t3w-"));
  t.after(() => rmSync(folder, { recursive: true }));
  symlinkSync(dirname(dirname(fileURLToPath(import.meta.url))), join(folder, "linked"));
  const answer = await start(t, join(folder, "linked/serve.mjs"), 0);
  assert.ok(answer.port > 0, JSON.stringify(answer));
});

test("it waits for the helper it replaces to let go of the port", async (t) => {
  const old = http.createServer();
  await once(old.listen(0, "127.0.0.1"), "listening");
  const { port } = old.address() as AddressInfo;
  const answer = start(t, fileURLToPath(new URL("../serve.mjs", import.meta.url)), port);
  setTimeout(() => old.close(), 600);
  assert.deepEqual(await answer, { port });
});

test("a page opened while an update is still copying waits for its script", async (t) => {
  const { web, base } = await stage(t);
  const early = fetch(`${base}/assets/late.js`);
  setTimeout(() => writeFileSync(join(web, "assets/late.js"), "2"), 400);
  const answer = await early;
  assert.deepEqual([answer.status, await answer.text()], [200, "2"]);
});

test("it ends by itself when Ardia goes away, even with a WebSocket open", async (t) => {
  const server = http.createServer();
  server.on("upgrade", (_, socket) => {
    socket.on("error", () => {});
    t.after(() => socket.destroy());
    socket.write("HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: upgrade\r\n\r\n");
  });
  await once(server.listen(0, "127.0.0.1"), "listening");
  const child = spawn(process.execPath, [fileURLToPath(new URL("../serve.mjs", import.meta.url))], { stdio: ["pipe", "pipe", "ignore"] });
  t.after(() => {
    child.kill();
    server.close();
  });
  child.stdin.write(`${JSON.stringify({ port: 0, server: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, web: tmpdir(), dev: "" })}\n`);
  const { port } = JSON.parse(String((await once(child.stdout, "data"))[0]));
  const socket = connect(port, "127.0.0.1");
  socket.on("error", () => {});
  socket.write(`GET /ws HTTP/1.1\r\nhost: 127.0.0.1:${port}\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n`);
  assert.match(String((await once(socket, "data"))[0]), /^HTTP\/1.1 101/);
  const ended = once(child, "exit");
  child.stdin.end();
  assert.deepEqual(await ended, [0, null]);
});

test("a port it can't open is reported, then it ends with an error", async (t) => {
  const child = spawn(process.execPath, [fileURLToPath(new URL("../serve.mjs", import.meta.url))], { stdio: ["pipe", "pipe", "ignore"] });
  t.after(() => child.kill());
  const ended = once(child, "exit");
  child.stdin.write(`${JSON.stringify({ port: 70000, server: "http://127.0.0.1:9", web: tmpdir(), dev: "" })}\n`);
  assert.deepEqual(JSON.parse(String((await once(child.stdout, "data"))[0])), { error: "ERR_SOCKET_BAD_PORT" });
  assert.deepEqual(await ended, [1, null]);
});

test("closing while it waits for a busy port never opens that port later", async (t) => {
  const old = http.createServer();
  await once(old.listen(0, "127.0.0.1"), "listening");
  t.after(() => old.close());
  const helper = createHelper({ port: (old.address() as AddressInfo).port, server: "http://127.0.0.1:9" });
  const answer = assert.rejects(helper.listen(), /closed/);
  helper.close();
  await answer;
  assert.equal(helper.listener.listening, false);
});
