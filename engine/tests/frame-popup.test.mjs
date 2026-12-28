import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { devtools } from "../../scripts/lib/instance.mjs";
import { CHROMIUM, CHROMIUM_MISSING } from "../../scripts/lib/test-chromium.mjs";
import { QUIET_CHROME_FLAGS, stopTree } from "./headless-dom.mjs";

const script = readFileSync(process.env.PAGE_SCRIPT_PATH || new URL("../../crates/engine/src/page_script.js", import.meta.url), "utf8");

async function newPage(t) {
  const profile = mkdtempSync(join(tmpdir(), "ardia-frame-popup-"));
  const child = spawn(CHROMIUM, [
    "--headless=new", "--no-sandbox", "--disable-gpu", ...QUIET_CHROME_FLAGS,
    "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank",
  ], { detached: process.platform !== "win32", windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
  const closed = once(child, "close");
  t.after(async () => {
    if (child.exitCode === null && child.signalCode === null) stopTree(child, { profile });
    await closed;
    rmSync(profile, { recursive: true, force: true, maxRetries: 3 });
  });
  const lines = createInterface({ input: child.stderr });
  for await (const line of lines) {
    const port = /DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)/.exec(line)?.[1];
    if (!port) continue;
    const response = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT", signal: t.signal });
    assert.ok(response.ok, "the test browser opened its blank page");
    const target = await response.json();
    const page = await devtools(target, { connectTimeout: 10000 });
    t.after(() => page.close());
    return page;
  }
  assert.fail("Chromium exited before opening a DevTools port");
}

const popup = `<!doctype html><script>
  const channel = new MessageChannel();
  channel.port1.onmessage = ({data}) => channel.port1.postMessage(data + " pong");
  opener.postMessage("ready", location.origin, [channel.port2]);
</script>`;

const host = `<!doctype html><body style="margin:0"><script>
  const frame = document.createElement("iframe");
  frame.style.border = "0";
  if (location.pathname === "/sandbox") frame.sandbox = "allow-scripts allow-same-origin";
  if (location.pathname === "/broken") frame.dataset.reject = "yes";
  document.body.append(frame);
  const panel = frame.contentWindow;
  const button = panel.document.createElement("button");
  button.textContent = "Open workspace";
  button.style = "position:fixed;inset:0";
  panel.document.body.append(button);
  window.result = new Promise(resolve => {
    button.onclick = event => {
      if (!event.isTrusted || !panel.navigator.userActivation.isActive) return resolve("no gesture");
      const tab = panel.open(location.origin + "/workspace", "_blank");
      if (!tab) return resolve("blocked");
      if (tab.opener !== panel) return resolve("wrong opener");
      panel.onmessage = event => {
        if (event.origin !== location.origin || event.source !== tab || event.data !== "ready") return;
        const [port] = event.ports;
        port.onmessage = ({data}) => {
          port.close();
          tab.close();
          resolve(data);
        };
        port.postMessage("ping");
      };
    };
  });
</script>`;

test("an isolated blank frame exchanges messages with its own popup and respects sandbox restrictions", {
  skip: CHROMIUM_MISSING, timeout: 45000,
}, async (t) => {
  const server = createServer((req, res) => {
    res.writeHead(200, {
      "Content-Type": "text/html",
      "Cross-Origin-Opener-Policy": "same-origin-allow-popups",
      "Document-Isolation-Policy": "isolate-and-require-corp",
    });
    res.end(req.url === "/workspace" ? popup : host);
  });
  t.after(() => server.close());
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const page = await newPage(t);
  await page.send("Page.enable");
  await page.send("Page.addScriptToEvaluateOnNewDocument", { source: `
    window.linkEvents = 0;
    window.attempts = 0;
    const original = window.open;
    const reject = frameElement?.dataset.reject;
    window.open = function (...args) {
      window.attempts++;
      return reject ? null : Reflect.apply(original, this, args);
    };
    (${script})((kind) => { if (kind === "newTabLink") window.linkEvents++; });
  ` });
  for (const [path, expected] of [["broken", "ping pong"], ["native", "ping pong"], ["sandbox", "blocked"]]) {
    const loaded = new Promise((resolve) => {
      const off = page.on("Page.loadEventFired", () => { off(); resolve(); });
    });
    await page.send("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/${path}` });
    await loaded;
    assert.equal(await page.eval("frames[0].crossOriginIsolated"), true, path);
    for (const type of ["mousePressed", "mouseReleased"]) {
      await page.send("Input.dispatchMouseEvent", { type, x: 50, y: 50, button: "left", clickCount: 1 });
    }
    assert.equal(await page.eval("window.result"), expected, path);
    assert.deepEqual(await page.eval("[attempts, frames[0].attempts, linkEvents]"), [1, 0, 0],
      "one attempt with the parent method, no retry or parent link routing");
  }
});
