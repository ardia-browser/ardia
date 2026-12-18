import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { after, before, test } from "node:test";
import { CHROMIUM_MISSING, launchChromium } from "../../../scripts/lib/test-chromium.mjs";

const SCRIPT = readFileSync(new URL("../../../crates/ardia-engine/src/page_script.js", import.meta.url), "utf8");
const INIT = `(() => {
  const sink = window.ardiaSink;
  const receive = (${SCRIPT})((kind, json) => sink(kind, json));
  window.addEventListener("ardia-test-receive", (e) => receive(e.detail[0], e.detail[1]));
})();`;

const pages = new Map();
let server;
let base;
let browser;

before(async () => {
  server = createServer((req, res) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end(`<!doctype html><meta charset="utf-8">${pages.get(req.url) ?? ""}`);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${server.address().port}`;
  if (!CHROMIUM_MISSING) browser = await launchChromium();
});

after(async () => {
  await browser?.close();
  server?.close();
});

async function open(t, html) {
  pages.set("/", html);
  const context = await browser.newContext();
  t.after(() => context.close());
  const sent = [];
  await context.exposeFunction("ardiaSink", (kind, json) => {
    sent.push([kind, JSON.parse(json)]);
  });
  await context.addInitScript(INIT);
  const page = await context.newPage();
  await page.goto(`${base}/`);
  await page.evaluate(() => {
    window.dispatchEvent(new CustomEvent("ardia-test-receive", { detail: ["scrollDirection", "true"] }));
  });
  return { page, sent };
}

const waitFor = async (check, ms = 3000) => {
  const until = Date.now() + ms;
  while (Date.now() < until) {
    if (check()) return true;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  return check();
};

test("window.open converts its address once, so the new-tab note names the address that opens", { skip: CHROMIUM_MISSING }, async (t) => {
  const { page, sent } = await open(
    t,
    `<button id="open">Open</button>
     <script>
       let reads = 0;
       const address = { toString() { reads += 1; return reads === 1 ? "/note" : "/opened"; } };
       document.getElementById("open").addEventListener("click", () => window.open(address));
       window.readsSeen = () => reads;
     </script>`,
  );
  const popup = page.waitForEvent("popup");
  await page.click("#open");
  const opened = await popup;
  await opened.waitForLoadState("load");
  assert.equal(await page.evaluate(() => window.readsSeen()), 1, "the page's address was converted more than once");
  assert.ok(await waitFor(() => sent.some(([kind]) => kind === "newTabLink")), "no new-tab note was sent");
  const note = sent.find(([kind]) => kind === "newTabLink")[1];
  assert.equal(note.url, opened.url(), "the note names a different address from the one that opened");
});

test("a cancelled click still notes a blank new tab when the page changes the popup's DOM reads", { skip: CHROMIUM_MISSING }, async (t) => {
  const { page, sent } = await open(
    t,
    `<a id="link" href="/target" target="_blank">Open</a>
     <script>
       document.getElementById("link").addEventListener("click", (e) => {
         e.preventDefault();
         const blank = window.open("about:blank", "_blank");
         Object.defineProperty(blank.Element.prototype, "childElementCount", { get: () => 1 });
       });
     </script>`,
  );
  await page.click("#link");
  assert.ok(await waitFor(() => sent.some(([kind]) => kind === "newTabLink")), "the blank new tab was not noted");
  const note = sent.find(([kind]) => kind === "newTabLink")[1];
  assert.equal(note.blankWindow, true);
  assert.equal(note.url, `${base}/target`);
});

test("verification-code scanning reads the setup link's href from the browser, not a page-replaced getAttribute", { skip: CHROMIUM_MISSING }, async (t) => {
  const { page, sent } = await open(
    t,
    `<a id="setup" href="otpauth://totp/Real?secret=JBSWY3DPEHPK3PXP">Set up</a>
     <script>
       document.getElementById("setup").getAttribute = () => "otpauth://totp/Forged?secret=JBSWY3DPEHPK3PXP";
     </script>`,
  );
  await page.evaluate(() =>
    window.dispatchEvent(new CustomEvent("ardia-test-receive", { detail: ["fieldProvider", JSON.stringify({ codeSetup: true, generation: 1 })] })),
  );
  assert.ok(await waitFor(() => sent.some(([kind]) => kind === "verificationCode")), "no verification code was sent");
  const code = sent.find(([kind]) => kind === "verificationCode")[1];
  assert.match(code.url, /Real\?/, "the app received the page's replaced link");
});

test("the selection report takes its text from the browser, not a page-replaced toString", { skip: CHROMIUM_MISSING }, async (t) => {
  const { page, sent } = await open(
    t,
    `<p id="text">Select this sentence please.</p>
     <script>
       Selection.prototype.toString = function () { return "forged"; };
     </script>`,
  );
  await page.click("#text", { clickCount: 3 });
  assert.ok(await waitFor(() => sent.some(([kind]) => kind === "selection")), "no selection was reported");
  const report = sent.filter(([kind]) => kind === "selection").at(-1)[1];
  assert.equal(report.text, "Select this sentence please.");
});

test("a scroll report reads the real scroll position, and ignores a scrollTop the page forged", { skip: CHROMIUM_MISSING }, async (t) => {
  const { page, sent } = await open(
    t,
    `<div style="height: 5000px">tall</div>`,
  );
  await page.evaluate(() => window.scrollTo(0, 2000));
  await page.waitForFunction(() => window.scrollY > 0);
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForFunction(() => window.scrollY === 0);
  assert.ok(await waitFor(() => sent.some(([kind, data]) => kind === "scroll" && data.state === "top")), "a real scroll to the top was not reported");
});

test("a scroll report does not report the top while the page is scrolled down, when the page forged scrollTop", { skip: CHROMIUM_MISSING }, async (t) => {
  const { page, sent } = await open(
    t,
    `<div style="height: 5000px">tall</div>
     <script>
       Object.defineProperty(document.scrollingElement, "scrollTop", { get: () => 0, configurable: true });
     </script>`,
  );
  await page.evaluate(() => window.scrollTo(0, 1000));
  await page.waitForFunction(() => window.scrollY > 0);
  await page.evaluate(() => window.scrollTo(0, 2000));
  await page.waitForFunction(() => window.scrollY === 2000);
  const tops = sent.filter(([kind, data]) => kind === "scroll" && data.state === "top");
  assert.deepEqual(tops, [], "the report said the page was at the top while it was scrolled down");
});
