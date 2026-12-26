import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, readdirSync, openSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { homedir } from "node:os";
import { join } from "node:path";
import { buildSessionSeed, CONTROL_PROTOCOL, connectControlSocket } from "../../scripts/agent/film-flow-lib.mjs";

const [program, dylib, how] = process.argv.slice(2);
const kind = "webkit";
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const data = mkdtempSync(join(homedir(), ".f6s-"));
const base = join(data, "slide");
const row = (what, value) => console.log(`${what}: ${value}`);
let heard = [];
const html = `<!doctype html><title>rules</title><p>text<script>
stalls=[];(function t(n){if(self.lastFrame&&n-lastFrame>60)stalls.push([Math.round(performance.timeOrigin+n),Math.round(n-lastFrame)]);lastFrame=n;requestAnimationFrame(t)})(0);
const say=()=>fetch("/log",{method:"POST",body:JSON.stringify([["ready",Math.round(performance.timeOrigin)]])});say();
probes=[];setInterval(async()=>{const at=Date.now();let blocked;try{await fetch("https://doubleclick.net/pagead/x?"+at,{mode:"no-cors",signal:AbortSignal.timeout(4000)});blocked=false}catch(e){blocked=e.name!=="TimeoutError"&&Date.now()-at<40}probes.push([at,blocked])},400);
</script>`;
const server = http.createServer((ask, reply) => {
  if (ask.url === "/log") { let body = ""; ask.on("data", (part) => (body += part)); ask.on("end", () => { heard.push(...JSON.parse(body)); reply.end(); }); return; }
  reply.setHeader("content-type", "text/html");
  reply.end(html);
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const site = `http://127.0.0.1:${server.address().port}`;
const started = Date.now();
const log = openSync(join(data, "app.log"), "w");
let child;
if (kind === "bare") child = spawn(program, [], { stdio: ["ignore", log, log], env: { ...process.env, F6_SLIDE: base, F6_URL: `${site}/` } });
else {
  writeFileSync(join(data, "session.json"), JSON.stringify(buildSessionSeed({ scenario: { route: "about:blank", seed: { settings: { websiteEngines: { [site]: kind } } } }, mode: "light" })));
  writeFileSync(join(data, "onboarding.json"), JSON.stringify({ version: 1, completedAt: 1 }));
  writeFileSync(join(data, "telemetry.json"), JSON.stringify({ sharing: false, installId: null, decidedAt: 1, askDoneAt: 1 }));
  const name = execFileSync("defaults", ["read", join(program, "Contents/Info"), "CFBundleExecutable"], { encoding: "utf8" }).trim();
  child = spawn(join(program, "Contents/MacOS", name), ["--no-onboarding", "--use-mock-keychain", "--data-dir", data], { stdio: ["ignore", log, log], env: { ...process.env, ARDIA_DATA_DIR: data, ARDIA_TEST_INPUT: "1", DYLD_INSERT_LIBRARIES: dylib, F6_SLIDE: base, F6_TIMELINE: "1" } });
}
let ended = null;
child.once("exit", (code, signal) => { ended = code ?? signal; });
const enough = setTimeout(() => { console.log("FAILED gave up after 100 s"); child.kill("SIGKILL"); process.exit(1); }, 100_000);
const until = async (what, probe, ms = 30_000) => { const end = Date.now() + ms; let last; while (Date.now() < end) { if (ended !== null) throw new Error(`the app ended (${ended}) before ${what}`); try { const got = await probe(); if (got) return got; } catch (error) { last = error.message; } await wait(10); } throw new Error(`${what}: ${last ?? "not in time"}`); };
let doing = 0;
const act = async (what, more = {}) => { const id = ++doing; writeFileSync(`${base}-do.tmp`, JSON.stringify({ id, act: what, ...more })); renameSync(`${base}-do.tmp`, `${base}-do`); return until(`the answer to ${what}`, () => { const got = JSON.parse(readFileSync(`${base}-did`, "utf8")); return got.id === id && got; }); };
try {
  if (kind !== "bare") {
    const control = await until("the socket", () => connectControlSocket(join(data, "ArdiaControl.sock")));
    let id = 1;
    const ask = (method, params = {}) => control.request(id++, method, params, 30_000);
    await ask("hello", { protocol: CONTROL_PROTOCOL });
    await until("a window", async () => (await ask("status")).windows >= 1);
    const list = await ask("windows");
    await ask("new_tab", { window: (Array.isArray(list) ? list : list.windows).map((one) => one.id ?? one.window)[0], url: `${site}/` });
  }
  await until("the page", () => heard.some((one) => one[0] === "ready"));
  const opened = heard.find((one) => one[0] === "ready")[1];
  row("first page", `${opened - started} ms after the start`);
  await act("front");
  const js = async (code) => (await act("js", { code })).said;
  const store = join(data, "WebKit Content Rules/Store");
  const helpers = () => { try { return execFileSync("pgrep", ["-P", String(child.pid), "-f", "^ardia-content-rules"], { encoding: "utf8" }).trim().split("\n").filter(Boolean); } catch { return []; } };
  let most = 0, killed = 0, seen = 0, first = 0, last = 0;
  const lists = () => { try { return readdirSync(store).filter((one) => one.startsWith("ContentRuleList")).length; } catch { return 0; } };
  for (const end = Date.now() + 45_000; Date.now() < end && ended === null;) {
    const now = helpers();
    if (now.length) { first ||= Date.now(); last = Date.now(); most = Math.max(most, now.length); }
    if (how === "kill" && now.length && !killed && Date.now() - first > 700) { for (const pid of now) process.kill(+pid, "SIGKILL"); killed = now.length; }
    if (lists() !== seen) { seen = lists(); row("  lists stored", `${seen} at ${((Date.now() - opened) / 1000).toFixed(1)} s`); }
    await wait(120);
  }
  const { stalls, probes } = JSON.parse(await js("JSON.stringify({stalls,probes})"));
  const { notes } = await act("notes");
  const busy = notes.filter((one) => one[1].startsWith("MAIN") && one[0] > opened + 2500).map(([at, what]) => [at - opened, +what.match(/(\d+) ms/)[1]]);
  const stacks = notes.filter((one) => one[1].startsWith("STACK") && one[0] > opened + 2500);
  row("page stood still after its first 2.5 s", stalls.filter((one) => one[0] > opened + 2500).map((one) => `${one[1]} ms at ${((one[0] - opened) / 1000).toFixed(1)} s`).join(", ") || "never over 60 ms");
  row("main thread busy after 2.5 s", busy.map(([at, ms]) => `${ms} ms at ${(at / 1000).toFixed(1)} s`).join(", ") || "never over 60 ms");
  row("stacks in the rule parser", `${stacks.filter((one) => /parseRuleList|compileContentRuleList/.test(one[1])).length} of ${stacks.length}`);
  const on = probes.findIndex((one, i) => one[1] && probes.slice(i).every((next) => next[1]));
  row("blocking on", on < 0 ? `no (${probes.filter((one) => one[1]).length} of ${probes.length} blocked)` : `${((probes[on][0] - opened) / 1000).toFixed(1)} s after the page opened`);
  row("helper", `${most} at once, ${last ? ((last - first) / 1000).toFixed(1) : 0} s, killed ${killed}, still there ${helpers().length}, Ardia ${ended === null ? "runs" : `ended ${ended}`}`);
  row("marker", (() => { try { return readFileSync(join(data, "WebKit Content Rules/compiling.json"), "utf8"); } catch { return "none"; } })());
} catch (error) { console.log(`FAILED ${error.message}`); console.log(readFileSync(join(data, "app.log"), "utf8").split("\n").slice(-8).join("\n")); }
clearTimeout(enough);
child.kill("SIGTERM");
for (let i = 0; i < 50 && ended === null; i += 1) await wait(100);
if (ended === null) child.kill("SIGKILL");
await wait(300);
rmSync(data, { recursive: true, force: true });
server.close();
process.exit(0);
