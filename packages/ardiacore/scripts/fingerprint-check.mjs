#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { cpus, homedir, totalmem } from "node:os";
import { join } from "node:path";
import { launch } from "../../../scripts/lib/instance.mjs";

const usage = `usage: fingerprint-check.mjs <Ardia.app>
Checks the CPU count, memory, client hints and WebGL renderer on two loopback sites in a hidden macOS build.
Pass a build or scratch copy outside /Applications. The check creates and removes its own temporary profile.`;
const [appPath, ...extra] = process.argv.slice(2);
if (!appPath || extra.length || ["-h", "--help"].includes(appPath)) {
  console.log(usage);
  process.exit(appPath && !extra.length ? 0 : 64);
}

const displays = JSON.parse(execFileSync("system_profiler", ["SPDisplaysDataType", "-json"], { encoding: "utf8", timeout: 20000 }));
const generation = displays.SPDisplaysDataType.map((gpu) => /^Apple M(\d+)/.exec(gpu.sppci_model)?.[1]).find(Boolean);
if (process.arch === "arm64" && !generation) throw new Error("Cannot determine this Mac's Apple GPU generation");
const chip = generation && (Number(generation) >= 3 ? "M4" : `M${generation}`);
const renderer = chip && `ANGLE (Apple, ANGLE Metal Renderer: Apple ${chip}, Unspecified Version)`;
const cores = cpus().length;
const expectedCores = cores >= 8 ? 8 : cores >= 4 ? 4 : 2;
const mb = Math.floor(totalmem() / 1048576);
const lower = 2 ** Math.floor(Math.log2(mb));
const nearest = mb - lower <= lower * 2 - mb ? lower : lower * 2;
const expectedMemory = Math.min(8, Math.max(2, nearest / 1024));

const read = `
function read(nav, gl) {
  const ext = gl?.getExtension("WEBGL_debug_renderer_info");
  return {
    cores: nav.hardwareConcurrency,
    memory: nav.deviceMemory,
    renderer: ext && gl.getParameter(ext.UNMASKED_RENDERER_WEBGL),
    vendor: ext && gl.getParameter(ext.UNMASKED_VENDOR_WEBGL),
  };
}`;
const worker = `${read}
postMessage(read(navigator, new OffscreenCanvas(4, 4).getContext("webgl2")));
close();`;
const page = `<!doctype html><body><iframe src="/frame"></iframe><script>
${read}
async function probe() {
  const worker = await new Promise((resolve, reject) => {
    const w = new Worker("/worker.js");
    w.onmessage = (e) => resolve(e.data);
    w.onerror = (e) => reject(new Error(e.message || "worker failed"));
  });
  const hints = await (await fetch("/hints")).json();
  const blank = document.body.appendChild(document.createElement("iframe"));
  const nav = blank.contentWindow.navigator;
  const attached = nav.hardwareConcurrency;
  blank.remove();
  const samples = [
    read(navigator, document.createElement("canvas").getContext("webgl")),
    read(navigator, document.createElement("canvas").getContext("webgl2")),
    read(frames[0].navigator, frames[0].document.createElement("canvas").getContext("webgl")),
    worker,
  ];
  return { samples, attached, detached: nav.hardwareConcurrency, hints };
}
onload = () => { document.title = "Fingerprint check"; };
</script>`;

const server = createServer((req, res) => {
  res.setHeader("Cache-Control", "no-store");
  if (req.url === "/worker.js") return res.writeHead(200, { "Content-Type": "text/javascript" }).end(worker);
  if (req.url === "/hints") {
    const hints = { "Device-Memory": req.headers["device-memory"], "Sec-CH-Device-Memory": req.headers["sec-ch-device-memory"] };
    return res.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify(hints));
  }
  res.writeHead(200, { "Content-Type": "text/html", "Accept-CH": "Sec-CH-Device-Memory, Device-Memory" });
  res.end(req.url === "/" ? page : "<!doctype html><title>frame</title>");
});

let failures = 0;
function check(site, name, values, expected) {
  const ok = values.length > 0 && values.every((v) => expected ? v === expected : typeof v === "string" && v.length > 0);
  if (!ok) failures++;
  console.log(`${ok ? "PASS" : "FAIL"}  ${site} ${name}  ${JSON.stringify(values)}  expected ${expected ?? "non-empty"}`);
}

const data = mkdtempSync(join(homedir(), ".afp-"));
let app, browser;
try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  app = await launch(appPath, { data, js: "none", onboarded: true, ready: false });
  browser = await app.browser();
  for (const site of ["127.0.0.1", "localhost"]) {
    const url = `http://${site}:${server.address().port}/`;
    await browser.send("Target.createTarget", { url });
    const tab = await app.page((t) => t.url === url && t.title === "Fingerprint check", { timeout: 20000 });
    try {
      const { samples, attached, detached, hints } = await tab.eval("probe()", { timeout: 20000 });
      check(site, "cores (WebGL 1, WebGL 2, frame, worker, blank, detached)", [...samples.map((s) => s.cores), attached, detached], expectedCores);
      check(site, "deviceMemory", samples.map((s) => s.memory), expectedMemory);
      check(site, Object.keys(hints).join(", ") || "missing memory hints", Object.values(hints).map(Number), expectedMemory);
      check(site, "UNMASKED_RENDERER_WEBGL", samples.map((s) => s.renderer), renderer);
      check(site, "UNMASKED_VENDOR_WEBGL", samples.map((s) => s.vendor), chip && "Google Inc. (Apple)");
    } finally {
      tab.close();
    }
  }
} finally {
  browser?.close();
  if (app) await app.quit().catch(() => app.kill());
  server.close();
  rmSync(data, { recursive: true, force: true });
}
console.log(failures ? `${failures} failed` : "all passed");
process.exitCode = failures ? 1 : 0;
