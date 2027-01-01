import { createReadStream, realpathSync, statSync, watch } from "node:fs";
import http from "node:http";
import https from "node:https";
import { extname, join, normalize, sep } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const SERVER_PREFIXES = ["/api", "/oauth", "/.well-known", "/ws", "/mcp"];
const PORT_WAIT_MS = 4000;
const COPY_WAIT_MS = 5000;
const EVENTS = "/__ardia/events";
const PAIR = "/__ardia/pair";
const MORE = "/__ardia/more";
const FRAME_HEADERS = { "content-security-policy": "frame-ancestors 'none'", "x-frame-options": "DENY" };
const TYPES = {
  ".css": "text/css",
  ".html": "text/html; charset=utf-8",
  ".ico": "image/x-icon",
  ".js": "text/javascript",
  ".json": "application/json",
  ".mjs": "text/javascript",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".ttf": "font/ttf",
  ".wasm": "application/wasm",
  ".webmanifest": "application/manifest+json",
  ".webp": "image/webp",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
};

export function isServerPath(path) {
  return SERVER_PREFIXES.some((prefix) => path === prefix || path.startsWith(`${prefix}/`));
}

export function allowedHost(host, port) {
  return host === `127.0.0.1:${port}` || host === `localhost:${port}`;
}

export function assetPath(root, path) {
  let decoded;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    return null;
  }
  if (decoded.includes("\0") || decoded.includes("\\")) return null;
  const file = normalize(join(root, decoded));
  return file.startsWith(root + sep) ? file : null;
}

export function fromOwnPage(headers) {
  return headers["sec-fetch-site"] === "same-origin" && headers.origin === `http://${headers.host}`;
}

export function forwardedHeaders(headers, target) {
  if (target.protocol === "http:") return headers;
  return { ...headers, host: target.host, "x-forwarded-host": headers.host };
}

function isFile(path) {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

function buildId(web) {
  try {
    return String(statSync(join(web, "index.html")).mtimeMs);
  } catch {
    return "";
  }
}

export function createHelper({ port, server, web = "", dev = "", pair = async () => null }) {
  const upstream = new URL(server);
  const devUrl = dev ? new URL(dev) : null;
  const listeners = new Map();
  const tunnels = new Set();
  let closed = false;
  let abandon = () => {};
  let theme = "";
  const say = (response, event, data) => response.write(`event: ${event}\ndata: ${data}\n\n`);
  const targetOf = (path) => (isServerPath(path) ? upstream : devUrl);
  const request = (target, incoming) =>
    (target.protocol === "https:" ? https : http).request({
      hostname: target.hostname.replace(/^\[|\]$/g, ""),
      port: target.port || (target.protocol === "https:" ? 443 : 80),
      method: incoming.method,
      path: incoming.url,
      headers: forwardedHeaders(incoming.headers, target),
    });

  const events = (path, response) => {
    response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
    response.write("retry: 400\n\n");
    if (theme) say(response, "theme", theme);
    say(response, "build", devUrl ? "dev" : buildId(web));
    listeners.set(response, path);
    response.on("close", () => listeners.delete(response));
  };

  const code = async (incoming, response) => {
    if (incoming.method !== "POST" || !fromOwnPage(incoming.headers)) return response.writeHead(403).end();
    const answer = await pair().catch(() => null);
    response.writeHead(answer ? 200 : 503, { "content-type": "application/json", "cache-control": "no-store" });
    response.end(JSON.stringify({ code: answer }));
  };

  const proxy = (target, incoming, response) => {
    const outgoing = request(target, incoming);
    outgoing.on("response", (answer) => {
      response.writeHead(answer.statusCode ?? 502, answer.headers);
      answer.pipe(response);
    });
    outgoing.on("error", () => {
      if (response.headersSent) return response.destroy();
      response.writeHead(502, { "content-type": "text/plain" });
      response.end("T3 Code isn't answering on this machine.");
    });
    response.on("close", () => outgoing.destroy());
    incoming.pipe(outgoing);
  };

  const asset = async (path, incoming, response) => {
    if (incoming.method !== "GET" && incoming.method !== "HEAD") return response.writeHead(405).end();
    const wanted = assetPath(web, path);
    if (!wanted) return response.writeHead(400).end();
    const giveUp = Date.now() + COPY_WAIT_MS;
    while (path.startsWith("/assets/") && !isFile(wanted) && Date.now() < giveUp && !response.destroyed) await new Promise((resolve) => setTimeout(resolve, 100));
    const found = isFile(wanted);
    if (!found && path.startsWith("/assets/")) return response.writeHead(404).end();
    const file = found ? wanted : join(web, "index.html");
    if (!isFile(file)) return response.writeHead(503).end("The T3 Code web app is being built.");
    response.writeHead(200, {
      "content-type": TYPES[extname(file)] ?? "application/octet-stream",
      "content-length": statSync(file).size,
      "cache-control": path.startsWith("/assets/") ? "public, max-age=31536000, immutable" : "no-cache",
      ...FRAME_HEADERS,
    });
    if (incoming.method === "HEAD") return response.end();
    createReadStream(file).on("error", () => response.destroy()).pipe(response);
  };

  const listener = http.createServer((incoming, response) => {
    if (!allowedHost(incoming.headers.host, listener.address().port)) return response.writeHead(403).end();
    const path = (incoming.url ?? "/").split("?", 1)[0];
    if (path === EVENTS) return events(new URL(incoming.url, "http://page").searchParams.get("page"), response);
    if (path === PAIR) return void code(incoming, response);
    if (path === MORE) return response.writeHead(200, { "content-type": TYPES[".html"], ...FRAME_HEADERS }).end("<!doctype html><title>Show more</title>");
    const target = targetOf(path);
    if (target) proxy(target, incoming, response);
    else void asset(path, incoming, response).catch(() => response.destroy());
  });

  listener.on("upgrade", (incoming, socket, head) => {
    const target = targetOf((incoming.url ?? "/").split("?", 1)[0]);
    if (!target || !allowedHost(incoming.headers.host, listener.address().port)) return socket.destroy();
    const outgoing = request(target, incoming);
    tunnels.add(socket);
    socket.on("close", () => {
      tunnels.delete(socket);
      outgoing.destroy();
    });
    outgoing.on("upgrade", (answer, remote, remoteHead) => {
      const lines = [`HTTP/1.1 ${answer.statusCode} ${answer.statusMessage}`];
      for (let at = 0; at < answer.rawHeaders.length; at += 2) lines.push(`${answer.rawHeaders[at]}: ${answer.rawHeaders[at + 1]}`);
      socket.write(`${lines.join("\r\n")}\r\n\r\n`);
      if (remoteHead.length) socket.write(remoteHead);
      if (head.length) remote.write(head);
      remote.pipe(socket).pipe(remote);
      remote.on("error", () => socket.destroy());
      remote.on("close", () => socket.destroy());
      socket.on("close", () => remote.destroy());
    });
    outgoing.on("response", (answer) => {
      socket.end(`HTTP/1.1 ${answer.statusCode} ${answer.statusMessage}\r\nconnection: close\r\n\r\n`);
      answer.resume();
    });
    outgoing.on("error", () => socket.destroy());
    socket.on("error", () => outgoing.destroy());
    outgoing.end();
  });

  let settle;
  const watcher = !devUrl && web ? watchWeb() : null;
  function watchWeb() {
    try {
      return watch(web, () => {
        clearTimeout(settle);
        settle = setTimeout(() => {
          const id = buildId(web);
          if (id) for (const response of listeners.keys()) say(response, "build", id);
        }, 300);
      });
    } catch {
      return null;
    }
  }

  return {
    listener,
    listen: () =>
      new Promise((resolve, reject) => {
        const giveUp = Date.now() + PORT_WAIT_MS;
        abandon = () => reject(new Error("closed"));
        const open = () => closed || listener.listen(port, "127.0.0.1");
        const refused = (error) => {
          if (error.code === "EADDRINUSE" && Date.now() < giveUp) return setTimeout(open, 100);
          reject(error);
        };
        listener.on("error", refused);
        listener.once("listening", () => {
          listener.off("error", refused);
          if (closed) listener.close();
          resolve(listener.address().port);
        });
        open();
      }),
    pages: () => [...listeners.values()],
    paint: (next) => {
      theme = JSON.stringify(next);
      for (const response of listeners.keys()) say(response, "theme", theme);
    },
    close: () => {
      closed = true;
      abandon();
      watcher?.close();
      clearTimeout(settle);
      listener.closeAllConnections();
      for (const socket of tunnels) socket.destroy();
      listener.close();
    },
  };
}

function run() {
  const lines = createInterface({ input: process.stdin });
  const asks = [];
  const pair = () =>
    new Promise((resolve) => {
      asks.push(resolve);
      console.log(JSON.stringify({ pair: true }));
    });
  let helper = null;
  let ended = false;
  lines.on("line", async (line) => {
    const message = JSON.parse(line);
    if (message.theme) return helper?.paint(message.theme);
    if (message.pages) return console.log(JSON.stringify({ pages: helper?.pages() ?? [] }));
    if ("code" in message) return asks.shift()?.(message.code);
    helper = createHelper({ ...message, pair });
    const theme = message.colors;
    if (theme) helper.paint(theme);
    try {
      console.log(JSON.stringify({ port: await helper.listen() }));
    } catch (error) {
      if (ended) return;
      console.log(JSON.stringify({ error: error.code ?? "failed" }));
      process.exitCode = 1;
      lines.close();
    }
  });
  lines.on("close", () => {
    ended = true;
    helper?.close();
    process.stdin.destroy();
  });
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) run();
