import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const slotScript = join(here, "browser_slot.py");
const workflow = readFileSync(join(here, "../../.github/workflows/linux.yml"), "utf8");
const scratch = mkdtempSync(join(tmpdir(), "browser-slot-test-"));
after(() => rmSync(scratch, { recursive: true, force: true }));

function slot(args, env = {}) {
  return spawnSync("python3", ["-I", slotScript, ...args], { encoding: "utf8", env: { ...process.env, ...env } });
}

function waitFor(test, what) {
  const deadline = Date.now() + 30_000;
  return new Promise((resolveWait, rejectWait) => {
    const poll = () => {
      if (test()) return resolveWait();
      if (Date.now() >= deadline) return rejectWait(new Error(`timed out waiting for ${what}`));
      setTimeout(poll, 20);
    };
    poll();
  });
}

function exitOf(child) {
  return new Promise((resolveExit) => child.on("exit", (code) => resolveExit(code)));
}

async function runJobs(name, slots, jobs, releaseWhenRunning) {
  const root = join(scratch, name);
  const running = join(root, "running");
  const seen = join(root, "seen");
  const release = join(root, "release");
  mkdirSync(running, { recursive: true });
  mkdirSync(seen, { recursive: true });
  const body = 'mkdir "$RUN/$JOB" && ls "$RUN" | wc -l | tr -d " " > "$SEEN/$JOB" && while [ ! -e "$RELEASE" ]; do sleep 0.02; done && rmdir "$RUN/$JOB"';
  const children = Array.from({ length: jobs }, (_, job) =>
    spawn("python3", ["-I", slotScript, "--dir", join(root, "slots"), "--slots", String(slots), "--poll", "0.02", "--", "sh", "-c", body], {
      env: { ...process.env, RUN: running, SEEN: seen, RELEASE: release, JOB: String(job) },
      stdio: ["ignore", "ignore", "pipe"],
    }),
  );
  const exits = children.map(exitOf);
  await waitFor(() => readdirSync(running).length >= releaseWhenRunning, `${releaseWhenRunning} jobs running at once`);
  writeFileSync(release, "");
  const codes = await Promise.all(exits);
  const counts = readdirSync(seen).map((job) => Number(readFileSync(join(seen, job), "utf8")));
  return { codes, counts };
}

test("half the CPUs, at least one, are browser slots, and ARDIA_BROWSER_SLOTS overrides it", () => {
  for (const [cpus, slots] of [[1, 1], [2, 1], [3, 1], [4, 2], [8, 4], [16, 8]]) {
    const result = slot(["--print-slots", "--cpus", String(cpus)]);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout.trim(), String(slots), `${cpus} CPUs`);
  }
  assert.equal(slot(["--print-slots"], { ARDIA_BROWSER_SLOTS: "3" }).stdout.trim(), "3");
  assert.equal(slot(["--print-slots", "--slots", "5"], { ARDIA_BROWSER_SLOTS: "3" }).stdout.trim(), "5");
});

test("the command's exit status comes back, and a signal death exits 128 plus the signal", () => {
  const dir = join(scratch, "status");
  assert.equal(slot(["--dir", dir, "--", "sh", "-c", "exit 7"]).status, 7);
  assert.equal(slot(["--dir", dir, "--", "sh", "-c", "kill -TERM $$"]).status, 143);
  assert.equal(slot(["--dir", dir, "--", "true"]).status, 0);
  assert.notEqual(slot(["--dir", dir]).status, 0);
});

test("with two slots no more than two commands ever run at once, and every one still runs", async () => {
  const { codes, counts } = await runJobs("two", 2, 5, 2);
  assert.deepEqual(codes, [0, 0, 0, 0, 0]);
  assert.equal(counts.length, 5);
  assert.ok(Math.max(...counts) <= 2, `a command started beside ${Math.max(...counts) - 1} others: ${counts}`);
});

test("with as many slots as commands they all run at once", async () => {
  const { codes, counts } = await runJobs("all", 4, 4, 4);
  assert.deepEqual(codes, [0, 0, 0, 0]);
  assert.equal(counts.length, 4);
});

test("a slot whose holder was killed is free again", () => {
  const dir = join(scratch, "killed");
  const killed = slot(["--dir", dir, "--slots", "1", "--", "sh", "-c", "kill -KILL $$"]);
  assert.equal(killed.status, 137);
  assert.ok(existsSync(join(dir, "slot-0")));
  assert.equal(slot(["--dir", dir, "--slots", "1", "--", "true"]).status, 0);
});

test("every Ardia a Linux workflow step starts in the background holds a browser slot", () => {
  const launches = workflow.split("\n").filter((line) => /node scripts\/linux\/(?:smoke-gpui|drm-check)\.mjs\b.*&\s*$/.test(line));
  assert.ok(launches.length >= 6, `expected the release step's six background checks, found ${launches.length}`);
  const unslotted = launches.filter((line) => !line.includes('"${browser_slot[@]}" timeout '));
  assert.deepEqual(unslotted.map((line) => line.trim()), [], "background Ardia launches must run through browser_slot.py, or they starve each other on a 4-vCPU runner");
  assert.match(workflow, /browser_slot=\(python3 -I scripts\/linux\/browser_slot\.py --dir "\$RUNNER_TEMP\/browser-slots" --\)/);
});
