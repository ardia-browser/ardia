import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";
import { QUIET_CHROME_FLAGS } from "../../../../engine/tests/headless-dom.mjs";
import { CHROMIUM, CHROMIUM_MISSING } from "../../../../scripts/lib/test-chromium.mjs";

const COLLECTOR = readFileSync(new URL("./collector.js", import.meta.url), "utf8");
const CALL_MS = 15000;
const ask = (ms, deletions) => `(() => {\n${COLLECTOR}\nreturn globalThis[Symbol.for("ardia.historyIndex")].next(${ms}, ${deletions}).then(JSON.stringify);\n})()`;

const TWEET = (n, text) => `
  <article role="article"><div><a href="/jane${n}"><span>Jane ${n}</span></a> <a href="/jane${n}">@jane${n}</a>
  <a href="/jane${n}/status/${n}"><time datetime="2027-01-02">3h</time></a></div>
  <div><span>${text}</span></div><div role="group"><button>12</button><button>Like</button><a href="/jane${n}/status/${n}/analytics">1.2K</a></div></article>`;

const PAGES = {
  "/plain": `<title>Plain</title><nav><a href="/about">About us</a></nav><main><h1>Qu<b>ant</b>um notes</h1><p>Open text</p>
    <div hidden>hidden words</div><div aria-hidden="true">decorative words</div><textarea>drafted words</textarea>
    <div contenteditable>unsent words</div><script>var scripted = "scripted words"</script><svg><text>vector words</text></svg></main>`,
  "/unseen": `<title>Unseen</title><style>.gone{display:none}.faint{visibility:hidden}</style><p>seen words</p><div class="gone"><p>paywalled words</p></div>
    <div class="faint">invisible words<b style="visibility:visible">shown again</b></div><details><summary>More</summary><p>folded words</p></details>
    <button onclick="document.querySelector('.gone').className=''">open</button>`,
  "/login": `<title>Login</title><p>account words</p><form><input type="password" value="hunter2"></form>`,
  "/shadow-login": `<title>Login</title><p>account words</p><div><template shadowrootmode="open"><input type="password"></template></div>`,
  "/hidden-login": `<title>Login</title><p>account words</p><div hidden><x-form><template shadowrootmode="open"><div><x-field><template shadowrootmode="open"><input autocomplete="cc-number"></template></x-field></div></template></x-form></div>`,
  "/framed-login": `<title>Login</title><p>account words</p><iframe srcdoc="<input type=password>"></iframe>`,
  "/framed-shadow": `<title>Login</title><p>account words</p><iframe srcdoc="<div><template shadowrootmode=open><input type=password></template></div>"></iframe>`,
  "/later": `<title>Later</title><style>.gone{display:none}</style><p>first words</p><div class="gone" id="a"><p>panel words</p></div><div hidden id="b"><p>drawer words</p></div>
    <div id="host" contenteditable><template shadowrootmode="open"><p>draft</p></template></div><div id="c" style="display:none"></div><p id="d">cleared words</p>`,
  "/untitled": `<p>private sentence</p>`,
  "/framed-card": `<title>Checkout</title><p>order words</p><iframe allow="payment *" src="about:blank"></iframe>`,
  "/card-helper": `<title>Shop</title><p>shop words</p><iframe allow="payment *" src="about:blank" style="display:none"></iframe>`,
  "/edited": `<title>Edited</title><p id="p">Hello <b>world</b> and <i>goodbye</i></p><p>Account: <span id="s">private value</span></p>`,
  "/shadow": `<title>Shadow</title><my-card>light words<template shadowrootmode="open"><p>shadow words</p><slot></slot></template></my-card>`,
  "/spa": `<title>Inbox</title><div id="app">inbox messages</div>`,
  "/stream": `<title>Stream</title><div id="out">The</div>`,
  "/ticker": `<title>Ticker</title><p>steady words</p><b id="n">0</b>`,
  "/minified": `<title>Bundle</title><pre id="x"></pre><p>readable words</p>`,
  "/virtual": `<title>Virtual</title><div id="box" style="height:200px;overflow:auto"><div style="height:60000px;position:relative" id="rows"></div></div>`,
  "/home": `<title>Home</title><h2>Timeline heading</h2><div id="feed"></div>`,
  "/blog/post": `<title>Post</title><article><h1><a href="/blog/post">My post</a></h1><p>essay words <a href="https://example.com/post">link text</a> <a href="javascript:void 0">script link</a> <a href="#top">jump link</a></p></article>`,
  "/big": `<title>Big</title><div id="big"></div>`,
};

let chrome, profile, socket, server, origin;
let sequence = 0;
const waiting = new Map();

const call = (method, params = {}, sessionId) =>
  new Promise((resolve, reject) => {
    const id = ++sequence;
    const late = setTimeout(() => reject(new Error(`${method} took over ${CALL_MS} ms`)), CALL_MS);
    waiting.set(id, ({ result, error }) => {
      clearTimeout(late);
      if (error) reject(new Error(`${method}: ${error.message}`));
      else resolve(result);
    });
    socket.send(JSON.stringify({ id, method, params, sessionId }));
  });

async function open(path, slower = 1) {
  const { targetId } = await call("Target.createTarget", { url: "about:blank", newWindow: true });
  const { sessionId } = await call("Target.attachToTarget", { targetId, flatten: true });
  await call("Emulation.setFocusEmulationEnabled", { enabled: true }, sessionId);
  await call("Page.navigate", { url: origin + path }, sessionId);
  const evaluate = async (expression, contextId) => {
    const { result, exceptionDetails } = await call("Runtime.evaluate", { expression, contextId, awaitPromise: true, returnByValue: true }, sessionId);
    assert.equal(exceptionDetails, undefined, exceptionDetails?.exception?.description);
    return result.value;
  };
  await evaluate(`new Promise((ready) => document.readyState === "complete" ? ready() : addEventListener("load", () => ready()))`);
  if (slower > 1) await call("Emulation.setCPUThrottlingRate", { rate: slower }, sessionId);
  const { frameTree } = await call("Page.getFrameTree", {}, sessionId);
  const { executionContextId } = await call("Page.createIsolatedWorld", { frameId: frameTree.frame.id, worldName: "ardia-history-index" }, sessionId);
  const inWorld = (code) => evaluate(code, executionContextId);
  const next = async (ms = 8000, deletions = 0) => JSON.parse(await evaluate(ask(ms, deletions), executionContextId));
  return { run: (code) => evaluate(code), inWorld, next };
}

const words = ({ runs }) => runs.map(([text]) => text).join(" | ");

async function until(tab, done, tries = 6) {
  const seen = { pages: new Map(), items: new Map(), answers: 0 };
  for (let i = 0; i < tries; i++) {
    const { pages = [], items = [] } = await tab.next();
    seen.answers++;
    for (const page of pages) seen.pages.set(page.url.slice(origin.length), page);
    for (const item of items) seen.items.set(item.url.replace(origin, ""), item);
    if (done(seen)) return seen;
  }
  assert.fail(`never settled: ${JSON.stringify([...seen.pages.values(), ...seen.items.values()]).slice(0, 2000)}`);
}

describe("the history index collector", { skip: CHROMIUM_MISSING, concurrency: true }, () => {
  before(async () => {
    server = createServer((request, response) => {
      const page = PAGES[new URL(request.url, "http://x").pathname];
      response.writeHead(page ? 200 : 404, { "content-type": "text/html; charset=utf-8" });
      response.end(`<!doctype html><body>${page ?? "missing words"}</body>`);
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    origin = `http://127.0.0.1:${server.address().port}`;
    profile = mkdtempSync(join(tmpdir(), "ardia-collector-"));
    chrome = spawn(CHROMIUM, ["--headless=new", "--no-sandbox", "--disable-gpu", ...QUIET_CHROME_FLAGS, "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
    const url = await new Promise((resolve, reject) => {
      let log = "";
      chrome.stderr.on("data", (data) => {
        log += data;
        const found = /ws:\/\/\S+/.exec(log);
        if (found) resolve(found[0]);
      });
      chrome.once("close", () => reject(new Error(`Chromium stopped:\n${log}`)));
    });
    socket = new WebSocket(url);
    await new Promise((resolve) => (socket.onopen = resolve));
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      waiting.get(message.id)?.(message);
      waiting.delete(message.id);
    };
  });

  after(async () => {
    socket?.close();
    const gone = new Promise((resolve) => chrome.once("close", resolve));
    chrome.kill("SIGKILL");
    await gone;
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  });

  test("reads visible text once, joins split words and leaves out everything a person typed or can't see", async () => {
    const tab = await open("/plain");
    const { pages } = await tab.next();
    assert.equal(pages.length, 1);
    assert.equal(pages[0].title, "Plain");
    assert.deepEqual(pages[0].runs, [["About us", `${origin}/about`], ["Quantum notes"], ["Open text"]]);
    assert.deepEqual(await tab.next(1500), {});
  });

  test("text that isn't drawn is left out until the person opens it", async () => {
    const tab = await open("/unseen");
    const first = await until(tab, ({ pages }) => pages.has("/unseen"));
    assert.equal(words(first.pages.get("/unseen")), "seen words | shown again | More | open");
    await tab.run(`document.querySelector("button").click(); document.querySelector("details").open = true`);
    await until(tab, ({ pages }) => /paywalled words.*folded words/.test(words(pages.get("/unseen") ?? { runs: [] })));
  });

  for (const path of ["/login", "/shadow-login", "/hidden-login", "/framed-login", "/framed-shadow", "/framed-card", "/missing#/route", "/missing"]) {
    test(`${path} gives nothing away`, async () => {
      const tab = await open(path);
      assert.deepEqual(await tab.next(2500), {});
    });
  }

  test("a sign-in form that goes away lets the page in again", async () => {
    const tab = await open("/login");
    assert.deepEqual(await tab.next(1500), {});
    await tab.run(`document.querySelector("form").remove()`);
    const seen = await until(tab, ({ pages }) => pages.has("/login"));
    assert.equal(words(seen.pages.get("/login")), "account words");
  });

  test("text a page shows without a click is read, and drafts, cleared and never-shown text are not", async () => {
    const tab = await open("/later");
    const first = await until(tab, ({ pages }) => pages.has("/later"));
    assert.equal(words(first.pages.get("/later")), "first words | cleared words");
    await tab.run(`a.className = ""; b.hidden = false; d.firstChild.data = " "; host.shadowRoot.querySelector("p").textContent = "secret draft";
      const post = document.createElement("article"); post.innerHTML = "<h2><a href='/x/status/1'>never shown</a></h2>"; c.append(post); 0`);
    await tab.run(`c.firstChild.remove()`);
    const seen = await until(tab, ({ pages }) => /panel words/.test(words(pages.get("/later") ?? { runs: [] })) && /drawer words/.test(words(pages.get("/later"))));
    assert.equal(words(seen.pages.get("/later")), "first words | panel words | drawer words");
    assert.equal(seen.items.size, 0);
  });

  test("a page that starts asking for a password takes back what it gave, also inside a shadow root added later", async () => {
    const tab = await open("/plain");
    await until(tab, ({ pages }) => pages.has("/plain"));
    await tab.run(`document.querySelector("main").attachShadow; const late = document.querySelector("nav"); late.attachShadow({ mode: "open" }).innerHTML = "<input type=password>"; document.querySelector("p").firstChild.data = "changed text"; 0`);
    const answer = await tab.next();
    assert.deepEqual(answer.revoked, [`${origin}/plain`]);
    assert.deepEqual([answer.pages, answer.items], [[], []]);
    assert.ok(Math.abs(answer.since - Date.now()) < 60000);
    assert.deepEqual(await tab.next(1500), {});
  });

  test("a page taken back after it was left, or whose form came and went, is still taken back", async () => {
    const [left, brief, framed] = await Promise.all([open("/spa"), open("/plain"), open("/plain")]);
    const revoked = async (tab) => {
      for (let i = 0; i < 4; i++) {
        const { revoked } = await tab.next(6000);
        if (revoked) return revoked;
      }
      return [];
    };
    for (const tab of [left, brief, framed]) assert.ok((await tab.next()).pages.length);
    await left.run(`(async () => { const turn = () => new Promise((next) => setTimeout(next, 50));
      app.innerHTML = "<input type=password>"; await turn(); history.pushState({}, "", "/spa/next"); app.innerHTML = "<p>next words</p>"; })()`);
    const answers = [left, brief, framed].map(revoked);
    await brief.run(`(async () => { const turn = (ms) => new Promise((next) => setTimeout(next, ms));
      const field = Object.assign(document.createElement("input"), { type: "text" }); document.body.append(field); await turn(50);
      field.type = "password"; await turn(700); field.remove(); })()`);
    await framed.run(`document.body.append(Object.assign(document.createElement("iframe"), { srcdoc: "<p>hi</p><script>setTimeout(() => { document.body.innerHTML = '<input type=password>' }, 900)</script>" })); 0`);
    assert.deepEqual(await Promise.all(answers), [[`${origin}/spa`], [`${origin}/plain`], [`${origin}/plain`]]);
  });

  test("what was read before a deletion is never given after it", async () => {
    const tab = await open("/virtual");
    await tab.run(`rows.innerHTML = "<div>row 0 end</div>"`);
    await until(tab, ({ pages }) => /row 0 end/.test(words(pages.get("/virtual") ?? { runs: [] })));
    const early = tab.next(900);
    await tab.run(`(async () => { const turn = (ms) => new Promise((next) => setTimeout(next, ms));
      for (let n = 1; n <= 2; n++) { box.scrollTop += 20; await turn(60); rows.firstChild.firstChild.data = "row " + n + " end"; await turn(300); } })()`);
    assert.deepEqual(await early, {});
    const { pages } = await tab.next(8000, 1);
    assert.equal(words(pages[0]), "row 2 end");
    assert.equal(pages[0].keep, true);
  });

  test("posts come back once a sign-in form is gone, and an emptied post is taken back", async () => {
    const tab = await open("/home");
    await tab.run(`window.tweet = ${TWEET}; feed.innerHTML = tweet(1, "first words") + tweet(2, "second words"); 0`);
    await until(tab, ({ items }) => items.size === 2);
    await tab.run(`document.body.append(Object.assign(document.createElement("input"), { type: "password", id: "pw" })); 0`);
    assert.deepEqual((await tab.next()).revoked, [`${origin}/home`]);
    await tab.run(`pw.remove()`);
    await until(tab, ({ items }) => items.size === 2);
    await tab.run(`feed.children[0].querySelectorAll("span,a").forEach((el) => { if (!el.querySelector("time")) el.textContent = ""; }); 0`);
    let revoked;
    for (let i = 0; i < 3 && !revoked; i++) ({ revoked } = await tab.next());
    assert.deepEqual(revoked, [`${origin}/jane1/status/1`]);
  });

  test("a late sign-in field is found behind any number of elements, also in a frame", async () => {
    const [deep, framed] = await Promise.all([open("/plain"), open("/plain")]);
    for (const tab of [deep, framed]) assert.ok((await tab.next()).pages.length);
    const bury = (body) => `const fill = document.createDocumentFragment(); for (let n = 0; n < 60000; n++) fill.append(document.createElement("i")); ${body}`;
    await deep.run(`${bury(`const host = document.createElement("div"); fill.append(host); document.body.append(fill); globalThis.host = host;`)} 0`);
    await framed.run(`new Promise((done) => { const frame = document.createElement("iframe"); frame.srcdoc = "<p>hi</p>"; frame.onload = () => {
      const inner = frame.contentDocument; ${bury(`const host = inner.createElement("div"); inner.body.append(fill, host); globalThis.host = host; done();`)} }; document.body.append(frame); })`);
    await Promise.all([deep.next(4000), framed.next(4000)]);
    for (const tab of [deep, framed]) await tab.run(`host.attachShadow({ mode: "open" }).innerHTML = "<input type=password>"; document.querySelector("h1").append(" changed"); 0`);
    const revoked = await Promise.all([deep, framed].map(async (tab) => {
      for (let i = 0; i < 4; i++) {
        const { pages = [], revoked } = await tab.next(9000);
        assert.ok(!pages.some((page) => /changed/.test(words(page))));
        if (revoked) return revoked;
      }
    }));
    assert.deepEqual(revoked, [[`${origin}/plain`], [`${origin}/plain`]]);
  });

  test("a post follows a removed paragraph and a link its new address, but keeps what scrolling unloads", async () => {
    const tab = await open("/home");
    const post = (n) => `<article><h2><a href="/p/${n}">Post ${n}</a></h2><p>intro ${n}</p><p>appendix ${n}</p></article>`;
    await tab.run(`feed.innerHTML = \`${post(1)}${post(2)}\`; document.querySelector("h2").innerHTML = "<a href='/old'>Support portal</a>"; 0`);
    await until(tab, ({ items, pages }) => items.size === 2 && pages.has("/home"));
    await tab.run(`feed.children[0].lastChild.remove(); document.querySelector("h2 a").href = "/new"; 0`);
    const seen = await until(tab, ({ items, pages }) => items.size === 1 && /portal/.test(words(pages.get("/home") ?? { runs: [] })));
    assert.ok(!/appendix/.test(words(seen.items.get("/p/1"))));
    assert.deepEqual(seen.pages.get("/home").runs, [["Support portal", `${origin}/new`]]);
    await tab.run(`document.body.style.height = "9000px"; new Promise((done) => { addEventListener("scroll", () => { feed.children[1].replaceChildren(feed.children[1].firstChild); setTimeout(done, 50); }, { once: true }); scrollBy(0, 400); })`);
    for (let i = 0; i < 2; i++) {
      const { items = [], revoked } = await tab.next(3000);
      assert.deepEqual([items, revoked], [[], undefined]);
    }
  });

  test("an untitled page that is emptied takes back what it gave", async () => {
    const tab = await open("/untitled");
    await until(tab, ({ pages }) => pages.has("/untitled"));
    await tab.run(`document.querySelector("p").firstChild.data = ""`);
    const { pages, revoked } = await tab.next(6000);
    assert.deepEqual([pages, revoked], [[], [`${origin}/untitled`]]);
  });

  test("a password shown as plain text still keeps the page out", async () => {
    const tab = await open("/login");
    assert.deepEqual(await tab.next(1200), {});
    await tab.run(`document.querySelector("input").type = "text"; document.querySelector("p").firstChild.data = "changed words"; 0`);
    assert.deepEqual(await tab.next(2500), {});
  });

  test("words that appear twice stay when one of them changes", async () => {
    const tab = await open("/stream");
    await tab.run(`out.innerHTML = "<p>Alpha</p><p>Alpha</p><p>Alpha</p>"`);
    await until(tab, ({ pages }) => words(pages.get("/stream") ?? { runs: [] }) === "Alpha");
    await tab.run(`out.children[2].firstChild.data = "Beta"`);
    const seen = await until(tab, ({ pages }) => /Beta/.test(words(pages.get("/stream") ?? { runs: [] })));
    assert.equal(words(seen.pages.get("/stream")), "Alpha | Beta");
    await tab.run(`out.children[0].remove(); out.children[0].firstChild.data = "Gamma"`);
    const last = await until(tab, ({ pages }) => /Gamma/.test(words(pages.get("/stream") ?? { runs: [] })));
    assert.ok(!/Alpha/.test(words(last.pages.get("/stream"))));
  });

  test("made-up scroll events don't speed up reading", async () => {
    const tab = await open("/ticker");
    await tab.run(`setInterval(() => { n.textContent = Number(n.textContent) + 1; dispatchEvent(new Event("scroll")); }, 20)`);
    const arrivals = [];
    while (arrivals.length < 3) {
      assert.ok((await tab.next(12000)).pages);
      arrivals.push(await tab.inWorld("performance.now()"));
    }
    assert.ok(arrivals[2] - arrivals[1] > 3800, `read again after ${Math.round(arrivals[2] - arrivals[1])} ms`);
  });

  test("a post that got shorter or changed inside a web component is kept up to date under its own address", async () => {
    const tab = await open("/home");
    await tab.run(`window.tweet = ${TWEET}; feed.innerHTML = tweet(1, "public summary with a private appendix") + tweet(2, "<x-body></x-body>");
      feed.querySelector("x-body").attachShadow({ mode: "open" }).innerHTML = "<p>first wording</p>"; 0`);
    await until(tab, ({ items }) => items.size === 2);
    await tab.run(`feed.querySelector("article span + *, article div + div span").textContent = "public summary"; feed.querySelector("x-body").shadowRoot.querySelector("p").textContent = "second wording"; 0`);
    const seen = await until(tab, ({ items }) => items.size === 2);
    assert.equal(seen.items.get("/jane1/status/1").runs.at(-1)[0], "public summary");
    assert.equal(seen.items.get("/jane2/status/2").runs.at(-1)[0], "second wording");
    assert.ok(![...seen.pages.values()].some((page) => /wording/.test(words(page))));
  });

  test("a huge post is cut, and a post that links to another site stays part of the page", async () => {
    const tab = await open("/home");
    await tab.run(`feed.innerHTML = '<article><h2><a href="/long/status/1">Long</a></h2><p></p></article><article><h2><a href="https://elsewhere.example/story">Story</a></h2><p>told here</p></article>';
      const p = feed.querySelector("p"); for (let n = 0; n < 24; n++) p.append("word ".repeat(40000), document.createElement("b"));`);
    const seen = await until(tab, ({ items, pages }) => items.has("/long/status/1") && /told here/.test(words(pages.get("/home") ?? { runs: [] })));
    assert.ok(JSON.stringify(seen.items.get("/long/status/1")).length < 20000);
    assert.equal(seen.items.size, 1);
    assert.deepEqual(seen.pages.get("/home").runs.find(([text]) => text === "Story"), ["Story", "https://elsewhere.example/story"]);
  });

  test("a payment helper nobody sees does not hide the page", async () => {
    const tab = await open("/card-helper");
    const seen = await until(tab, ({ pages }) => pages.has("/card-helper"));
    assert.equal(words(seen.pages.get("/card-helper")), "shop words");
  });

  test("a word changed or removed inside a sentence replaces the old sentence", async () => {
    const tab = await open("/edited");
    const first = await until(tab, ({ pages }) => pages.has("/edited"));
    assert.equal(words(first.pages.get("/edited")), "Hello world and goodbye | Account: private value");
    await tab.run(`p.querySelector("b").firstChild.data = "there"; p.querySelector("i").remove(); s.remove()`);
    const seen = await until(tab, ({ pages }) => pages.has("/edited"));
    assert.equal(words(seen.pages.get("/edited")), "Hello there and | Account:");
  });

  test("a route that showed a password field is dropped, and the routes around it are kept", async () => {
    const tab = await open("/spa");
    const answer = tab.next();
    assert.equal(words((await answer).pages[0]), "inbox messages");
    await tab.run(`(async () => {
      const turn = (ms) => new Promise((next) => setTimeout(next, ms));
      history.pushState({}, "", "/spa/before"); app.innerHTML = "<p>before words</p>"; await turn(20);
    })()`);
    const before = tab.next();
    await tab.run(`(async () => {
      const turn = (ms) => new Promise((next) => setTimeout(next, ms));
      await turn(600);
      history.pushState({}, "", "/spa/recovery"); app.innerHTML = "<p>recovery words</p><input type=password>"; await turn(600);
      app.innerHTML = "<p>recovery words</p>"; await turn(600);
      history.pushState({}, "", "/spa/after"); app.innerHTML = "<p>after words</p>";
    })()`);
    const seen = new Map();
    const note = ({ pages = [] }) => pages.forEach((page) => seen.set(page.url.slice(origin.length), words(page)));
    note(await before);
    for (let i = 0; i < 4 && !seen.has("/spa/after"); i++) note(await tab.next());
    assert.deepEqual([...seen], [["/spa/before", "before words"], ["/spa/after", "after words"]]);
  });

  test("a stopped or paused collector does no work, and a paused one catches up", async () => {
    const tab = await open("/spa");
    await until(tab, ({ pages }) => pages.has("/spa"));
    await tab.inWorld(`globalThis.slices = 0; { const idle = requestIdleCallback; globalThis.requestIdleCallback = (job, options) => { slices++; return idle(job, options); }; }`);
    const collector = `globalThis[Symbol.for("ardia.historyIndex")]`;
    const stir = (path, text) => tab.run(`new Promise((done) => { history.pushState({}, "", "${path}"); app.innerHTML = "<p>${text}</p>"; scrollBy(0, 1); document.body.click(); setTimeout(done, 1200); })`);
    await tab.inWorld(`${collector}.pause(); 0`);
    await stir("/spa/away", "words from the background");
    assert.equal(await tab.inWorld("slices"), 0);
    const back = await until(tab, ({ pages }) => pages.has("/spa/away"));
    assert.equal(words(back.pages.get("/spa/away")), "words from the background");
    await tab.inWorld(`slices = 0; ${collector}.stop(); 0`);
    await stir("/spa/off", "words after turning it off");
    assert.equal(await tab.inWorld("slices"), 0);
    assert.equal(await tab.inWorld(`${collector} === undefined`), true);
  });

  test("open shadow roots are read and watched", async () => {
    const tab = await open("/shadow");
    const first = await until(tab, ({ pages }) => pages.has("/shadow"));
    assert.match(words(first.pages.get("/shadow")), /shadow words.*light words/);
    await tab.run(`document.querySelector("my-card").shadowRoot.querySelector("p").textContent = "changed inside"`);
    await until(tab, ({ pages }) => /changed inside/.test(words(pages.get("/shadow") ?? { runs: [] })));
  });

  test("each pushed route is captured under its own address once it has hydrated", async () => {
    const tab = await open("/spa");
    await until(tab, ({ pages }) => pages.has("/spa"));
    await tab.run(`history.pushState({}, "", "/spa/projects/7"); document.title = "Project";
      setTimeout(() => { app.innerHTML = "<p>Loading…</p>" }, 50);
      setTimeout(() => { app.innerHTML = "<p>project seven roadmap</p>" }, 450)`);
    const seen = await until(tab, ({ pages }) => pages.has("/spa/projects/7"));
    const project = seen.pages.get("/spa/projects/7");
    assert.equal(words(project), "project seven roadmap");
    assert.equal(project.title, "Project");
    assert.equal(seen.pages.has("/spa"), false);
    await tab.run(`history.replaceState({}, "", "/spa#/settings"); app.textContent = "settings panel"`);
    const settings = await until(tab, ({ pages }) => pages.has("/spa#/settings"));
    assert.equal(words(settings.pages.get("/spa#/settings")), "settings panel");
  });

  for (const recycled of [false, true]) {
    test(`rows a virtual list ${recycled ? "recycles" : "unmounts"} stay in the page's text`, async () => {
      const tab = await open("/virtual");
      await tab.run(`(() => {
        const draw = () => {
          const first = Math.floor(box.scrollTop / 20);
          if (${recycled} && rows.children.length) { [...rows.children].forEach((row, i) => { row.firstChild.data = "message number " + (first + i) + " end" }); return; }
          rows.replaceChildren(...Array.from({ length: 12 }, (_, i) => Object.assign(document.createElement("div"), { textContent: "message number " + (first + i) + " end" })));
        };
        draw(); box.addEventListener("scroll", draw);
      })()`);
      await until(tab, ({ pages }) => /number 0 end/.test(words(pages.get("/virtual") ?? { runs: [] })));
      await tab.run(`new Promise((done) => { let n = 0; const id = setInterval(() => { box.scrollTop += 200; if (++n === 30) { clearInterval(id); done(); } }, ${recycled ? 260 : 40}); })`);
      const seen = await until(tab, ({ pages }) => /number 311 end/.test(words(pages.get("/virtual") ?? { runs: [] })));
      const { runs, keep } = seen.pages.get("/virtual");
      const numbers = runs.map(([text]) => Number(/\d+/.exec(text)[0]));
      assert.equal(keep, true);
      assert.equal(new Set(numbers).size, numbers.length);
      for (let n = 0; n <= 311; n++) assert.ok(numbers.includes(n), `row ${n} was lost`);
    });
  }

  test("a feed is indexed post by post under each permalink, even after it scrolls out of the page", async () => {
    const tab = await open("/home", 8);
    await tab.run(`window.tweet = ${TWEET}; 0`);
    await tab.run(`feed.innerHTML = tweet(123, "quantum chips are here <a href='https://example.com/post'>link text</a>") + tweet(124, "see this <a href='/other/status/9'><div>a quoted post with plenty to say</div></a>")`);
    const first = await until(tab, ({ items }) => items.size >= 2);
    const post = first.items.get("/jane123/status/123");
    assert.deepEqual(post.runs, [["Jane 123"], ["@jane123"], ["quantum chips are here"], ["link text", "https://example.com/post"]]);
    assert.equal(post.source, `${origin}/home`);
    assert.deepEqual(first.items.get("/jane124/status/124").runs.at(-1), ["a quoted post with plenty to say", `${origin}/other/status/9`]);
    assert.equal(words(first.pages.get("/home")), "Timeline heading");
    await tab.run(`document.body.style.height = "9000px"; new Promise((done) => { let n = 200; const id = setInterval(() => {
      scrollBy(0, 50); feed.innerHTML = tweet(n, "post body " + n) + tweet(n + 1, "post body " + (n + 1)); n += 2;
      if (n === 260) { clearInterval(id); feed.innerHTML = tweet(123, "quantum chips are here <a href='https://example.com/post'>link text</a>"); done(); } }, 30) })`);
    const rest = await until(tab, ({ items }) => items.size >= 60);
    for (let n = 200; n < 260; n++) assert.ok(rest.items.has(`/jane${n}/status/${n}`), `post ${n} was lost`);
    assert.equal(rest.items.has("/jane123/status/123"), false, "an unchanged post is not sent again");
  });

  test("rows a slow page recycles or drops while an earlier answer is still fresh are not lost", async () => {
    const tab = await open("/virtual", 12);
    await tab.run(`rows.innerHTML = "<div>row 0 end</div>"`);
    await until(tab, ({ pages }) => /row 0 end/.test(words(pages.get("/virtual") ?? { runs: [] })));
    const answer = tab.next(12000);
    await tab.run(`(async () => {
      const turn = (ms) => new Promise((next) => setTimeout(next, ms));
      box.scrollTop = 40; await turn(300);
      for (let n = 1; n <= 8; n++) { box.scrollTop += 20; rows.firstChild.firstChild.data = "row " + n + " end"; await turn(420); }
      const flood = document.createDocumentFragment();
      for (let n = 0; n < 2600; n++) flood.append(Object.assign(document.createElement("i"), { textContent: "filler" }));
      rows.append(Object.assign(document.createElement("div"), { textContent: "row passing end" }));
      await turn(0);
      rows.lastChild.remove();
      box.append(flood);
    })()`);
    const seen = new Map();
    const note = ({ pages = [] }) => pages.forEach((page) => seen.set(page.url, words(page)));
    note(await answer);
    for (let i = 0; i < 3 && !/passing/.test([...seen.values()].join()); i++) note(await tab.next(8000));
    const text = [...seen.values()].join();
    for (let n = 0; n <= 8; n++) assert.match(text, new RegExp(`row ${n} end`));
    assert.match(text, /row passing end/);
  });

  test("an article's own page is a page, and its links keep their addresses", async () => {
    const tab = await open("/blog/post");
    const seen = await until(tab, ({ pages }) => pages.has("/blog/post"));
    assert.equal(seen.items.size, 0);
    assert.deepEqual(seen.pages.get("/blog/post").runs, [
      ["My post", `${origin}/blog/post`],
      ["essay words"],
      ["link text", "https://example.com/post"],
      ["script link jump link"],
    ]);
  });

  test("a streamed answer ends as one piece of text, and a ticking page slows down", async () => {
    const [stream, ticker] = await Promise.all([open("/stream"), open("/ticker")]);
    const streamed = (async () => {
      await stream.run(`(() => { let n = 0; const id = setInterval(() => { out.firstChild.data += " w" + n; if (++n === 60) clearInterval(id); }, 50) })()`);
      const seen = await until(stream, ({ pages }) => / w59$/.test(words(pages.get("/stream") ?? { runs: [] })));
      assert.equal(seen.pages.get("/stream").runs.length, 1);
    })();
    await ticker.run(`setInterval(() => { n.textContent = Number(n.textContent) + 1 }, 20)`);
    const arrivals = [];
    while (arrivals.length < 3) {
      const { pages } = await ticker.next(12000);
      assert.ok(pages, "a changing page is still read");
      assert.ok(pages[0].runs.length <= 2, words(pages[0]));
      arrivals.push(await ticker.inWorld("performance.now()"));
    }
    const gaps = arrivals.slice(1).map((at, n) => at - arrivals[n]);
    assert.ok(gaps[0] > 1800 && gaps[1] > 3800, `read again after ${gaps.map(Math.round)} ms`);
    await streamed;
  });

  test("minified blobs are skipped", async () => {
    const tab = await open("/minified");
    await tab.run(`x.textContent = "a=1;".repeat(200000)`);
    const seen = await until(tab, ({ pages }) => pages.has("/minified"));
    assert.equal(words(seen.pages.get("/minified")), "readable words");
  });

  test("a huge page is read in short slices, within its budget and without asking for layout", async () => {
    const tab = await open("/big");
    await tab.run(`big.innerHTML = Array.from({ length: 12000 }, (_, i) => "<p>paragraph " + i + " with several ordinary words</p>").join("")`);
    await tab.inWorld(`(() => {
      globalThis.slices = 0;
      globalThis.layouts = [];
      const now = performance.now.bind(performance);
      let extra = 0;
      performance.now = () => now() + (extra += 1);
      const idle = requestIdleCallback;
      globalThis.requestIdleCallback = (job, options) => idle(() => { slices++; job({ timeRemaining: () => 50 }); }, options);
      const trap = (type, names) => names.forEach((name) => {
        const own = Object.getOwnPropertyDescriptor(type, name);
        Object.defineProperty(type, name, { ...own, ...(own.get ? { get() { layouts.push(name); return own.get.call(this); } } : { value(...args) { layouts.push(name); return own.value.apply(this, args); } }) });
      });
      trap(Element.prototype, ["getBoundingClientRect", "getClientRects", "scrollTop", "scrollHeight", "clientHeight", "clientWidth"]);
      trap(HTMLElement.prototype, ["innerText", "offsetHeight", "offsetWidth", "offsetTop", "offsetParent"]);
      trap(globalThis, ["getComputedStyle", "scrollY", "innerHeight"]);
    })()`);
    const { pages } = await until(tab, ({ pages }) => pages.has("/big"));
    const { runs } = pages.get("/big");
    assert.ok(runs.length > 5000 && JSON.stringify(runs).length < 400000, `${runs.length} runs`);
    const slices = await tab.inWorld("slices");
    assert.ok(slices >= (12000 * 2) / 32 / 4, `only ${slices} slices`);
    assert.deepEqual(await tab.inWorld("layouts"), []);
  });
});
