import { afterEach, describe, expect, test } from "bun:test";
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { diagnoseHungProcess, discoverTestFiles, fileFailed, matchGlob, noTestsMatched, parseRunnerArgs, runSuite } from "../scripts/test-runner.ts";
import { killPidIfCommandMatches } from "./reap-pid.ts";

const TS_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const cleanups: (() => void)[] = [];

afterEach(() => {
  for (const fn of cleanups.splice(0).reverse()) {
    try {
      fn();
    } catch {}
  }
});

function makeScratch(prefix: string): string {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));
  cleanups.push(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

async function until(check: () => boolean, ms: number): Promise<boolean> {
  const deadline = performance.now() + ms;
  while (performance.now() < deadline) {
    if (check()) return true;
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  return check();
}

describe("package.json test runner guard", () => {
  test("no package.json script uses bun test --parallel, avoiding Bun 1.3.14 isolate+spawnSync deadlocks", () => {
    const pkg = JSON.parse(fs.readFileSync(path.join(TS_DIR, "package.json"), "utf8")) as { scripts?: Record<string, string> };
    const scripts = pkg.scripts ?? {};
    for (const [name, command] of Object.entries(scripts)) {
      expect(command, `script ${name} must not use bun test --parallel`).not.toMatch(/\bbun\s+test\b[^\n]*--parallel\b/);
    }
    expect(scripts["test"]).toContain("scripts/test-runner.ts");
    expect(scripts["test:parity"]).toContain("scripts/test-runner.ts");
  });
});

describe("test-runner argument and glob handling", () => {
  test("matchGlob matches exact paths, wildcards, and recursive prefixes", () => {
    expect(matchGlob("tests/parity/parity.test.ts", "tests/parity/**")).toBe(true);
    expect(matchGlob("tests/parity/sub/a.test.ts", "tests/parity/**")).toBe(true);
    expect(matchGlob("tests/parity.test.ts", "tests/parity/**")).toBe(false);
    expect(matchGlob("tests/m3/replay-corpus.test.ts", "tests/m3/replay-corpus.test.ts")).toBe(true);
    expect(matchGlob("tests/m3/other.test.ts", "tests/m3/replay-corpus.test.ts")).toBe(false);
    expect(matchGlob("tests/a1.test.ts", "tests/a?.test.ts")).toBe(true);
    expect(matchGlob("tests/a12.test.ts", "tests/a?.test.ts")).toBe(false);
  });

  test("parseRunnerArgs parses flags, env overrides, and forwards bun test args", () => {
    const parsed = parseRunnerArgs(
      ["--root=./tests", "--exclude=tests/parity/**", "--jobs=4", "--file-timeout=12000", "--post-summary-grace=2500", "-t", "smoke", "--", "--bail"],
      {},
      TS_DIR,
    );
    expect(parsed.roots).toEqual(["./tests"]);
    expect(parsed.excludes).toEqual(["tests/parity/**"]);
    expect(parsed.jobs).toBe(4);
    expect(parsed.fileTimeoutMs).toBe(12_000);
    expect(parsed.postSummaryGraceMs).toBe(2_500);
    expect(parsed.bunArgs).toEqual(["-t", "smoke", "--bail"]);

    const fromEnv = parseRunnerArgs(
      ["--root", "./tests"],
      { ARDIA_TEST_JOBS: "3", ARDIA_TEST_FILE_TIMEOUT_MS: "45000", ARDIA_TEST_POST_SUMMARY_GRACE_MS: "3500" },
      TS_DIR,
    );
    expect(fromEnv.jobs).toBe(3);
    expect(fromEnv.fileTimeoutMs).toBe(45_000);
    expect(fromEnv.postSummaryGraceMs).toBe(3_500);

    expect(() => parseRunnerArgs(["--jobs=0"], {}, TS_DIR)).toThrow("invalid --jobs");
    expect(() => parseRunnerArgs(["--jobs="], {}, TS_DIR)).toThrow("invalid --jobs");
    expect(() => parseRunnerArgs(["--jobs", ""], {}, TS_DIR)).toThrow("invalid --jobs");
    expect(() => parseRunnerArgs(["--file-timeout="], {}, TS_DIR)).toThrow("invalid --file-timeout");
    expect(() => parseRunnerArgs(["--file-timeout=2147483648"], {}, TS_DIR)).toThrow("exceeds maximum");
    expect(() => parseRunnerArgs(["--post-summary-grace=2147483648"], {}, TS_DIR)).toThrow("exceeds maximum");
    expect(parseRunnerArgs([], { ARDIA_TEST_JOBS: "", ARDIA_TEST_FILE_TIMEOUT_MS: "", ARDIA_TEST_POST_SUMMARY_GRACE_MS: "" }, TS_DIR).jobs).toBeGreaterThan(0);
    expect(() => parseRunnerArgs(["--file-timeout=abc"], {}, TS_DIR)).toThrow("invalid --file-timeout");
  });

  test("parseRunnerArgs keeps the values of bun test flags out of the file list and refuses in-process parallelism", () => {
    const parsed = parseRunnerArgs(["--preload", "./setup.ts", "--seed", "7", "--reporter=dots", "tests/a.test.ts"], {}, TS_DIR);
    expect(parsed.bunArgs).toEqual(["--preload", "./setup.ts", "--seed", "7", "--reporter=dots"]);
    expect(parsed.explicitPaths).toEqual(["tests/a.test.ts"]);
    expect(() => parseRunnerArgs(["--seed"], {}, TS_DIR)).toThrow("--seed requires a value");
    expect(() => parseRunnerArgs(["--parallel"], {}, TS_DIR)).toThrow("--parallel is not supported");
    expect(() => parseRunnerArgs(["--parallel=4"], {}, TS_DIR)).toThrow("--parallel is not supported");
    expect(() => parseRunnerArgs(["--isolate"], {}, TS_DIR)).toThrow("--isolate is not supported");
  });

  test("discoverTestFiles excludes ignored paths and orders larger files first", () => {
    const dir = makeScratch("ardia-tr-disc-");
    fs.mkdirSync(path.join(dir, "tests", "parity"), { recursive: true });
    fs.mkdirSync(path.join(dir, "tests", "m3"), { recursive: true });
    fs.writeFileSync(path.join(dir, "tests", "small.test.ts"), "export {};\n");
    fs.writeFileSync(path.join(dir, "tests", "large.test.ts"), `${"x".repeat(512)}\n`);
    fs.writeFileSync(path.join(dir, "tests", "helper.ts"), "export {};\n");
    fs.writeFileSync(path.join(dir, "tests", "parity", "skip.test.ts"), "export {};\n");
    fs.writeFileSync(path.join(dir, "tests", "m3", "replay-corpus.test.ts"), "export {};\n");

    const found = discoverTestFiles({
      roots: ["./tests"],
      explicitPaths: [],
      excludes: ["tests/parity/**", "tests/m3/replay-corpus.test.ts"],
      cwd: dir,
    });
    expect(found).toEqual(["tests/large.test.ts", "tests/small.test.ts"]);

    const explicit = discoverTestFiles({
      roots: ["./tests"],
      explicitPaths: ["tests/small.test.ts"],
      excludes: ["tests/parity/**"],
      cwd: dir,
    });
    expect(explicit).toEqual(["tests/small.test.ts"]);
  });
});

describe("test cleanup only kills the process it started", () => {
  test("killPidIfCommandMatches leaves a live process alone when its command does not match, and kills it when it does", async () => {
    const child = spawn("/bin/sleep", ["37"], { stdio: "ignore" });
    const pid = child.pid as number;
    cleanups.push(() => {
      if (alive(pid)) process.kill(pid, "SIGKILL");
    });
    const exited = new Promise((resolve) => child.once("exit", resolve));
    expect(killPidIfCommandMatches(pid, /^not-sleep/)).toBe(false);
    expect(alive(pid)).toBe(true);
    expect(killPidIfCommandMatches(pid, /sleep 37$/)).toBe(true);
    await exited;
    expect(killPidIfCommandMatches(pid, /sleep 37$/)).toBe(false);
    expect(killPidIfCommandMatches(process.pid, /./)).toBe(false);
    expect(killPidIfCommandMatches("12", /./)).toBe(false);
  });
});

describe("test-runner process isolation, timeout, and pipe hygiene", () => {
  test("runs passing and failing files in separate processes and reports failures accurately", async () => {
    const dir = makeScratch("ardia-tr-basic-");
    fs.writeFileSync(
      path.join(dir, "ok.test.ts"),
      'import { expect, test } from "bun:test";\ntest("passes", () => { expect(2 + 2).toBe(4); });\n',
    );
    fs.writeFileSync(
      path.join(dir, "bad.test.ts"),
      'import { expect, test } from "bun:test";\ntest("fails", () => { expect(1).toBe(2); });\n',
    );

    const suite = await runSuite(["ok.test.ts", "bad.test.ts"], {
      cwd: dir,
      jobs: 2,
      fileTimeoutMs: 20_000,
      bunArgs: [],
    });
    expect(suite.abortedSignal).toBeNull();
    const byFile = new Map(suite.results.map((r) => [r.file, r]));
    expect(fileFailed(byFile.get("ok.test.ts")!)).toBe(false);
    expect(fileFailed(byFile.get("bad.test.ts")!)).toBe(true);
    expect(byFile.get("bad.test.ts")!.code).not.toBe(0);
  }, 30_000);

  test("a name filter that matches nothing in one file does not fail that file, as with a single bun test process", async () => {
    const dir = makeScratch("ardia-tr-filter-");
    fs.writeFileSync(
      path.join(dir, "match.test.ts"),
      'import { expect, test } from "bun:test";\ntest("needle passes", () => { expect(1).toBe(1); });\n',
    );
    fs.writeFileSync(
      path.join(dir, "other.test.ts"),
      'import { expect, test } from "bun:test";\ntest("haystack fails", () => { expect(1).toBe(2); });\n',
    );
    fs.writeFileSync(
      path.join(dir, "bad.test.ts"),
      'import { expect, test } from "bun:test";\ntest("needle fails", () => { expect(1).toBe(2); });\n',
    );

    const suite = await runSuite(["match.test.ts", "other.test.ts", "bad.test.ts"], {
      cwd: dir,
      jobs: 3,
      fileTimeoutMs: 20_000,
      bunArgs: ["-t", "needle"],
    });
    const byFile = new Map(suite.results.map((r) => [r.file, r]));
    expect([fileFailed(byFile.get("match.test.ts")!), noTestsMatched(byFile.get("match.test.ts")!)]).toEqual([false, false]);
    expect([fileFailed(byFile.get("other.test.ts")!), noTestsMatched(byFile.get("other.test.ts")!)]).toEqual([false, true]);
    expect([fileFailed(byFile.get("bad.test.ts")!), noTestsMatched(byFile.get("bad.test.ts")!)]).toEqual([true, false]);
  }, 30_000);

  async function diagnoseRows(rows: string[], followUp = "", timeoutMs?: number, afterSnapshot = ""): Promise<string> {
    const dir = makeScratch("ardia-tr-ps-");
    fs.writeFileSync(path.join(dir, "ps.rows"), rows.join("\n"));
    const script = ['#!/bin/sh', 'if [ "$1" = "-p" ]; then', followUp || 'exec /bin/cat "$0.rows"', 'fi', '/bin/cat "$0.rows"', afterSnapshot];
    fs.writeFileSync(path.join(dir, "ps"), script.join("\n"), { mode: 0o755 });
    const oldPath = process.env.PATH;
    process.env.PATH = dir;
    try {
      return (await diagnoseHungProcess(9000101, timeoutMs)) ?? "";
    } finally {
      if (oldPath === undefined) delete process.env.PATH;
      else process.env.PATH = oldPath;
    }
  }

  test("ps ancestry needs a delimited PGID but no status or command", async () => {
    const rows = ["9000103 9000102 8 S grand", "9000101 1 9000101 S worker"];
    const ids = "  9000102  9000101  987";
    for (const end of ["", " ", " S", " Ss+", " Ss+  "]) {
      const diagnostics = await diagnoseRows([...rows, ids + end], "exit 0");
      const commands = diagnostics.split("\n").slice(1).map((line) => line.split("cmd=")[1]);
      expect(commands).toEqual(end ? ["grand", "worker"] : ["worker"]);
    }
    const unrelated = await diagnoseRows([...rows, "9000102 2 9000101"], "exit 0");
    expect(unrelated).not.toContain("cmd=grand");
  });

  test("ps ancestry survives a timeout or a resumed page ending inside the status", async () => {
    const grand = "9000103 9000102 8 S grand";
    const worker = "9000101 1 9000101 S worker";
    const parent = "9000102 9000101 987 S";
    const padding = "7000000 1 7 S ".padEnd(4096 - grand.length - worker.length - parent.length - 3, "x");
    const rows = [grand, worker, padding, parent];
    const stalled = await diagnoseRows(rows, "exit 0", 500, "exec /bin/sleep 5");
    expect(stalled.split("\n").slice(1).map((line) => line.split("cmd=")[1])).toEqual(["grand", "worker"]);
    const resumed = await diagnoseRows(rows, "exit 0", 1500, "/bin/sleep 0.05; echo 's+ parent🙂'");
    expect(resumed).toContain("stat=Ss+ cmd=parent🙂");
    expect(resumed).toContain("cmd=grand");
  });

  test("diagnoses a worker and its process tree after large ps output", async () => {
    const rows = [
      "9000104 9000103 9000104 S grandchild",
      ...Array.from({ length: 1024 }, (_, i) => `${1000 + i} 1 1 S unrelated ${"x".repeat(512)}`),
      "9000101 1 9000101 S bun test hang.test.ts",
      "9000102 1 9000101 S group member",
      "9000103 9000101 9000103 S detached child",
    ];
    const diagnostics = await diagnoseRows(rows);
    expect(diagnostics).toContain("processes:");
    expect(diagnostics).toContain("pid=9000101 ppid=1 pgid=9000101 stat=S cmd=bun test hang.test.ts");
    expect(diagnostics).toContain("cmd=group member");
    expect(diagnostics).toContain("cmd=detached child");
    expect(diagnostics).toContain("cmd=grandchild");
    expect(diagnostics).not.toContain("unrelated");
  });

  test("keeps detached descendants after unrelated ps rows with non-init parents", async () => {
    const diagnostics = await diagnoseRows([
      ...Array.from({ length: 9000 }, (_, i) => `${10000 + i} 2 2 S unrelated process with arguments`),
      "9000103 9000102 8 S grandchild",
      "9000102 9000101 9 S child",
      "9000101 1 9000101 S worker",
    ]);
    expect(diagnostics).toContain("cmd=grandchild");
    expect(diagnostics).not.toContain("unrelated");
  });

  test("selects the first 32 ps rows after resolving a reversed process tree", async () => {
    const diagnostics = await diagnoseRows([
      ...Array.from({ length: 128 }, (_, i) => `${9000102 + i} ${9000101 + i} 8 S child${i + 1}`).reverse(),
      "9000101 1 9000101 S worker",
    ]);
    expect(diagnostics.split("\n").slice(1).map((line) => line.split("cmd=")[1])).toEqual(
      Array.from({ length: 32 }, (_, i) => `child${128 - i}`),
    );
  });

  test("keeps an early ps row linked by a child after 32 matches", async () => {
    const diagnostics = await diagnoseRows([
      "9000103 9000102 8 S grandchild",
      "9000101 1 9000101 S worker",
      ...Array.from({ length: 31 }, (_, i) => `${10000 + i} 1 9000101 S peer${i}`),
      "9000102 9000101 9 S child",
    ]);
    expect(diagnostics).toContain("cmd=grandchild");
    expect(diagnostics).toContain("cmd=peer29");
    expect(diagnostics).not.toContain("cmd=peer30");
  });

  test("preserves long Unicode commands in ps rows", async () => {
    const prefix = "9000101 1 9000101 S ";
    const command = "x".repeat(2047 - prefix.length) + "🙂" + "y".repeat(1000);
    expect(await diagnoseRows([prefix + command])).toContain(`cmd=${command}`);
  });

  function uncachedRows(count: number): string[] {
    return [
      "101 2 2 S ".padEnd(131069, "x"),
      "102 2 2 S ".padEnd(131069, "x"),
      ...Array.from({ length: count }, (_, i) => `${9000103 + i} 9000102 8 S g${i}`),
      "9000102 9000101 9 S child",
      "9000101 1 9000101 S worker",
    ];
  }

  for (const [name, followUp] of [["empty", "exit 0"], ["stalled", "exec /bin/sleep 5"]] as const) {
    test(`ps recovery keeps captured rows after a lookup returns ${name}`, async () => {
      const diagnostics = await diagnoseRows(uncachedRows(32), followUp, 500);
      expect(diagnostics).toContain("cmd=child");
      expect(diagnostics).toContain("cmd=worker");
    });
  }

  test("partial ps recovery fills available slots in snapshot order for every recovery count", async () => {
    const rows = [
      ...uncachedRows(32),
      ...Array.from({ length: 30 }, (_, i) => `${9000200 + i} 9000101 9 S d${i}`),
    ];
    const captured = ["child", "worker", ...Array.from({ length: 30 }, (_, i) => `d${i}`)];
    for (let count = 0; count <= 32; count++) {
      const recovered = rows.slice(2, 2 + count).reverse();
      const followUp = [...recovered.map((row) => `echo "${row}"`), "exit 0"].join("\n");
      const diagnostics = await diagnoseRows(rows, followUp);
      const expected = [...Array.from({ length: count }, (_, i) => `g${i}`), ...captured];
      expect(diagnostics.split("\n").slice(1).map((line) => line.split("cmd=")[1])).toEqual(expected.slice(0, 32));
    }
  }, 30_000);

  test("partial ps recovery keeps later rows when a selected child is cached", async () => {
    const diagnostics = await diagnoseRows(uncachedRows(31), "exit 1");
    expect(diagnostics).toContain("cmd=child");
    expect(diagnostics).toContain("cmd=worker");
  });

  test("partial ps recovery keeps captured rows when a lookup stalls after mismatches", async () => {
    const diagnostics = await diagnoseRows(uncachedRows(32), [
      'echo "9000105 1 8 S reparented"',
      'echo "9000104 9000102 77 S changed"',
      'echo "9000103 9000102 8 S first"',
      "exec /bin/sleep 5",
    ].join("\n"), 500);
    expect(diagnostics.split("\n").slice(1).map((line) => line.split("cmd=")[1])).toEqual(["first", "child", "worker"]);
  });

  for (const bytes of [0, 1, 2, 3, 4]) {
    test(`ps recovery requires a usable command after ${bytes} bytes of the first emoji`, async () => {
      const rows = uncachedRows(1);
      const children = Array.from({ length: 30 }, (_, i) => `d${i}`);
      rows.splice(-1, 0, ...children.map((name, i) => `${9000200 + i} 9000101 9 S ${name}`));
      const encoded = ["\\360", "\\237", "\\231", "\\202"].slice(0, bytes).join("");
      const diagnostics = await diagnoseRows(rows, `printf '9000103 9000102 8 S ${encoded}'; exec /bin/sleep 5`, 500);
      const expected = ["child", ...children, "worker"];
      if (bytes === 4) expected.unshift("🙂");
      expect(diagnostics.split("\n").slice(1).map((line) => line.split("cmd=")[1])).toEqual(expected.slice(0, 32));
    });
  }

  test("rows without a usable command still link descendants without taking output slots", async () => {
    const diagnostics = await diagnoseRows([
      "9000103 9000102 8 S grandchild",
      "9000102 9000101 9 S ",
      ...Array.from({ length: 32 }, (_, i) => `${9000200 + i} 9000101 9 S   `),
      "9000101 1 9000101 S worker",
    ], 'echo "9000102 9000101 9 S   "; exit 0');
    expect(diagnostics.split("\n").slice(1).map((line) => line.split("cmd=")[1])).toEqual(["grandchild", "worker"]);
  });

  test("ps recovery accepts a usable command after a blank reply for the same PID", async () => {
    const diagnostics = await diagnoseRows(uncachedRows(1), [
      'echo "9000103 9000102 8 S   "',
      'echo "9000103 9000102 8 S recovered"',
      'echo "9000101 1 9000101 S "',
      "exit 0",
    ].join("\n"));
    expect(diagnostics.split("\n").slice(1).map((line) => line.split("cmd=")[1])).toEqual(["recovered", "child", "worker"]);
  });

  test("ps recovery rejects a changed process group", async () => {
    const diagnostics = await diagnoseRows(uncachedRows(1), 'echo "9000103 9000102 77 R replacement"; exit 0');
    expect(diagnostics).toContain("cmd=worker");
    expect(diagnostics).not.toContain("replacement");
  });

  test("ps recovery drops incomplete UTF-8 at the line limit", async () => {
    const line = "9000101 1 9000101 S ".padEnd(262142, "z");
    const diagnostics = await diagnoseRows([line + "🙂OK"]);
    expect(diagnostics.endsWith("zzz")).toBe(true);
  });

  test("ps recovery drops incomplete UTF-8 when the lookup stalls", async () => {
    const diagnostics = await diagnoseRows(uncachedRows(1), "printf '9000103 9000102 8 S cut\\360\\237'; exec /bin/sleep 5", 500);
    expect(diagnostics).toContain("cmd=cut\n");
  });

  test("enforces per-file timeout and reaps the hung worker's child process group", async () => {
    const dir = makeScratch("ardia-tr-timeout-");
    const pidFile = path.join(dir, "child.pid");
    cleanups.push(() => {
      try {
        const pid = Number(fs.readFileSync(pidFile, "utf8").trim());
        if (pid > 0 && alive(pid)) process.kill(pid, "SIGKILL");
      } catch {}
    });
    fs.writeFileSync(
      path.join(dir, "hang.test.ts"),
      [
        'import { test } from "bun:test";',
        'import { spawn } from "node:child_process";',
        'import fs from "node:fs";',
        'test("hangs with a child in its process group", async () => {',
        '  const child = spawn("/bin/sleep", ["60"], { stdio: "ignore" });',
        `  fs.writeFileSync(${JSON.stringify(pidFile)}, String(child.pid));`,
        "  await new Promise(() => {});",
        "}, 60_000);",
        "",
      ].join("\n"),
    );

    const suite = await runSuite(["hang.test.ts"], {
      cwd: dir,
      jobs: 1,
      fileTimeoutMs: 800,
      killEscalationMs: 300,
      bunArgs: [],
    });
    const res = suite.results[0]!;
    expect(res.timedOut).toBe(true);
    expect(res.hungAfterReport).toBe(false);
    expect(fileFailed(res)).toBe(true);
    expect(res.elapsedMs).toBeLessThan(10_000);
    expect(res.diagnostics).not.toBeNull();
    expect(res.diagnostics).toContain("processes:");
    expect(res.diagnostics).toContain("sleep");
    expect(fs.existsSync(pidFile)).toBe(true);
    const childPid = Number(fs.readFileSync(pidFile, "utf8").trim());
    expect(childPid).toBeGreaterThan(0);
    expect(await until(() => !alive(childPid), 3_000)).toBe(true);
  }, 30_000);

  test("kills a worker that hangs after reporting its test summary and diagnoses open handles and children", async () => {
    const dir = makeScratch("ardia-tr-post-summary-");
    const pidFile = path.join(dir, "child.pid");
    cleanups.push(() => {
      try {
        const pid = Number(fs.readFileSync(pidFile, "utf8").trim());
        if (pid > 0 && alive(pid)) process.kill(pid, "SIGKILL");
      } catch {}
    });
    const fakeScript = path.join(dir, "fake-worker.js");
    fs.writeFileSync(
      fakeScript,
      [
        'const { spawn } = require("node:child_process");',
        'const fs = require("node:fs");',
        'const net = require("node:net");',
        'const server = net.createServer();',
        'server.listen(0, "127.0.0.1", () => {',
        '  const child = spawn("/bin/sleep", ["60"], { stdio: "ignore" });',
        `  fs.writeFileSync(${JSON.stringify(pidFile)}, String(child.pid));`,
        '  process.stderr.write("(pass) simulated test [1.00ms]\\n\\n 1 pass\\n 0 fail\\nRan 1 test across 1 file. [10.00ms]\\n");',
        '});',
        'setInterval(() => {}, 1000);',
        "",
      ].join("\n"),
    );
    const fakeBun = path.join(dir, "fake-bun");
    fs.writeFileSync(fakeBun, `#!/bin/sh\nexec ${JSON.stringify(process.execPath)} ${JSON.stringify(fakeScript)}\n`, { mode: 0o755 });
    fs.writeFileSync(path.join(dir, "post-hang.test.ts"), "export {};\n");

    const suite = await runSuite(["post-hang.test.ts"], {
      bunPath: fakeBun,
      cwd: dir,
      jobs: 1,
      fileTimeoutMs: 30_000,
      postSummaryGraceMs: 400,
      killEscalationMs: 300,
      bunArgs: [],
    });
    const res = suite.results[0]!;
    expect(res.timedOut).toBe(true);
    expect(res.hungAfterReport).toBe(true);
    expect(fileFailed(res)).toBe(true);
    expect(res.elapsedMs).toBeLessThan(10_000);
    expect(res.diagnostics).not.toBeNull();
    expect(res.diagnostics).toContain("processes:");
    expect(res.diagnostics).toContain("sleep");
    expect(res.diagnostics).toContain("handles:");
    expect(fs.existsSync(pidFile)).toBe(true);
    const childPid = Number(fs.readFileSync(pidFile, "utf8").trim());
    expect(childPid).toBeGreaterThan(0);
    expect(await until(() => !alive(childPid), 3_000)).toBe(true);
  }, 30_000);

  test("destroying tracked server sockets lets server.close settle immediately even with an active peer", async () => {
    const sockets = new Set<net.Socket>();
    const server = net.createServer((socket) => {
      sockets.add(socket);
      socket.on("close", () => sockets.delete(socket));
      socket.on("error", () => {});
    });
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    const port = (server.address() as net.AddressInfo).port;
    const client = net.connect(port, "127.0.0.1");
    client.on("error", () => {});
    cleanups.push(() => client.destroy());
    await new Promise<void>((resolve) => client.once("connect", resolve));
    expect(await until(() => sockets.size === 1, 2_000)).toBe(true);
    const started = performance.now();
    for (const socket of sockets) socket.destroy();
    sockets.clear();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    expect(performance.now() - started).toBeLessThan(1_000);
  });

  test("does not hang after a worker exits when a detached grandchild holds stdout open", async () => {
    const dir = makeScratch("ardia-tr-pipe-");
    const pidFile = path.join(dir, "grandchild.pid");
    cleanups.push(() => {
      try {
        const pid = Number(fs.readFileSync(pidFile, "utf8").trim());
        if (pid > 0 && alive(pid)) process.kill(pid, "SIGKILL");
      } catch {}
    });
    fs.writeFileSync(
      path.join(dir, "leak-fd.test.ts"),
      [
        'import { expect, test } from "bun:test";',
        'import { spawn } from "node:child_process";',
        'import fs from "node:fs";',
        'test("spawns a detached grandchild inheriting stdout", () => {',
        '  const child = spawn("/bin/sleep", ["60"], { detached: true, stdio: ["ignore", "inherit", "ignore"] });',
        `  fs.writeFileSync(${JSON.stringify(pidFile)}, String(child.pid));`,
        "  child.unref();",
        "  expect(child.pid).toBeGreaterThan(0);",
        "});",
        "",
      ].join("\n"),
    );

    const suite = await runSuite(["leak-fd.test.ts"], {
      cwd: dir,
      jobs: 1,
      fileTimeoutMs: 10_000,
      postExitDrainMs: 250,
      bunArgs: [],
    });
    const res = suite.results[0]!;
    expect(fileFailed(res)).toBe(false);
    expect(res.drainedAfterExit).toBe(true);
    expect(res.elapsedMs).toBeLessThan(5_000);
  }, 30_000);
});
