import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, realpathSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { homedir, loadavg } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import { GpuiControl, gpuiSeedSession, readyForGpui } from "./gpui-driver.mjs";
import { median } from "./median.mjs";
import { descendants, processRows } from "./processes.mjs";
import { launchVariables, scratchInstance } from "../../lib/launchEnv.mjs";
import { forgetApps } from "../../lib/launchservices.mjs";

export function seed(origin, count, asleep) {
  const session = gpuiSeedSession(origin + "/0", {
    onboardingCompleted: true, restoreSession: true, restoreTabsUnloaded: false, warnBeforeQuitting: false,
    shareTabsAcrossWindows: false, sleepUnusedTabsAfter: "never", appearance: "light",
  });
  const target = session.windows[0];
  target.frame = [80, 80, 980, 660];
  session.tabs[0].title = "Destination";
  const tabs = Array.from({ length: count }, (_, i) => ({
    ...session.tabs[0], windowId: "source", id: "page-" + (i + 1), url: origin + "/" + (i + 1),
    title: "Source " + (i + 1), page: { kind: i < count - asleep ? "idle" : "asleep" },
  }));
  session.tabs.push(...tabs);
  session.windowOrder.push("source");
  session.windows.push({ ...target, id: "source", frame: [120, 120, 980, 660],
    tabIds: tabs.map(t => t.id), activeTabIds: { default: tabs[0].id } });
  return session;
}

export function usageDelta(before, after) {
  const cpu = rows => rows.reduce((sum, p) => sum + p.cpuNs + p.reapedCpuNs, 0);
  const cpuMs = (cpu(after) - cpu(before)) / 1e6;
  assert(cpuMs >= 0, "incomplete process tree CPU sample");
  const exited = before.filter(p => !after.some(q => q.pid === p.pid)).length;
  const footprint = rows => rows.reduce((sum, p) => sum + p.footprint, 0);
  return { cpuMs, exited, beforeBytes: footprint(before), afterBytes: footprint(after) };
}

function usage(probe, pid) {
  const ids = [pid, ...descendants(pid, processRows()).map(p => p.pid)];
  const lines = execFileSync(probe, ["rusage", ...ids.map(String)], { encoding: "utf8" });
  const samples = lines.trim().split("\n").filter(Boolean).map(line => JSON.parse(line));
  assert(samples.some(p => p.pid === pid), "missing browser CPU sample");
  return samples;
}

function localPages(requests) {
  return createServer((req, res) => {
    if (!/^\/\d+$/.test(req.url)) return res.writeHead(204).end();
    const id = Number(req.url.slice(1));
    requests.push(id);
    const title = id ? "Source " + id : "Destination";
    res.writeHead(200, { "Content-Type": "text/html", "Cache-Control": "no-store" });
    res.end('<!doctype html><meta charset="utf-8"><title>' + title + '</title><link rel="icon" href="data:,">' +
      '<body style="display:grid;place-items:center;height:90vh;font:600 44px system-ui;color:#233639;background:' +
      (id ? "#f7ecdf" : "#ecf5f2") + '">' + title + '</body>');
  });
}

async function until(read, timeout = 120000) {
  const end = performance.now() + timeout;
  do {
    const value = await read();
    if (value) return value;
    await sleep(100);
  } while (performance.now() < end);
  throw new Error("Timed out waiting for the benchmark fixture");
}

async function warmup(probe, pid) {
  const start = performance.now();
  await sleep(3250);
  let before = usage(probe, pid);
  for (let attempt = 1; ; attempt++) {
    const sampleStart = performance.now();
    await sleep(750);
    const after = usage(probe, pid);
    const sampleMs = performance.now() - sampleStart;
    const { cpuMs, beforeBytes, afterBytes } = usageDelta(before, after);
    const bytes = afterBytes - beforeBytes;
    const stable = cpuMs < sampleMs * 0.1 && Math.abs(bytes) < 8e6;
    if (stable || attempt === 10) return { durationMs: performance.now() - start, sampleMs, cpuMs, bytes, stable };
    before = after;
  }
}

async function prepare(ctl, session, requests, probe, pid) {
  const tabs = session.tabs;
  const sleeping = new Set(tabs.filter(t => t.page?.kind === "asleep").map(t => t.id));
  const awake = tabs.filter(t => !sleeping.has(t.id));
  const list = async () => new Map((await ctl.must("tabs.list")).map(t => [t.id, t]));
  const initial = await until(async () => {
    const rows = await list();
    return rows.size === tabs.length && rows;
  });
  const needs = awake.filter(t => initial.get(t.id).page !== "loaded").map(t => t.id);
  for (let i = 0; i < needs.length; i += 25) {
    await ctl.must("apply", { ops: [{ op: "tab.wake", tabs: needs.slice(i, i + 25) }] });
  }
  await until(() => new Set(requests).size >= awake.length);
  await until(async () => {
    const rows = await list();
    return awake.every(t => !rows.get(t.id).loading && rows.get(t.id).page === "loaded");
  });
  const baseline = await warmup(probe, pid);
  const ready = await list();
  assert(awake.every(t => !ready.get(t.id).loading && ready.get(t.id).page === "loaded"));
  assert(ready.get("t-seed").active && ready.get("page-1").active);
  assert.deepEqual(new Set(requests), new Set(awake.map(t => Number(new URL(t.url).pathname.slice(1)))));
  for (const id of sleeping) assert.equal(ready.get(id).page, "asleep");
  return { sleeping, baseline };
}

export async function measureMerge(ctl, closed, now = () => performance.now(), complete = null) {
  const start = now();
  const reply = ctl.call("windows.merge", { window: "w-bench" }, 600000);
  if (!closed) {
    const response = await reply;
    if (response.error) throw new Error(response.error.message);
    return { elapsedMs: now() - start, reply };
  }
  const timer = setTimeout(() => closed.reject(new Error("source did not close")), 180000);
  try {
    const end = await closed.promise;
    assert(end >= start, "source closed before merge");
    if (complete) {
      await complete();
      return { elapsedMs: now() - start, reply };
    }
    return { elapsedMs: end - start, reply };
  } finally {
    clearTimeout(timer);
  }
}

async function run(app, session, probe, requests, visible, untilClose) {
  const dir = mkdtempSync(join(homedir(), ".merge-"));
  writeFileSync(join(dir, "session.json"), JSON.stringify(session));
  readyForGpui(dir);
  const child = spawn(join(app, "Contents/MacOS/ardia"), [...(visible ? [] : ["--background"]), "--no-onboarding", "--data-dir", dir,
    "--disable-background-networking", "--disable-features=MediaRouter"], {
    env: { ...process.env, ARDIA_BACKGROUND: visible ? undefined : "1", ARDIA_DATA_DIR: dir, ...launchVariables({ instance: scratchInstance(dir), test: { keychain: "file" } }) },
    stdio: "ignore",
  });
  const done = once(child, "exit");
  let ctl;
  try {
    ctl = await GpuiControl.open(dir, { alive: () => child.exitCode === null });
    const { sleeping, baseline } = await prepare(ctl, session, requests, probe, child.pid);
    const activations = [], navigations = [];
    const closed = Promise.withResolvers();
    const events = createInterface({ input: ctl.s });
    events.on("line", line => {
      const message = JSON.parse(line);
      if (message.event === "window.closed" && message.data.windowId === "source") closed.resolve(performance.now());
      if (message.event === "tab.activated") activations.push(message.data.tabId);
      if (message.event === "tab.navigated") navigations.push(message.data.tabId);
    });
    const subscriptions = ["tab.activated", "tab.navigated"];
    if (untilClose) subscriptions.push("window.closed");
    await ctl.must("subscribe", { events: subscriptions });
    const loadBefore = loadavg();
    const before = usage(probe, child.pid);
    const offset = requests.length;
    const expectedTabs = new Set(session.tabs.map(t => t.id));
    const complete = untilClose ? async () => until(async () => {
      const [windows, tabs] = await Promise.all([ctl.must("windows"), ctl.must("tabs.list")]);
      return !windows.some(window => window.id === "source") && tabs.length === expectedTabs.size &&
        tabs.every(tab => expectedTabs.has(tab.id) && tab.window === "w-bench");
    }, 180000) : null;
    const { elapsedMs, reply } = await measureMerge(ctl, untilClose && closed, () => performance.now(), complete);
    await sleep(2000);
    const after = usage(probe, child.pid);
    const loadAfter = loadavg();
    const { result: merged, error } = await reply;
    const timedOut = error?.message === "Ardia didn't answer in time; the request may still run.";
    if (error && !(untilClose && timedOut)) throw new Error(error.message);
    const tabs = await ctl.must("tabs.list");
    assert.deepEqual(new Set(tabs.map(t => t.id)), new Set(session.tabs.map(t => t.id)));
    assert(tabs.every(t => t.window === "w-bench"));
    const woken = tabs.filter(t => sleeping.has(t.id) && t.page !== "asleep").map(t => t.id);
    const loads = requests.slice(offset);
    const keptSelection = (timedOut || merged.activeTab === "t-seed") && tabs.some(t => t.id === "t-seed" && t.active);
    events.close();
    ctl.s.resume();
    const result = { untilClose, timedOut, baseline, activations, navigations, elapsedMs, loadBefore, loadAfter, ...usageDelta(before, after), keptSelection, woken, loads };
    if (sleeping.size && !woken.length) {
      const first = [...sleeping][0];
      const index = requests.length;
      await ctl.must("apply", { ops: [{ op: "tab.activate", tab: first }] });
      await until(() => requests.slice(index).includes(Number(first.slice(5))));
      await until(async () => {
        const tab = await ctl.must("tabs.get", { tab: first });
        return tab.active && !tab.loading && tab.page === "loaded";
      });
      result.deliberateLoad = first;
    }
    return result;
  } finally {
    await ctl?.call("quit", {}, 3000);
    ctl?.close();
    if (child.exitCode === null && child.signalCode === null) {
      const timer = setTimeout(() => child.kill("SIGTERM"), 10000);
      await done;
      clearTimeout(timer);
    }
    if (existsSync("/usr/bin/trash")) {
      execFileSync("/usr/bin/trash", [dir]);
    } else {
      console.error("Leaving benchmark scratch directory because /usr/bin/trash is unavailable:", dir);
    }
  }
}

export function summary(rows) {
  function stats(side) {
    const samples = rows.filter(r => r.side === side);
    const elapsedMs = median(samples.map(r => r.elapsedMs));
    const cpuMs = median(samples.map(r => r.cpuMs));
    return { elapsedMs, madMs: median(samples.map(r => Math.abs(r.elapsedMs - elapsedMs))),
      cpuMs, cpuMadMs: median(samples.map(r => Math.abs(r.cpuMs - cpuMs))),
      exited: samples.reduce((n, r) => n + r.exited, 0),
      memoryDeltaMB: median(samples.map(r => r.afterBytes - r.beforeBytes)) / 1e6,
      wakes: samples.reduce((n, r) => n + r.woken.length, 0), requests: samples.reduce((n, r) => n + r.loads.length, 0) };
  }
  const base = stats("base"), fix = stats("fix");
  return { base, fix, speedup: base.elapsedMs / fix.elapsedMs, savedMs: base.cpuMs - fix.cpuMs,
    savedPercent: 100 * (1 - fix.cpuMs / base.cpuMs) };
}

async function main() {
  const { values } = parseArgs({ options: {
    base: { type: "string" }, fix: { type: "string" }, out: { type: "string" },
    pairs: { type: "string", default: "10" }, tabs: { type: "string", default: "10,50,100,250,500" },
    "until-close": { type: "boolean", default: false }, workload: { type: "string", default: "both" }, visible: { type: "boolean", default: false }, help: { type: "boolean" },
  } });
  if (values.help) return console.log("node merge-windows.mjs --base Base.app --fix Fix.app --out DIR [--visible] [--until-close] [--workload mixed|awake|both] [--pairs 10] [--tabs 10,50,100,250,500]");
  assert(["mixed", "awake", "both"].includes(values.workload));
  const fractions = { mixed: [0.9], awake: [0], both: [0.9, 0] }[values.workload];
  const pairs = Number(values.pairs), sizes = values.tabs.split(",").map(Number);
  assert(Number.isSafeInteger(pairs) && pairs > 0);
  assert(sizes.every(n => Number.isSafeInteger(n) && n > 0 && n % 10 === 0));
  if (process.platform !== "darwin") throw new Error("Run this benchmark on macOS");
  const apps = { base: realpathSync(values.base), fix: realpathSync(values.fix) };
  for (const app of Object.values(apps)) assert(existsSync(join(app, "Contents/Frameworks/Chromium Framework.framework")));
  const out = resolve(values.out);
  mkdirSync(out, { recursive: true });
  const probe = join(out, "acperf");
  const samples = join(out, "samples.jsonl");
  writeFileSync(samples, "", { flag: "wx" });
  execFileSync("swiftc", ["-O", join(import.meta.dirname, "acperf.swift"), "-o", probe]);
  const requests = [];
  const server = localPages(requests);
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  try {
    for (const count of sizes) for (const fraction of fractions) {
      const asleep = count * fraction;
      const rows = [];
      const session = seed("http://127.0.0.1:" + server.address().port, count, asleep);
      for (let pair = 0; pair < pairs; pair++) {
        for (const side of pair % 2 ? ["fix", "base"] : ["base", "fix"]) {
          requests.length = 0;
          const row = { count, asleep, pair, side, visible: values.visible, ...await run(apps[side], session, probe, requests, values.visible, values["until-close"]) };
          appendFileSync(samples, JSON.stringify(row) + "\n");
          rows.push(row);
          console.error(count, asleep, pair, side, row.elapsedMs, row.woken.length, row.loads.length);
          if (side === "fix") {
            assert(row.keptSelection && !row.woken.length && !row.loads.length, "merge regression");
            assert(row.activations.every(id => id === "t-seed"), "activated a moved tab");
          }
        }
      }
      console.log(JSON.stringify({ count, asleep, pairs, visible: values.visible, ...summary(rows) }));
    }
  } finally {
    server.close();
    forgetApps(Object.values(apps));
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) await main();
