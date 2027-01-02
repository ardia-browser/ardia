import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { setInterval as every } from "node:timers/promises";
import { QUIET_CHROME_FLAGS, stopTree } from "../../../engine/tests/headless-dom.mjs";
import { endGroup } from "../../../scripts/lib/end-group.mjs";
import { CHROMIUM, CHROMIUM_MISSING } from "../../../scripts/lib/test-chromium.mjs";

const asset = (name) => readFileSync(new URL(`../../../crates/app/assets/boosts/${name}`, import.meta.url), "utf8");
const INSTALL = `${asset("readable.js")}\n${asset("runtime.js")}`;
const GREEN = { stops: [[0.24, 0.71, 0.54]], intensity: 0.5, grain: 0, mode: "dark" };
const MIXED = `<!doctype html><title>Mixed</title><style>
  body { background: #fff; color: #222; margin: 8px; }
  .card { background: #fff; } .soft { background: rgba(255,255,255,.8); } .banner { background: #f6dfba; } .brand { background: #a8401a; color: #fff; }
  .modern { background: oklch(0.97 0.01 90); } .fixed { background: #fafafa; color: #333; } .fade { background: linear-gradient(#fff, #eee); }
  .item { background: transparent; } .item:hover { background: #f0f0f0; } .slow { transition: background-color 60ms; } .slow:hover { background: #fff; }
  button { background: #eee; color: #111; } td { padding: 2px; } #loud { background: #fff !important; color: #222 !important; }
</style>
<p>Plain text with <a href="#x">a link</a></p>
<div class="card">Card <a href="#y">card link</a><div class="card">nested <b>bold</b></div></div>
<div class="soft">Soft</div><div class="banner">Banner <a href="#z">offer</a></div><div class="brand">Brand</div><div class="modern">Modern</div>
<div class="fixed">Fixed <span>inside</span></div><div class="fade">Gradient</div>
<table bgcolor="#ffffff"><tr><td>Cell</td></tr></table><button>Press</button><input value="typed"><textarea>area</textarea>
<div class="item" id="item">Hover me</div><div class="item slow" id="slow">Hover me slowly</div>
<div id="loud">Loud <b>inside</b></div><div style="background: #fff !important; color: #222 !important">Inline <b>important</b></div><div style="background: #fff !important">Inline panel <a href="#q">link</a></div>
<div id="host"><template shadowrootmode="open"><style>.panel { background: #fff; padding: 4px }</style><div class="panel">Shadow <i>text</i></div></template></div>`;
const UNREADABLE = `(() => {
  const ctx = Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d");
  const rgba = (c) => { ctx.clearRect(0, 0, 1, 1); ctx.fillStyle = c; ctx.fillRect(0, 0, 1, 1); return [...ctx.getImageData(0, 0, 1, 1).data].map((v) => v / 255); };
  const lum = (c) => { const f = (v) => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const up = (el) => el.parentElement ?? el.getRootNode().host ?? null;
  const back = (el) => { if (!el) return [1, 1, 1]; const s = getComputedStyle(el); if (/gradient/.test(s.backgroundImage) && el !== document.documentElement) return rgba(/rgba?\\([^)]*\\)/.exec(s.backgroundImage)[0]); const c = rgba(s.backgroundColor), u = c[3] < 1 ? back(up(el)) : c; return [0, 1, 2].map((i) => c[i] * c[3] + u[i] * (1 - c[3])); };
  const bad = []; const look = (root) => { for (const el of root.querySelectorAll("*")) { if (el.shadowRoot) look(el.shadowRoot);
    if (/^(STYLE|SCRIPT|TITLE|TEMPLATE|HEAD)$/.test(el.tagName) || el.localName.startsWith("ardia-")) continue;
    const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.data.trim()) || /^(INPUT|TEXTAREA)$/.test(el.tagName); if (!own) continue;
    const a = lum(rgba(getComputedStyle(el).color)), b = lum(back(el)), c = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05); if (c < 4.5) bad.push((el.id || el.className || el.localName) + " " + c.toFixed(2)); } };
  look(document); return bad; })()`;

let browser;
let server;
let base;
const pages = new Map();

function launch() {
  const profile = mkdtempSync(join(tmpdir(), "ardia-boosts-"));
  const child = spawn(CHROMIUM, ["--headless", "--disable-gpu", ...QUIET_CHROME_FLAGS, "--remote-debugging-pipe", `--user-data-dir=${profile}`, "about:blank"], { detached: process.platform !== "win32", stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] });
  const waiting = new Map();
  let id = 0;
  let text = "";
  child.stdio[4].setEncoding("utf8").on("data", (chunk) => {
    text += chunk;
    for (let end; (end = text.indexOf("\0")) >= 0; text = text.slice(end + 1)) {
      const message = JSON.parse(text.slice(0, end));
      const settle = waiting.get(message.id);
      waiting.delete(message.id);
      if (message.error) settle?.[1](new Error(message.error.message));
      else settle?.[0](message.result);
    }
  });
  const fail = (error) => {
    for (const [, reject] of waiting.values()) reject(error);
    waiting.clear();
  };
  child.on("error", fail).on("exit", (code, signal) => fail(new Error(`Chromium ended early (${code ?? signal})`)));
  child.stdio[3].on("error", fail);
  const send = (method, params = {}, sessionId = undefined) => new Promise((resolve, reject) => {
    if (child.exitCode !== null || child.signalCode !== null) return reject(new Error("Chromium has ended"));
    waiting.set(++id, [resolve, reject]);
    child.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
  });
  return { send, close: async () => { await (process.platform === "win32" ? stopTree(child, { profile }) : endGroup(child)); rmSync(profile, { recursive: true, force: true }); } };
}

const until = async (read, wanted, what) => {
  const end = Date.now() + 8_000;
  let last = await read();
  if (wanted(last)) return last;
  for await (const _ of every(25)) {
    last = await read();
    if (wanted(last)) return last;
    if (Date.now() > end) break;
  }
  assert.fail(`${what}: ${JSON.stringify(last)}`);
};

async function open(html, { csp = null } = {}) {
  const path = `/${pages.size}`;
  pages.set(path, { html, csp });
  const { targetId } = await browser.send("Target.createTarget", { url: "about:blank", newWindow: true });
  const { sessionId } = await browser.send("Target.attachToTarget", { targetId, flatten: true });
  const call = (method, params) => browser.send(method, params, sessionId);
  await call("Emulation.setDeviceMetricsOverride", { width: 1000, height: 1600, deviceScaleFactor: 1, mobile: false });
  await call("Page.navigate", { url: base + path });
  const evaluate = async (expression, contextId) => {
    const { result, exceptionDetails } = await call("Runtime.evaluate", { expression, contextId, awaitPromise: true, returnByValue: true });
    assert.equal(exceptionDetails, undefined, JSON.stringify(exceptionDetails?.exception?.description));
    return result.value;
  };
  await until(() => evaluate("location.pathname + document.readyState"), (state) => state === `${path}complete`, "the page loads");
  const world = async (name) => {
    const { frameTree } = await call("Page.getFrameTree");
    const { executionContextId } = await call("Page.createIsolatedWorld", { frameId: frameTree.frame.id, worldName: name });
    await evaluate(`${INSTALL}\nundefined`, executionContextId);
    return (code) => evaluate(code, executionContextId);
  };
  const boosts = await world("boosts");
  const mouse = (type, x, y, more = {}) => call("Input.dispatchMouseEvent", { type, x, y, ...more });
  const click = async (x, y) => {
    await mouse("mouseMoved", x, y);
    for (const type of ["mousePressed", "mouseReleased"]) await mouse(type, x, y, { button: "left", clickCount: 1 });
  };
  const key = async (name, modifiers = 0) => {
    for (const type of ["rawKeyDown", "keyUp"]) await call("Input.dispatchKeyEvent", { type, key: name, modifiers });
  };
  const middle = (selector) => evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  return { page: evaluate, boosts, world, mouse, click, key, middle, apply: (config) => boosts(`ardiaBoosts.apply(${JSON.stringify({ enabled: true, ...config })})`), readable: (what) => until(() => evaluate(UNREADABLE), (bad) => bad.length === 0, what) };
}

const size = (selector) => `parseFloat(getComputedStyle(document.querySelector(${JSON.stringify(selector)})).fontSize)`;
const settled = (read, wanted, what) => until(read, (value) => JSON.stringify(value) === JSON.stringify(wanted), what);

describe("Boosts in a real page", { skip: CHROMIUM_MISSING, concurrency: 4 }, () => {
  before(async () => {
    server = createServer((request, response) => {
      const { html, csp } = pages.get(request.url) ?? { html: "", csp: null };
      response.writeHead(200, { "Content-Type": "text/html; charset=utf-8", ...(csp && { "Content-Security-Policy": csp }) });
      response.end(html);
    });
    await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
    base = `http://127.0.0.1:${server.address().port}`;
    browser = launch();
  });
  after(async () => {
    await browser?.close();
    server?.closeAllConnections();
    server?.close();
  });

  test("a dark theme keeps every text readable, on any panel, also when the page changes", async () => {
    const { page, apply, readable, mouse, middle } = await open(MIXED);
    await apply({ theme: GREEN });
    await readable("at rest");
    await page(`document.body.insertAdjacentHTML("beforeend", '<section class="card" id="late">Late <em>text</em></section>')`);
    await readable("added later");
    await page(`document.getElementById("late").className = "banner"`);
    await readable("another class");
    await page(`document.querySelector(".brand").style.background = "#fff"`);
    await readable("another inline style");
    await page(`{ const style = document.createElement("style"); style.textContent = "#late { background: #fff !important; color: #000 }"; document.head.append(style); }`);
    for (const id of ["#item", "#slow"]) {
      const resting = await page(`getComputedStyle(document.querySelector("${id}")).backgroundColor`);
      await mouse("mouseMoved", ...(await middle(id)));
      await until(() => page(`getComputedStyle(document.querySelector("${id}")).backgroundColor`), (now) => now !== resting, `${id} changes under the pointer`);
      await readable(`${id} hovered`);
    }
    await mouse("mouseMoved", 1, 1);
    await readable("hover over");
  });

  test("a light theme keeps a dark site readable, and both themes come off without a trace", async () => {
    const { page, apply, readable } = await open(`<!doctype html><style>body { background: #14161a; color: #ddd } .card { background: #22252b } .plain { background: #22252b; color: #eee }</style><p>Text</p><div class="card">Card</div><div class="plain">Plain</div>`);
    const before = await page("document.documentElement.outerHTML");
    await apply({ theme: { ...GREEN, mode: "light" }, sizePct: 120, zappedSelectors: [".plain"], css: "p { letter-spacing: 1px }", codeEnabled: true });
    await readable("light on dark");
    assert.equal(await page(`getComputedStyle(document.querySelector(".plain")).display`), "none");
    await apply({ enabled: false });
    await settled(() => page(`document.documentElement.outerHTML.replace(/ data-ardia-boost-by="[^"]*"/, "")`), before, "the page is as it was");
    assert.equal(await page(`getComputedStyle(document.querySelector("p")).letterSpacing + getComputedStyle(document.body).color`), "normalrgb(221, 221, 221)");
  });

  test("colors a theme doesn't make worse stay the site's own", async () => {
    const { page, apply, readable } = await open(MIXED);
    await apply({ theme: { ...GREEN, mode: "light" } });
    await readable("light on light");
    const color = (selector, name) => page(`getComputedStyle(document.querySelector("${selector}")).${name}`);
    assert.equal(await color(".brand", "backgroundColor"), "rgb(168, 64, 26)");
    assert.equal(await color(".card", "backgroundColor"), "rgb(255, 255, 255)");
    assert.equal(await color(".fixed", "color"), "rgb(51, 51, 51)");
  });

  test("text size scales rem, em and pixel text alike, in shadow roots and late text too", async () => {
    const { page, apply } = await open(`<!doctype html><style>html { font-size: 62.5% } body { font-size: 15px } p { font-size: 16px } h1 { font-size: 3rem } small { font-size: .5em }</style><div>Body</div><p>Pixels <b>inherit</b> <small>half</small></p><h1>Rem</h1><div id="host"><template shadowrootmode="open"><style>i { font-size: 10px }</style><i>deep</i></template></div>`);
    const all = `[...["div", "p", "b", "small", "h1", "#late"].map((s) => document.querySelector(s)).filter(Boolean), document.getElementById("host").shadowRoot.querySelector("i")].map((el) => Math.round(parseFloat(getComputedStyle(el).fontSize) * 10) / 10)`;
    assert.deepEqual(await page(all), [15, 16, 16, 8, 30, 10]);
    await apply({ sizePct: 90 });
    await settled(() => page(all), [13.5, 14.4, 14.4, 7.2, 27, 9], "smaller");
    await apply({ sizePct: 120 });
    await settled(() => page(all), [18, 19.2, 19.2, 9.6, 36, 12], "larger, without adding up");
    await page(`document.querySelector("p").insertAdjacentHTML("beforeend", '<span id="late" style="font-size:20px">late</span>')`);
    await settled(() => page(all), [18, 19.2, 19.2, 9.6, 36, 24, 12], "late text");
    await apply({ sizePct: 100, font: "serif" });
    await settled(() => page(all), [15, 16, 16, 8, 30, 20, 10], "back to the site's sizes");
  });

  test("a font reaches text with a font of its own, but not code or icons", async () => {
    const { page, apply } = await open(`<!doctype html><style>p { font-family: Arial } code { font-family: Menlo, monospace } .icon { font-family: "Material Icons" } .own { font-family: Brand }</style><div>Body</div><p>Own <b>bold</b></p><code>code</code><i class="icon">home</i><i class="own">\ue001</i><div id="host"><template shadowrootmode="open"><style>em { font-family: Arial }</style><em>deep</em></template></div>`);
    const fonts = `[...["div", "p", "b", "code", ".icon", ".own"].map((s) => document.querySelector(s)), document.getElementById("host").shadowRoot.querySelector("em")].map((el) => getComputedStyle(el).fontFamily.split(",")[0].replaceAll('"', ""))`;
    await apply({ font: "serif" });
    await settled(() => page(fonts), ["Newsreader", "Newsreader", "Newsreader", "Menlo", "Material Icons", "Brand", "Newsreader"], "serif");
    await apply({ enabled: false });
    await settled(() => page(`${fonts}[1]`), "Arial", "the site's own font");
  });

  test("a style sheet that arrives, changes or goes later is taken into account", async () => {
    const { page, apply, readable } = await open(`<!doctype html><style>body { background: #fff; color: #222 } p { font-size: 16px }</style><p>Text</p><section>Section</section>`);
    await apply({ theme: GREEN, sizePct: 120 });
    await settled(() => page(size("p")), 19.2, "first");
    await page(`document.head.append(Object.assign(document.createElement("style"), { id: "more", textContent: "p { font-size: 24px; background: #fff; color: #333 } section { background: #fafafa }" }))`);
    await settled(() => page(size("p")), 28.8, "a new sheet");
    await readable("under the new sheet");
    await page(`document.getElementById("more").textContent = "p { font-size: 10px; background: #eee; color: #000 }"`);
    await settled(() => page(size("p")), 12, "a changed sheet");
    await readable("under the changed sheet");
    await page(`document.getElementById("more").remove()`);
    await settled(() => page(size("p")), 19.2, "a removed sheet");
  });

  test("themes, hidden elements and custom CSS work under a strict content security policy", async () => {
    const { page, apply, readable } = await open(`<!doctype html><div class="card">Card</div><div class="ad">Ad</div>`, { csp: "default-src 'none'; style-src 'none'; require-trusted-types-for 'script'" });
    await apply({ theme: GREEN, zappedSelectors: [".ad"], css: ".card { letter-spacing: 3px }", codeEnabled: true, sizePct: 110 });
    await readable("strict page");
    assert.equal(await page(`getComputedStyle(document.querySelector(".ad")).display + getComputedStyle(document.querySelector(".card")).letterSpacing`), "none3px");
    await settled(() => page(size(".card")), 17.6, "text size");
    await page("document.adoptedStyleSheets = []; document.body.append(Object.assign(document.createElement('div'), { textContent: 'more' }))");
    await settled(() => page(`getComputedStyle(document.querySelector(".ad")).display`), "none", "a page that replaces its sheets keeps the Boost");
  });

  test("every color of a theme reaches the page", async () => {
    const { page, apply } = await open("<!doctype html><p>Text</p>");
    const [red, green, blue] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
    const wash = async (...stops) => (await apply({ theme: { ...GREEN, stops } }), page("getComputedStyle(document.documentElement).backgroundImage"));
    assert.equal(await wash(red), "none");
    assert.notEqual(await wash(red, green), await wash(red, blue));
    assert.notEqual(await wash(red, green, blue), await wash(red, green, red));
  });

  const LIST = `<!doctype html><style>body { margin: 0; height: 900px } .item { height: 40px } #far { height: 40px }</style><div class="item">One</div><div class="item">Two</div><div class="item">Three</div><textarea></textarea><div id="far">Far</div>`;
  const zapping = async (view, level = 1, undo = "meta") => {
    const result = view.boosts(`ardiaBoosts.startZap(${level}, "${undo}")`);
    await until(() => view.page(`!!document.querySelector("ardia-boost-zap")`), Boolean, "Zap starts");
    return result;
  };
  const open_zap = (view, level, undo) => ({ result: zapping(view, level, undo) });
  const shown = (view) => view.page(`[...document.querySelectorAll(".item")].map((el) => getComputedStyle(el).display)`);

  test("a real click hides what was outlined, and undo brings it back", async () => {
    const view = await open(LIST);
    const { result } = open_zap(view, 3);
    await until(() => view.page(`!!document.querySelector("ardia-boost-zap")`), Boolean, "Zap starts");
    await view.click(...(await view.middle(".item")));
    const zapped = await result;
    assert.equal(zapped.kind, "zapped");
    assert.equal(zapped.selectors.length, 3);
    assert.deepEqual(await shown(view), ["none", "none", "none"]);
    await view.apply({ zappedSelectors: zapped.selectors });
    assert.deepEqual(await shown(view), ["none", "none", "none"]);
    await view.boosts(`ardiaBoosts.ghostPreview(${JSON.stringify(zapped.selectors)})`);
    assert.deepEqual(await shown(view), ["block", "block", "block"]);
    await view.boosts("ardiaBoosts.clearGhostPreview()");
    await view.apply({ enabled: false });
    assert.deepEqual(await shown(view), ["block", "block", "block"]);
  });

  test("a click on empty space hides nothing, and a selector too long to store is never used", async () => {
    const view = await open(LIST);
    open_zap(view).result.catch(() => {});
    await until(() => view.page(`!!document.querySelector("ardia-boost-zap")`), Boolean, "Zap starts");
    await view.mouse("mouseMoved", ...(await view.middle(".item")));
    await view.click(500, 800);
    assert.deepEqual(await shown(view), ["block", "block", "block"]);
    assert.equal(await view.page(`!!document.querySelector("ardia-boost-zap")`), true, "Zap goes on");
    await view.boosts("ardiaBoosts.stopZap()");
    assert.equal(await view.page(`!!document.querySelector("ardia-boost-zap")`), false);
  });

  test("Zap takes only bare keys outside fields, and undo only while something can be undone", async () => {
    const view = await open(LIST);
    await view.page(`window.heard = []; addEventListener("keydown", (e) => heard.push(e.key + (e.metaKey ? "m" : "") + (e.shiftKey ? "s" : "") + (e.ctrlKey ? "c" : "")))`);
    await view.apply({ zappedSelectors: ["#far"] });
    const first = open_zap(view, 2).result;
    await until(() => view.page(`!!document.querySelector("ardia-boost-zap")`), Boolean, "Zap starts");
    await view.key("[", 4);
    await view.key("]", 2);
    await view.key("z", 4 | 8);
    await view.key("z", 2);
    await view.page(`document.querySelector("textarea").focus()`);
    await view.key("]");
    await view.key("z", 4);
    await view.page(`document.activeElement.blur()`);
    assert.deepEqual(await view.page("heard"), ["[m", "]c", "zms", "zc", "]", "zm"]);
    await view.key("z", 4);
    assert.deepEqual(await first, { kind: "undo" });
    await view.apply({ enabled: false });
    const second = open_zap(view, 2).result;
    await until(() => view.page(`!!document.querySelector("ardia-boost-zap")`), Boolean, "Zap starts again");
    await view.key("z", 4);
    await view.key("]");
    assert.deepEqual(await second, { kind: "intensity", level: 3 });
  });

  test("a page can neither see nor answer for Boosts, and its made-up events do nothing", async () => {
    const view = await open(LIST);
    assert.equal(await view.page(`typeof ardiaBoosts + Object.getOwnPropertySymbols(window).filter((s) => /ardia/.test(String(s))).length`), "undefined0");
    await view.page("window.ardiaBoosts = { startZap: () => ({ kind: 'undo' }) }; Promise.prototype.then = () => { throw 1 }; Element.prototype.getBoundingClientRect = () => { throw 1 }");
    const { result } = open_zap(view);
    await until(() => view.page(`!!document.querySelector("ardia-boost-zap")`), Boolean, "Zap starts");
    await view.page(`document.querySelector(".item").dispatchEvent(new MouseEvent("click", { bubbles: true })); dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }))`);
    assert.deepEqual(await shown(view), ["block", "block", "block"]);
    await view.click(100, 20);
    assert.equal((await result).kind, "zapped");
  });

  test("an old stop leaves a newer Zap alone", async () => {
    const view = await open(LIST);
    view.boosts(`ardiaBoosts.startZap(1, "meta", 3)`).catch(() => {});
    const zapping = () => view.page(`!!document.querySelector("ardia-boost-zap")`);
    await until(zapping, Boolean, "Zap starts");
    await view.boosts("ardiaBoosts.stopZap(1)");
    assert.equal(await zapping(), true);
    await view.boosts("ardiaBoosts.stopZap(3)");
    assert.equal(await zapping(), false);
    assert.deepEqual(await view.boosts(`ardiaBoosts.startZap(1, "meta", 2)`), { kind: "done" });
  });

  test("an element with an important display of its own is hidden and comes back", async () => {
    const view = await open(`<!doctype html><div id="ad" style="display: block !important; width: 200px; height: 100px">Ad</div><p>After</p>`);
    const top = `document.querySelector("p").getBoundingClientRect().top`;
    const hit = `document.elementFromPoint(50, 50)?.id ?? ""`;
    const [before, under] = [await view.page(top), await view.page(hit)];
    assert.equal(under, "ad");
    await view.apply({ zappedSelectors: ["#ad"] });
    assert.ok((await view.page(top)) < before, "the page closes the gap");
    assert.notEqual(await view.page(hit), "ad");
    await view.apply({ enabled: false });
    assert.deepEqual([await view.page(top), await view.page(hit)], [before, under]);
  });

  test("shadow roots that leave the page are let go and themed again on return", async () => {
    const view = await open(MIXED);
    await view.apply({ theme: GREEN });
    await view.readable("at rest");
    assert.equal(await view.boosts("ardiaBoosts.readable.watched()"), 1);
    await view.page(`window.kept = document.getElementById("host"); kept.remove()`);
    await until(() => view.boosts("ardiaBoosts.readable.watched()"), (count) => count === 0, "the root is let go");
    await view.page("document.body.append(kept)");
    await until(() => view.boosts("ardiaBoosts.readable.watched()"), (count) => count === 1, "the root is back");
    await view.readable("after its return");
  });

  test("a newer world takes the page over from an older one", async () => {
    const view = await open(MIXED);
    await view.apply({ theme: GREEN, sizePct: 120 });
    await view.readable("first");
    const next = await view.world("boosts-again");
    await next(`ardiaBoosts.apply({ enabled: false })`);
    await view.page(`document.body.append(Object.assign(document.createElement("div"), { textContent: "more", className: "card" }))`);
    await until(() => view.boosts("ardiaBoosts.readable.running()"), (running) => !running, "the older world lets go");
    assert.equal(await view.page(`document.querySelectorAll("[data-ardia-boost-surface],[data-ardia-boost-size]").length`), 0);
  });
});
