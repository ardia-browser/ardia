#!/usr/bin/env node
import { spawn } from "node:child_process";
import http from "node:http";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { extname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";

const HELP = `Usage: node scripts/band-peek-check.mjs [--mode linux|win] [chromium-binary]

Builds the window buttons' band with the desktop adapters, loads it in a headless Chromium with a scratch
profile and drives it with real mouse and keyboard input: the band stays hidden until the pointer reaches the top edge,
leaves no input region or maximize button rectangle over the page while hidden, stays shown while the
system's maximize button is hovered, and keeps clear of the hidden top tab strip's peek.
Runs both modes unless --mode is given. The browser defaults to $ARDIA_BAND_BROWSER, then Google Chrome
on macOS, then /usr/bin/chromium.`;

const args = process.argv.slice(2);
if (args.includes("--help")) {
  console.log(HELP);
  process.exit(0);
}
const modeAt = args.indexOf("--mode");
const modes = modeAt >= 0 ? [args[modeAt + 1]] : ["linux", "win"];
const positional = args.filter((arg, index) => arg !== "--mode" && index !== modeAt + 1);
const MAC_CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const browser = positional[0] ?? process.env.ARDIA_BAND_BROWSER ?? (existsSync(MAC_CHROME) ? MAC_CHROME : "/usr/bin/chromium");
const root = fileURLToPath(new URL("..", import.meta.url));
const captionHeader = fileURLToPath(new URL("../../../scripts/windows/engine/src/ardia/win/webui/webui_caption_script.h", import.meta.url));
const STEP_MS = 5000;
const WIDTH = 1200;
const HEIGHT = 800;
const WINDOWS_TOP_RESIZE_BORDER = 8;

const within = (ms, what, promise) =>
  Promise.race([promise, new Promise((_, reject) => setTimeout(() => reject(new Error(`${what} took longer than ${ms} ms`)), ms))]);
const pause = (ms) => new Promise((done) => setTimeout(done, ms));

const MOCK_HOST = `
window.__bandHost = { calls: [], maximizeRects: [], listeners: new Set(), unexpected: [] };
window.__bandHost.emit = (module, event, payload) => { for (const listener of window.__bandHost.listeners) listener(module, event, payload); };
window.__ardiaHost = {
  bootstrap: { windowId: 'w_band', profileId: 'default', documents: {}, nativeModules: {}, capabilities: ['shell.inputRegions'] },
  async call() { return '{}'; },
  async invoke(method, args) {
    window.__bandHost.calls.push(method);
    if (method === 'ArdiaShell.setMaximizeButton') { window.__bandHost.maximizeRects.push(args.rect); return null; }
    if (method === 'shell.inputRegions') return null;
    window.__bandHost.unexpected.push(method);
    return null;
  },
  onEvent(listener) { window.__bandHost.listeners.add(listener); return () => window.__bandHost.listeners.delete(listener); },
  onBeforeClose() { return () => {}; },
};
`;

async function captionScript() {
  const header = await readFile(captionHeader, "utf8");
  const match = /R"ardia_caption\(([\s\S]*?)\)ardia_caption"/.exec(header);
  if (!match) throw new Error(`no caption script in ${captionHeader}`);
  return match[1];
}

async function serveFixture(mode) {
  const scratch = await mkdtemp(join(tmpdir(), "ardia-band-peek-"));
  const output = join(scratch, "dist");
  await build({
    root,
    configFile: join(root, "vite.config.ts"),
    mode,
    logLevel: "error",
    build: { outDir: output, emptyOutDir: true, rollupOptions: { input: join(root, "scripts/band-peek-entry.tsx"), output: { entryFileNames: "assets/band-peek-entry.js" } } },
  });
  const styles = (await readdir(join(output, "assets"))).filter((name) => name.endsWith(".css"));
  const caption = mode === "win" ? `<script>${await captionScript()}</script>` : "";
  const html = `<!doctype html><html><head><meta charset="utf-8"><title>Band peek fixture</title>${styles.map((name) => `<link rel="stylesheet" href="/assets/${name}">`).join("")}</head><body style="margin:0;background:#fff"><div id="root" style="position:fixed;inset:0"></div><script>${MOCK_HOST}</script>${caption}<script type="module" src="/assets/band-peek-entry.js"></script></body></html>`;
  const mime = { ".js": "application/javascript", ".css": "text/css", ".png": "image/png", ".svg": "image/svg+xml", ".woff2": "font/woff2" };
  const server = http.createServer(async (request, response) => {
    const pathname = new URL(request.url, "http://127.0.0.1").pathname;
    if (pathname === "/") return response.setHeader("Content-Type", "text/html"), response.end(html);
    const path = resolve(output, `.${pathname}`);
    if (!path.startsWith(output + sep)) return response.writeHead(403).end();
    try {
      response.setHeader("Content-Type", mime[extname(path)] ?? "application/octet-stream");
      response.end(await readFile(path));
    } catch {
      response.writeHead(404).end();
    }
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return {
    url: `http://127.0.0.1:${server.address().port}/`,
    stop: () => new Promise((done) => (server.closeAllConnections(), server.close(() => void rm(scratch, { recursive: true, force: true }).then(done)))),
  };
}

async function launch(url, profile) {
  const chrome = spawn(browser, ["--headless=new", "--no-first-run", "--disable-gpu", "--disable-extensions", `--user-data-dir=${profile}`, "--remote-debugging-port=0", `--window-size=${WIDTH},${HEIGHT}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  const endpoint = await within(30000, "Chromium startup", new Promise((done, fail) => {
    let buffer = "";
    chrome.once("error", (error) => fail(new Error(`Chromium (${browser}) failed: ${error.message}`)));
    chrome.once("exit", (code) => fail(new Error(`Chromium (${browser}) exited (${code}) before it was ready`)));
    chrome.stderr.on("data", (data) => {
      buffer += String(data);
      const match = /ws:\/\/\S+/.exec(buffer);
      if (match) done(new URL(match[0]));
    });
  }));
  const targets = await (await fetch(`http://127.0.0.1:${endpoint.port}/json`, { signal: AbortSignal.timeout(STEP_MS) })).json();
  const page = targets.find((target) => target.type === "page");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await within(STEP_MS, "The DevTools connection", new Promise((done, fail) => (socket.addEventListener("open", done, { once: true }), socket.addEventListener("error", () => fail(new Error("The DevTools connection failed")), { once: true }))));
  let next = 0;
  const waiting = new Map();
  socket.addEventListener("message", (event) => {
    const message = JSON.parse(event.data);
    const pending = waiting.get(message.id);
    if (!pending) return;
    waiting.delete(message.id);
    if (message.error) pending.fail(new Error(message.error.message));
    else pending.done(message.result);
  });
  const send = (method, params = {}) => within(STEP_MS, method, new Promise((done, fail) => {
    const id = ++next;
    waiting.set(id, { done, fail });
    socket.send(JSON.stringify({ id, method, params }));
  }));
  const evaluate = async (expression) => {
    const reply = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.exception?.description ?? reply.exceptionDetails.text);
    return reply.result.value;
  };
  await send("Emulation.setDeviceMetricsOverride", { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1, mobile: false });
  await send("Page.navigate", { url });
  return {
    evaluate,
    move: (x, y) => send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }),
    click: async (x, y) => {
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
    },
    tab: async () => {
      await send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 });
      await send("Input.dispatchKeyEvent", { type: "keyUp", key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 });
    },
    close: async () => {
      socket.close();
      chrome.kill();
      await new Promise((done) => (chrome.exitCode !== null ? done() : chrome.once("exit", done)));
    },
  };
}

const SNAPSHOT = `(() => {
  const band = document.querySelector('[data-testid="ardia-band-peek"]');
  const status = bandFixture.regions();
  const rects = window.__bandHost.maximizeRects;
  return {
    revealed: !!band && band.childElementCount > 0,
    controls: document.querySelectorAll('.ardia-window-controls [role="button"]').length,
    drag: document.querySelectorAll('[data-ardia-drag]').length,
    tallestOverlay: Math.max(0, ...(status?.sent?.overlays ?? []).map((rect) => rect.height)),
    overlays: (status?.sent?.overlays ?? []).length,
    maximizeRect: rects.length ? rects[rects.length - 1] : null,
    cardTop: bandFixture.cardTop(),
  };
})()`;

async function waitFor(app, label, predicate, ms = 3000) {
  const deadline = Date.now() + ms;
  let last = null;
  while (Date.now() < deadline) {
    last = await app.evaluate(SNAPSHOT);
    if (predicate(last)) return last;
    await pause(50);
  }
  throw new Error(`${label}: ${JSON.stringify(last)}`);
}

async function runMode(mode) {
  const fixture = await serveFixture(mode);
  const profile = await mkdtemp(join(tmpdir(), "ardia-band-chrome-"));
  const app = await launch(fixture.url, profile);
  const failures = [];
  const check = async (label, run) => {
    try {
      await run();
      console.log(`ok - ${mode}: ${label}`);
    } catch (error) {
      failures.push(label);
      console.log(`not ok - ${mode}: ${label}\n  ${error.message}`);
    }
  };
  const windows = mode === "win";
  const hidden = (s) => !s.revealed && s.controls === 0 && s.drag === 0 && s.tallestOverlay <= 12 && (!windows || s.maximizeRect === null);
  const shown = (s) => s.revealed && s.controls > 0 && s.drag > 0 && s.tallestOverlay >= 32 && (!windows || s.maximizeRect !== null);
  try {
    await within(30000, "The fixture start", (async () => {
      while (!(await app.evaluate("!!globalThis.bandFixture").catch(() => false))) await pause(100);
    })());
    await check("the card reaches the frame instead of starting below a 32 px band", async () => {
      const { cardTop } = await app.evaluate(SNAPSHOT);
      if (cardTop >= 32) throw new Error(`card top ${cardTop}`);
    });
    await check("with the pointer on the page the band, its buttons, its drag region and its maximize rectangle are gone", async () => {
      await app.move(WIDTH / 2, HEIGHT / 2);
      await waitFor(app, "still shown", hidden);
    });
    await check(`the pointer just past Windows' ${WINDOWS_TOP_RESIZE_BORDER} px top resize border reveals the band`, async () => {
      await app.move(WIDTH / 2, HEIGHT / 2);
      await app.move(WIDTH / 2, WINDOWS_TOP_RESIZE_BORDER + 2);
      await waitFor(app, "never shown", shown);
    });
    await check("leaving the band hides it again and takes back its regions", async () => {
      await app.move(WIDTH / 2, HEIGHT / 2);
      await waitFor(app, "never hidden", hidden);
    });
    await check("the band stays while the system's maximize button is hovered, and goes once it isn't", async () => {
      await app.move(WIDTH / 2, 4);
      await waitFor(app, "never shown", shown);
      await app.evaluate(`__bandHost.emit("ArdiaShell", "maximizeButtonState", { hovered: true, pressed: false })`);
      await app.move(WIDTH / 2, HEIGHT / 2);
      await pause(600);
      const held = await app.evaluate(SNAPSHOT);
      if (!held.revealed) throw new Error(`hidden under the hovered maximize button: ${JSON.stringify(held)}`);
      await app.evaluate(`__bandHost.emit("ArdiaShell", "maximizeButtonState", { hovered: false, pressed: false })`);
      await waitFor(app, "kept after the maximize button lost the pointer", hidden);
    });
    await check("Tab reveals the band for the keyboard, and a click on the page hides it again", async () => {
      await app.move(WIDTH / 2, HEIGHT / 2);
      await waitFor(app, "shown before Tab", hidden);
      await app.tab();
      await waitFor(app, "never shown for the keyboard", shown);
      await pause(600);
      const kept = await app.evaluate(SNAPSHOT);
      if (!kept.revealed) throw new Error(`hidden while focused: ${JSON.stringify(kept)}`);
      await app.click(WIDTH / 2, HEIGHT / 2);
      await waitFor(app, "kept after focus left", hidden);
    });
    await check("with the top tab strip hidden the band's trigger keeps to the window buttons' corner, leaving the strip's peek the rest of the edge", async () => {
      await app.evaluate(`bandFixture.settings({ tabLayout: "top", minimalismMode: true }), true`);
      await app.move(WIDTH / 2, HEIGHT / 2);
      await pause(100);
      await app.move(200, 4);
      await pause(500);
      const left = await app.evaluate(SNAPSHOT);
      if (left.revealed) throw new Error(`shown from the strip's part of the edge: ${JSON.stringify(left)}`);
      await app.move(WIDTH - 40, 4);
      await waitFor(app, "never shown from the corner", shown);
      await app.move(WIDTH / 2, HEIGHT / 2);
      await waitFor(app, "never hidden", hidden);
    });
    const unexpected = await app.evaluate("__bandHost.unexpected");
    if (unexpected.length) console.log(`# host calls the fixture answered with null: ${[...new Set(unexpected)].join(", ")}`);
  } finally {
    await app.close();
    await fixture.stop();
    await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
  return failures;
}

let failed = 0;
for (const mode of modes) failed += (await runMode(mode)).length;
console.log(failed ? `# ${failed} failed` : "# all passed");
process.exit(failed ? 1 : 0);
