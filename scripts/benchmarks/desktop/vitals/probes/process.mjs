import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { descendants, kindOf, processRows } from "../../processes.mjs";
import { medianOrNull } from "../../median.mjs";

export const groups = ["browser", "gpu", "network", "storage", "extensions", "renderers"];

export function groupOf(kind) {
  if (groups.includes(kind)) return kind;
  return ({ "gpu-process": "gpu", "utility:network": "network", "utility:storage": "storage", extension: "extensions", renderer: "renderers" })[kind] ?? "other";
}

export function memoryGroups(memory) {
  const result = Object.fromEntries(groups.map((name) => [name, 0]));
  for (const [kind, mb] of Object.entries(memory.kinds)) {
    const group = groupOf(kind);
    result[group] = (result[group] ?? 0) + mb;
  }
  return { ...result, N: memory.processes };
}

export function groupMedians(samples) {
  const valid = samples.filter((m) => m?.valid !== false && m?.kinds && Number.isFinite(m.totalMB)).map(memoryGroups);
  if (!valid.length) return null;
  const keys = [...new Set(valid.flatMap(Object.keys))];
  return Object.fromEntries(keys.map((key) => [key, medianOrNull(valid.map((m) => m[key] ?? 0))]));
}

export function parseStat(line) {
  const fields = line.slice(line.lastIndexOf(")") + 2).trim().split(/\s+/);
  return { ppid: +fields[1], ticks: +fields[11] + +fields[12], started: +fields[19] };
}

const read = (file) => readFileSync(file, "utf8");
const field = (text, name) => Number(text.match(new RegExp(`^${name}\\s*:\\s*(\\d+)`, "m"))?.[1]);

export function linuxUsage(root, pid, hz, at = Date.now()) {
  const file = (name) => read(join(root, String(pid), name));
  try {
    const { ticks, started } = parseStat(file("stat"));
    const kind = kindOf(file("cmdline").replaceAll("\0", " "));
    const rollup = file("smaps_rollup");
    const footprint = field(rollup, "Pss") * 1024;
    const switches = field(file("sched"), "nr_switches");
    const privateDirty = field(rollup, "Private_Dirty") * 1024;
    const rssAnon = field(file("status"), "RssAnon") * 1024;
    if (parseStat(file("stat")).started !== started || !Number.isFinite(footprint)) return null;
    if (![started, ticks, switches].every(Number.isFinite) || !(hz > 0)) throw new Error(`missing Linux CPU or scheduler counters for ${pid}`);
    return { pid, started, kind, at, footprint, privateDirty, rssAnon, cpuNs: ticks * 1e9 / hz, idleWakeups: switches, interruptWakeups: 0 };
  } catch (e) {
    if (["ENOENT", "ESRCH"].includes(e.code)) return null;
    throw e;
  }
}

export function macUsage(rows, output) {
  const kinds = new Map(rows.map((r) => [r.pid, kindOf(r.command)]));
  return output.trim().split("\n").filter(Boolean).map((line) => JSON.parse(line))
    .filter((u) => kinds.has(u.pid)).map((u) => ({ ...u, kind: kinds.get(u.pid) }));
}

export function processProbe({ acperf, root = "/proc", hz, platform = process.platform } = {}) {
  if (platform === "linux") hz ??= +execFileSync("getconf", ["CLK_TCK"], { encoding: "utf8" });
  return (pid, app) => {
    let usage;
    if (platform === "darwin") {
      const rows = processRows();
      const tree = new Set([pid, ...descendants(pid, rows).map((r) => r.pid)]);
      const prefixes = [app, app.replace(/^\/private/, "")].map((path) => path + "/Contents/");
      for (const r of rows) if (!tree.has(r.pid) && prefixes.some((prefix) => r.command.startsWith(prefix))) {
        tree.add(r.pid);
        for (const child of descendants(r.pid, rows)) tree.add(child.pid);
      }
      const mine = rows.filter((r) => tree.has(r.pid));
      usage = macUsage(mine, acperf("rusage", ...mine.map((p) => String(p.pid))));
    } else {
      const rows = [];
      for (const name of readdirSync(root).filter((n) => /^\d+$/.test(n))) {
        try {
          rows.push({ pid: +name, ...parseStat(read(join(root, name, "stat"))) });
        } catch (e) {
          if (!["ENOENT", "ESRCH", "EACCES"].includes(e.code)) throw e;
        }
      }
      usage = [pid, ...descendants(pid, rows).map((p) => p.pid)].map((p) => linuxUsage(root, p, hz)).filter(Boolean);
    }
    if (!usage.some((u) => u.pid === pid)) throw new Error("browser exited or its footprint is unavailable");
    return usage;
  };
}

export function footprint(usage) {
  const kinds = {};
  for (const u of usage) kinds[u.kind] = (kinds[u.kind] ?? 0) + u.footprint / 2 ** 20;
  return { totalMB: Object.values(kinds).reduce((a, b) => a + b, 0), kinds, processes: usage.length };
}

export function usageDelta(a, b) {
  const before = new Map(a.map((u) => [u.pid, u]));
  const kinds = {};
  const total = { cpu: 0, wakeups: 0 };
  let power = 0, matched = 0;
  for (const u of b) {
    const p = before.get(u.pid);
    if (!p || u.started !== p.started || u.at <= p.at) continue;
    matched++;
    const secs = (u.at - p.at) / 1000;
    const cpu = ((u.cpuNs - p.cpuNs) / 1e9 / secs) * 100;
    const wakeups = (u.idleWakeups + u.interruptWakeups - p.idleWakeups - p.interruptWakeups) / secs;
    const k = (kinds[u.kind] ??= { cpu: 0, wakeups: 0, count: 0 });
    k.cpu += cpu;
    k.wakeups += wakeups;
    k.count++;
    total.cpu += cpu;
    total.wakeups += wakeups;
    power += (u.energyNj - p.energyNj) / 1e6 / secs;
  }
  if (!matched) throw new Error("no matching process samples");
  if (Number.isFinite(power)) total.milliwatts = power;
  return { total, kinds, processes: b.length, matched };
}
