import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

const INSTALL = readFileSync(new URL("./page_translator.js", import.meta.url), "utf8");
const TOKEN = "t-1";

function playwrightChromes() {
  const out = [];
  for (const cache of [join(homedir(), "Library/Caches/ms-playwright"), join(homedir(), ".cache/ms-playwright")]) {
    if (!existsSync(cache)) continue;
    for (const dir of readdirSync(cache).sort().reverse()) {
      out.push(join(cache, dir, "chrome-headless-shell-mac-arm64", "chrome-headless-shell"));
      out.push(join(cache, dir, "chrome-headless-shell-linux64", "chrome-headless-shell"));
      out.push(join(cache, dir, "chrome-mac", "Chromium.app", "Contents", "MacOS", "Chromium"));
      out.push(join(cache, dir, "chrome-linux", "chrome"));
    }
  }
  return out;
}

function findChrome() {
  return [
    process.env.ARDIA_TEST_CHROMIUM,
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ...playwrightChromes(),
  ].find((path) => path && existsSync(path));
}

class Browser {
  static async launch(path) {
    const profile = mkdtempSync(join(tmpdir(), "ardia-translate-"));
    const child = spawn(path, ["--headless=new", "--no-sandbox", "--disable-gpu", "--no-first-run", "--no-default-browser-check", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
    const url = await new Promise((resolve, reject) => {
      let seen = "";
      const timer = setTimeout(() => reject(new Error(`Chrome didn't open DevTools:\n${seen}`)), 30000);
      child.stderr.on("data", (chunk) => {
        seen += chunk;
        const found = seen.match(/DevTools listening on (ws:\/\/\S+)/);
        if (found) {
          clearTimeout(timer);
          resolve(found[1]);
        }
      });
      child.on("exit", (code) => reject(new Error(`Chrome exited (${code}):\n${seen}`)));
    });
    const socket = new WebSocket(url);
    await new Promise((resolve, reject) => {
      socket.onopen = resolve;
      socket.onerror = reject;
    });
    return new Browser(child, socket, profile);
  }

  constructor(child, socket, profile) {
    this.child = child;
    this.socket = socket;
    this.profile = profile;
    this.seq = 0;
    this.waiting = new Map();
    socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      const waiter = this.waiting.get(message.id);
      if (!waiter) return;
      this.waiting.delete(message.id);
      if (message.error) waiter.reject(new Error(message.error.message));
      else waiter.resolve(message.result);
    };
  }

  send(method, params = {}, sessionId) {
    const id = ++this.seq;
    this.socket.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
  }

  async page(html) {
    const { targetId } = await this.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await this.send("Target.attachToTarget", { targetId, flatten: true });
    const page = new Page(this, sessionId);
    await this.send("Emulation.setDeviceMetricsOverride", { width: 1000, height: 700, deviceScaleFactor: 1, mobile: false }, sessionId);
    await page.eval(`document.open(); document.write(${JSON.stringify(html)}); document.close(); true`);
    await page.frames();
    return page;
  }

  close() {
    this.socket.close();
    this.child.kill("SIGKILL");
    rmSync(this.profile, { recursive: true, force: true });
  }
}

class Page {
  constructor(browser, sessionId) {
    this.browser = browser;
    this.sessionId = sessionId;
  }

  async eval(expression) {
    const answer = await this.browser.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }, this.sessionId);
    if (answer.exceptionDetails) throw new Error(answer.exceptionDetails.exception?.description ?? answer.exceptionDetails.text);
    return answer.result.value;
  }

  async call(op, ...args) {
    const text = await this.eval(`(() => {\n${INSTALL}\nreturn JSON.stringify(window[Symbol.for("ardia.translator")].${op}(...${JSON.stringify(args)}));\n})()`);
    return JSON.parse(text);
  }

  frames() {
    return this.eval("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))");
  }

  async batch(max = 24, maxChars = 600, screen = false) {
    const batch = await this.call("next", TOKEN, max, maxChars, screen);
    const results = batch.passages.flatMap(([, pieces]) => pieces.map(([id, text]) => [id, `EN:${text}`]));
    await this.call("apply", TOKEN, results);
    return batch;
  }

  async drain(screen = false) {
    const passages = [];
    for (let round = 0; round < 500; round++) {
      const batch = await this.batch(24, 600, screen);
      passages.push(...batch.passages.map(([, pieces]) => pieces.map(([, text]) => text)));
      if (!batch.more) return passages;
    }
    throw new Error("the page never ran out of passages");
  }

  untranslated() {
    return this.eval(`(() => {
      const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      const left = [];
      for (let n = w.nextNode(); n; n = w.nextNode()) if (/\\p{L}/u.test(n.nodeValue) && !n.nodeValue.trim().startsWith("EN:")) left.push(n.nodeValue.trim());
      return left;
    })()`);
  }
}

const SECTIONS = 40;
const LONG_PAGE = `<!doctype html><html lang="es"><head><style>body{margin:0;font:16px/1.4 sans-serif}header{display:flex;gap:12px;height:40px}p{margin:0 0 320px}</style></head><body>
<div style="position:absolute;top:820px;left:600px">Justo debajo de la pantalla</div>
<header><a href="#">Inicio</a><a href="#">Guías</a></header>
<nav hidden><a href="#">Menú escondido</a></nav>
<main>${Array.from({ length: SECTIONS }, (_, i) => `<p id="p${i}">Párrafo número ${i} con <a href="#">un enlace</a> dentro.</p>`).join("")}
<div style="display:flex">Publicado por <a href="#">usuario</a> hace tres horas</div>
<div style="display:flex;gap:4px"><span>Escrito por</span> <a href="#">autora</a> <span>hace dos días</span></div>
<h2><span style="display:block">Datos para enriquecer</span> <span style="display:block">tu negocio</span></h2>
<p><span style="float:left">E</span>ra una vez un pueblo pequeño.</p>
<div id="clock" hidden>Faltan diez segundos</div></main></body></html>`;

const at = (passages, needle) => passages.findIndex((pieces) => pieces.join("").includes(needle));

let browser = null;
const chrome = findChrome();

before(async () => {
  if (!chrome) {
    assert.ok(!process.env.CI, "CI needs Chrome or Chromium for the page translation script tests (set ARDIA_TEST_CHROMIUM)");
    return;
  }
  browser = await Browser.launch(chrome);
});

after(() => browser?.close());

const pageTest = (name, body) =>
  test(name, async () => {
    if (!browser) return console.log(`no Chrome or Chromium here, so "${name}" didn't run`);
    await body(await browser.page(LONG_PAGE));
  });

pageTest("the first pass stops at the screen and the next pass takes the whole page", async (page) => {
  assert.equal(await page.call("start", TOKEN), true);
  const first = await page.batch(24, 60, true);
  assert.ok(first.more);
  const onScreen = [...first.passages.map(([, pieces]) => pieces.map(([, text]) => text)), ...(await page.drain(true))];
  assert.ok(at(onScreen, "número 0 ") >= 0);
  assert.equal(at(onScreen, "número 5 "), -1, "the first pass leaves what's off screen for the next one");
  assert.ok(at(onScreen, "Justo debajo") > at(onScreen, "número 1 "), "text just below the screen comes after everything on it");
  assert.ok((await page.untranslated()).some((text) => text.includes("número 39")));
  const rest = await page.call("next", TOKEN, 24, 60, false);
  assert.ok(rest.total >= SECTIONS + 4, "every block on the page is queued from the start");
  await page.call("apply", TOKEN, rest.passages.flatMap(([, pieces]) => pieces.map(([id, text]) => [id, `EN:${text}`])));
  await page.drain();
  assert.deepEqual(await page.untranslated(), []);
});

pageTest("what's on screen goes first and what's above it goes last, nearest first", async (page) => {
  await page.eval(`scrollTo(0, document.getElementById("p20").offsetTop); true`);
  await page.frames();
  await page.call("start", TOKEN);
  const passages = await page.drain();
  assert.ok(at(passages, "número 20 ") < at(passages, "número 25 "));
  assert.ok(at(passages, "número 39 ") < at(passages, "número 19 "));
  assert.ok(at(passages, "número 19 ") < at(passages, "número 0 "));
  assert.ok(at(passages, "número 0 ") < at(passages, "Inicio"));
  assert.deepEqual(passages.slice(-2).map((pieces) => pieces.join("")), ["Menú escondido", "Faltan diez segundos"], "hidden text waits until everything shown is done");
  assert.deepEqual(await page.untranslated(), []);
});

pageTest("a block scrolled into view jumps ahead of the rest of the page", async (page) => {
  await page.call("start", TOKEN);
  await page.batch(2);
  await page.eval(`scrollTo(0, document.getElementById("p33").offsetTop); true`);
  await page.frames();
  const next = await page.batch(1);
  assert.match(next.passages[0][1].map(([, text]) => text).join(""), /número 33 /);
});

pageTest("inline links, flex rows, block spans and drop caps stay in their sentence", async (page) => {
  await page.call("start", TOKEN);
  const passages = await page.drain();
  assert.deepEqual(passages[at(passages, "Escrito por")], ["Escrito por", " autora", " hace dos días"]);
  assert.deepEqual(passages[at(passages, "tu negocio")], ["Datos para enriquecer", " tu negocio"]);
  assert.deepEqual(passages[at(passages, "Publicado por")], ["Publicado por ", "usuario", " hace tres horas"], "a link in a flex row stays in its sentence");
  assert.deepEqual(passages[at(passages, "pueblo pequeño")], ["E", "ra una vez un pueblo pequeño."], "a drop cap stays in its sentence");
  assert.deepEqual(passages[at(passages, "número 7 ")], ["Párrafo número 7 con ", "un enlace", " dentro."]);
  assert.equal(await page.eval(`document.getElementById("p7").innerHTML`), 'EN:Párrafo número 7 con <a href="#">EN:un enlace</a> EN: dentro.');
});

pageTest("show original puts every block back, and text added while translating is translated too", async (page) => {
  const original = await page.eval("document.body.innerHTML");
  await page.call("start", TOKEN);
  await page.batch();
  await page.eval(`document.querySelector("main").insertAdjacentHTML("afterbegin", "<p id='late'>Texto nuevo arriba.</p>"); true`);
  const passages = await page.drain();
  assert.ok(at(passages, "Texto nuevo arriba.") >= 0);
  assert.deepEqual(await page.untranslated(), []);
  await page.eval(`document.getElementById("late").remove(); true`);
  assert.equal(await page.call("revert"), true);
  assert.equal(await page.eval("document.body.innerHTML"), original);
  assert.equal((await page.call("next", TOKEN, 24, 600)).gone, true);
});

pageTest("text that keeps changing off screen or hidden waits until it comes into view", async (page) => {
  await page.call("start", TOKEN);
  await page.drain();
  assert.deepEqual(await page.untranslated(), []);
  await page.eval(`document.getElementById("clock").textContent = "Faltan nueve segundos"; document.getElementById("p30").firstChild.nodeValue = "Párrafo cambiado treinta con "; true`);
  await page.frames();
  assert.deepEqual((await page.drain()).flat(), [], "a hidden countdown or a changed paragraph far below costs no model call");
  await page.eval(`scrollTo(0, document.getElementById("p30").offsetTop); document.getElementById("clock").hidden = false; true`);
  await page.frames();
  const shown = await page.drain();
  assert.ok(at(shown, "Párrafo cambiado treinta") >= 0);
  await page.eval(`scrollTo(0, document.body.scrollHeight); true`);
  await page.frames();
  assert.ok(at(await page.drain(), "Faltan nueve segundos") >= 0);
  assert.deepEqual(await page.untranslated(), []);
});
