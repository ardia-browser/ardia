import { execFileSync, spawnSync } from "node:child_process";
const [port, part, side, kind, x, y, rounds] = process.argv.slice(2);
const { webSocketDebuggerUrl } = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
const ws = new WebSocket(webSocketDebuggerUrl);
await new Promise((ok, no) => ((ws.onopen = ok), (ws.onerror = no)));
let n = 0, events = [];
const waits = new Map(), done = [];
ws.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  if (m.id) waits.get(m.id)?.(m), waits.delete(m.id);
  if (m.method === "Tracing.dataCollected") events.push(...m.params.value);
  if (m.method === "Tracing.tracingComplete") done.shift()?.();
};
const send = (method, params = {}) => new Promise((ok) => (waits.set(++n, ok), ws.send(JSON.stringify({ id: n, method, params }))));
const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
const sum = (list) => {
  let total = 0, end = -Infinity;
  for (const e of list.sort((a, b) => a.ts - b.ts)) if (e.ts >= end) (total += e.dur ?? 0), (end = e.ts + (e.dur ?? 0));
  return Math.round(total / 10) / 100;
};
execFileSync("xdotool", ["mousemove", x, y]);
for (let round = 0; round <= Number(rounds); round++) {
  events = [];
  const started = await send("Tracing.start", { transferMode: "ReportEvents", traceConfig: { includedCategories: ["devtools.timeline", "toplevel", "__metadata"], excludedCategories: ["*"] } });
  if (started.error) throw new Error(JSON.stringify(started.error));
  await wait(150);
  spawnSync("xdotool", ["click", "--repeat", "50", "--delay", "20", round % 2 ? "4" : "5"]);
  await wait(700);
  const complete = new Promise((ok) => done.push(ok));
  await send("Tracing.end");
  await complete;
  const own = events.find((e) => e.name === "FunctionCall" && (e.args?.data?.url ?? "").includes(part));
  if (!own) { console.log("RESULT", JSON.stringify({ side, kind, round, problem: "the page didn't scroll" })); continue; }
  const main = events.filter((e) => e.pid === own.pid && e.tid === own.tid);
  const calls = main.filter((e) => e.name === "FunctionCall");
  const ours = calls.filter((e) => (e.args.data?.url ?? "").startsWith("ardia://page-script"));
  const scrolls = calls.filter((e) => e.args.data?.functionName === "pageScrolled").length;
  if (round) console.log("RESULT", JSON.stringify({ side, kind, round, scrolls, calls: ours.length, scriptMs: sum(ours), layoutMs: sum(main.filter((e) => /^(UpdateLayoutTree|Layout)$/.test(e.name))), busyMs: sum(main.filter((e) => e.name === "ThreadControllerImpl::RunTask")) }));
}
process.exit(0);
