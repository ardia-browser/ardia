import { createRequire } from "node:module";
import { spawn } from "node:child_process";
const need = createRequire(new URL("../../apps/site/package.json", import.meta.url));
const { chromium } = need("playwright-core");
const server = spawn("node_modules/.bin/astro", ["preview", "--port", "4399", "--host", "127.0.0.1"], { cwd: "apps/site", stdio: "ignore" });
const until = async (check) => { for (let n = 0; n < 100; n++) { if (await check().catch(() => false)) return; await new Promise((done) => setTimeout(done, 200)); } throw new Error("the site never answered"); };
await until(async () => (await fetch("http://127.0.0.1:4399/")).ok);
const browser = await chromium.launch();
const step = Number(process.argv[2] ?? 150);
const phone = { width: 393, height: 802 };
const context = await browser.newContext({ viewport: phone, deviceScaleFactor: 1, isMobile: true, hasTouch: true });
const listen = async (page, ms) => page.evaluate(async (ms) => {
  const moves = []; let last = scrollY, flips = 0, was; const end = performance.now() + ms, line = document.querySelector('[data-little-line="link"]');
  while (performance.now() < end) {
    await new Promise(requestAnimationFrame);
    if (Math.abs(scrollY - last) >= 0.5) { moves.push(+(scrollY - last).toFixed(1)); last = scrollY; }
    const open = line && Number(line.style.getPropertyValue("--in") || 1) > 0.5; if (open !== was) { flips++; was = open; }
  }
  return { moves: moves.length, sum: +moves.reduce((a, b) => a + b, 0).toFixed(1), turns: moves.filter((move, n) => n && Math.sign(move) !== Math.sign(moves[n - 1])).length, flips: flips - 1 };
}, ms);
const control = await context.newPage();
await control.setContent('<body style="margin:0"><div id=grow style="height:300px"></div><p>text</p><div style="height:3000px">more</div>');
await control.evaluate(() => { scrollTo(0, 310); setTimeout(() => (document.getElementById("grow").style.height = "360px"), 200); });
const seen = await listen(control, 900); console.log("CONTROL", JSON.stringify(seen)); if (!seen.moves) throw new Error("this check can't see scroll anchoring");
await control.close();
const scout = await context.newPage(); await scout.goto("http://127.0.0.1:4399/", { waitUntil: "load" }); await scout.waitForTimeout(800);
const cards = await scout.evaluate(() => ["little", "picture"].map((name) => { const box = document.querySelector(`[data-${name}]`).getBoundingClientRect(); return { name, top: box.top + scrollY, height: box.height }; })); console.log("CARDS", JSON.stringify(cards)); await scout.close();
let total = 0;
for (const { name, top, height } of cards) for (const [edge, line] of [["leaves at the top", top + height * 0.4], ["comes in at the bottom", top + height * 0.6 - phone.height]]) {
  const queue = Array.from({ length: 41 }, (_, n) => (n - 20) * 3).flatMap((off) => [[off, 1], [off, -1]]); const bad = [];
  await Promise.all(Array.from({ length: 8 }, async () => {
    for (let job; (job = queue.shift()); ) {
      const [off, way] = job, page = await context.newPage(); await page.goto("http://127.0.0.1:4399/", { waitUntil: "load" });
      await page.evaluate(async ([y, way]) => { const pause = (ms) => new Promise((done) => setTimeout(done, ms)); for (let to = 0; to < y - 600; to += 600) { scrollTo({ top: to, behavior: "instant" }); await pause(16); } scrollTo({ top: y - way * 120, behavior: "instant" }); await pause(2600); for (let n = 119; n >= 0; n -= 7) { scrollTo({ top: y - way * Math.max(0, n), behavior: "instant" }); await pause(16); } scrollTo({ top: y, behavior: "instant" }); }, [line + off, way]);
      const said = await listen(page, 4000); if (said.moves || said.flips > 1) bad.push({ off, way: way > 0 ? "down" : "up", ...said }); await page.close();
    }
  }));
  bad.sort((a, b) => a.off - b.off); total += bad.filter((one) => one.moves).length; console.log(`LINE ${name} ${edge} (${Math.round(line)}): ${bad.length} of 82`); for (const one of bad) console.log("  ", JSON.stringify(one));
}
await browser.close(); server.kill();
console.log("TOTAL", total); process.exit(total ? 1 : 0);
