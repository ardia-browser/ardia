import assert from "node:assert/strict";
import test from "node:test";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { footprint, groupMedians, linuxUsage, macUsage, memoryGroups, processProbe, usageDelta } from "./process.mjs";

const commands = ["browser", "--type=gpu-process", "--type=utility --utility-sub-type=network.mojom.NetworkService",
  "--type=utility --utility-sub-type=storage.mojom.StorageService", "--type=renderer --extension-process", "--type=renderer"];

test("acperf physical footprint and PID accounting include all six process groups", () => {
  const rows = commands.map((command, i) => ({ command, pid: i + 1 }));
  const snapshot = macUsage(rows, rows.map(({ pid }) => JSON.stringify({ pid, footprint: pid * 2 ** 20, resident: 1 })).join("\n"));
  const m = footprint(snapshot);
  assert.equal(m.totalMB, 21);
  assert.deepEqual(memoryGroups(m), { browser: 1, gpu: 2, network: 3, storage: 4, extensions: 5, renderers: 6, N: 6 });
  assert.deepEqual(groupMedians([m, { ...m, valid: false, processes: 99 }]), memoryGroups(m));
  const before = { pid: 1, at: 1000, cpuNs: 0, idleWakeups: 1, interruptWakeups: 0, energyNj: 0 };
  const after = { ...before, at: 3000, cpuNs: 1e8, idleWakeups: 5, interruptWakeups: 2, energyNj: 6e6 };
  assert.deepEqual(usageDelta([before], [after]).total, { cpu: 5, wakeups: 3, milliwatts: 3 });
  assert.throws(() => usageDelta([before], [{ ...after, started: 2 }]), /no matching/);
});

test("Linux reads PSS, private dirty, anonymous RSS, switches and jiffies from a live tree only", (t) => {
  const root = mkdtempSync(join(tmpdir(), "vitals-proc-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [i, cmd] of [...commands, "other"].entries()) {
    const pid = 100 + i, dir = join(root, String(pid));
    mkdirSync(dir);
    const stat = Array(20).fill("0");
    Object.assign(stat, { 0: "R", 1: i === 0 || i === 6 ? "1" : "100", 11: "30", 12: "20", 19: "234" });
    writeFileSync(join(dir, "stat"), `${pid} (Tab ) helper) ${stat.join(" ")}`);
    writeFileSync(join(dir, "cmdline"), cmd.replaceAll(" ", "\0") + "\0");
    writeFileSync(join(dir, "smaps_rollup"), "Pss: 1024 kB\nPrivate_Dirty: 256 kB\n");
    writeFileSync(join(dir, "status"), "RssAnon:\t512 kB\n");
    writeFileSync(join(dir, "sched"), "nr_switches   :   211\n");
  }
  const read = processProbe({ platform: "linux", root, hz: 250 });
  const snapshot = read(100);
  assert.deepEqual(memoryGroups(footprint(snapshot)), { browser: 1, gpu: 1, network: 1, storage: 1, extensions: 1, renderers: 1, N: 6 });
  assert.equal(snapshot[0].cpuNs, 2e8);
  assert.equal(snapshot[0].idleWakeups, 211);
  assert.equal(snapshot[0].rssAnon, 512 * 1024);
  assert.equal(snapshot[0].privateDirty, 256 * 1024);
  rmSync(join(root, "101/stat"));
  assert.equal(linuxUsage(root, 101, 250), null);
  assert.equal(read(100).length, 5);
  assert.throws(() => read(500), /exited/);
});
