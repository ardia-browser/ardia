import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  CONTROL_PROTOCOL,
  DEFAULT_FPS,
  LAUNCHSERVICES_HELPER,
  MAX_DATA_DIR_BYTES,
  SCENARIOS,
  buildPlan,
  executePlan,
  makeBadgePng,
  parseArgs,
  pickTapVideo,
} from "./film-flow-lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const cli = join(here, "film-flow");

const EXPECTED_SCENARIOS = [
  "omnibox",
  "sidebar",
  "settings-updates",
  "settings-general",
  "split-view",
  "update-button",
];

function runCliProc(args, env = {}) {
  return spawnSync(process.execPath, [cli, ...args], {
    encoding: "utf8",
    env: { ...process.env, ...env },
  });
}

function makeFakeLsRegister(dir) {
  const log = join(dir, "lsregister.log");
  const tool = join(dir, "lsregister");
  const installed = join(dir, "Installed/Ardia.app");
  mkdirSync(join(installed, "Contents"), { recursive: true });
  writeFileSync(log, "");
  writeFileSync(
    tool,
    `#!/usr/bin/env bash\nprintf '%s\\0' "$*" >> ${JSON.stringify(log)}\nexit 0\n`,
  );
  chmodSync(tool, 0o755);
  return {
    tool,
    installed,
    calls: () => readFileSync(log, "utf8").split("\0").filter(Boolean),
  };
}

function createFakeApp(appPath) {
  mkdirSync(join(appPath, "Contents/MacOS"), { recursive: true });
  writeFileSync(join(appPath, "Contents/Info.plist"), "<plist/>");
  return appPath;
}

test("--list and --list --json expose the declarative scenario catalog at 60fps", () => {
  const textRes = runCliProc(["--list"]);
  assert.equal(textRes.status, 0, textRes.stderr);
  for (const name of EXPECTED_SCENARIOS) {
    assert.match(textRes.stdout, new RegExp(`\\b${name}\\b`));
  }

  const jsonRes = runCliProc(["--list", "--json"]);
  assert.equal(jsonRes.status, 0, jsonRes.stderr);
  const catalog = JSON.parse(jsonRes.stdout);
  assert.deepEqual(
    catalog.map((item) => item.name).sort(),
    [...EXPECTED_SCENARIOS].sort(),
  );
  for (const item of catalog) {
    assert.equal(item.fps, DEFAULT_FPS);
    assert.ok(item.route.startsWith("ardia://"), `${item.name} route`);
    assert.ok(item.steps.length > 0, `${item.name} steps`);
    assert.ok(item.keyframes.length >= 2, `${item.name} keyframes`);
  }
});

test("--help exits 0 and invalid CLI arguments or unknown scenarios exit non-zero", () => {
  const help = runCliProc(["--help"]);
  assert.equal(help.status, 0, help.stderr);
  assert.match(help.stdout, /scripts\/agent\/film-flow --list/);

  const unknown = runCliProc([
    "--scenario",
    "nonexistent-flow",
    "--before",
    "/tmp/before/Ardia.app",
    "--after",
    "/tmp/after/Ardia.app",
    "--out",
    "/tmp/out.mp4",
    "--dry-run",
  ]);
  assert.notEqual(unknown.status, 0);
  assert.match(unknown.stderr, /unknown scenario "nonexistent-flow"/);

  const missing = runCliProc(["--scenario", "omnibox", "--dry-run"]);
  assert.notEqual(missing.status, 0);
  assert.match(missing.stderr, /--before, --after, and --out are required/);

  const badMode = runCliProc([
    "--scenario",
    "omnibox",
    "--before",
    "/tmp/before/Ardia.app",
    "--after",
    "/tmp/after/Ardia.app",
    "--out",
    "/tmp/out.mp4",
    "--mode",
    "sepia",
    "--dry-run",
  ]);
  assert.notEqual(badMode.status, 0);
  assert.match(badMode.stderr, /--mode must be one of dark\|light\|both/);

  const installed = runCliProc([
    "--scenario",
    "omnibox",
    "--before",
    "/Applications/Ardia.app",
    "--after",
    "/tmp/after/Ardia.app",
    "--out",
    "/tmp/out.mp4",
    "--dry-run",
  ]);
  assert.notEqual(installed.status, 0);
  assert.match(installed.stderr, /refusing installed app bundle/);
});

test("--dry-run --json resolves hidden launch env, ffmpeg side-by-side filter graph, and LaunchServices cleanup", () => {
  const res = runCliProc([
    "--scenario",
    "update-button",
    "--before",
    "/tmp/builds/before/Ardia.app",
    "--after",
    "/tmp/builds/after/Ardia.app",
    "--out",
    "/tmp/proof/update-button.mp4",
    "--mode",
    "both",
    "--dry-run",
    "--json",
  ]);
  assert.equal(res.status, 0, res.stderr);
  const plan = JSON.parse(res.stdout);

  assert.equal(plan.scenario.name, "update-button");
  assert.equal(plan.scenario.fps, 60);
  assert.deepEqual(plan.modes, ["dark", "light"]);
  assert.equal(plan.passes.length, 2);
  assert.ok(plan.concat, "mode=both emits concat step");
  assert.equal(plan.concat.outPath, resolve("/tmp/proof/update-button.mp4"));

  const userHome = realpathSync(homedir());
  for (const pass of plan.passes) {
    for (const side of [pass.before, pass.after]) {
      assert.equal(side.openCommand[0], "open");
      assert.equal(side.openCommand[1], "-g");
      assert.equal(side.openCommand[2], "-n");
      assert.equal(side.env.ARDIA_BACKGROUND, "1");
      assert.equal(side.env.ARDIA_TEST_INPUT, "1");
      assert.equal(side.env.ARDIA_TEST_PENDING_UPDATE, "99.0.0");
      assert.ok(side.env.ARDIA_FRAME_TAP.startsWith(side.env.ARDIA_DATA_DIR));
      assert.ok(side.env.ARDIA_DATA_DIR.startsWith(`${userHome}/`), `data dir under home: ${side.env.ARDIA_DATA_DIR}`);
      assert.ok(
        Buffer.byteLength(side.env.ARDIA_DATA_DIR) <= MAX_DATA_DIR_BYTES,
        `data dir <= ${MAX_DATA_DIR_BYTES} bytes: ${side.env.ARDIA_DATA_DIR}`,
      );
      assert.equal(side.sessionSeed.settings.appearance, pass.mode);
      assert.equal(side.sessionSeed.settings.cliControl, true);
    }
    assert.match(pass.sideBySide.filterGraph, /scale2ref=/);
    assert.match(pass.sideBySide.filterGraph, /fps=60/);
    assert.match(pass.sideBySide.filterGraph, /hstack=inputs=2/);
    assert.match(pass.sideBySide.filterGraph, /overlay=/);
    assert.doesNotMatch(pass.sideBySide.filterGraph, /drawtext/);
    assert.equal(pass.keyframes.length, SCENARIOS["update-button"].keyframes.length);
  }

  assert.equal(plan.cleanup.launchServices.command, "bash");
  assert.equal(plan.cleanup.launchServices.args[0], LAUNCHSERVICES_HELPER);
  assert.equal(plan.cleanup.launchServices.args[1], "forget");
  assert.equal(plan.cleanup.launchServices.args.slice(2).length, 4);

  const humanDryRun = runCliProc([
    "--scenario",
    "omnibox",
    "--before",
    "/tmp/builds/before/Ardia.app",
    "--after",
    "/tmp/builds/after/Ardia.app",
    "--out",
    "/tmp/proof/omnibox.mp4",
    "--dry-run",
  ]);
  assert.equal(humanDryRun.status, 0, humanDryRun.stderr);
  assert.match(humanDryRun.stdout, /ARDIA_BACKGROUND=1/);
  assert.match(humanDryRun.stdout, /ARDIA_TEST_INPUT=1/);
  assert.match(humanDryRun.stdout, /ARDIA_FRAME_TAP/);
  assert.match(humanDryRun.stdout, /launchservices\.sh forget/);
});

test("executePlan drives split-view end-to-end with mock runner, stitches side-by-side video and keyframes, and cleans up", async () => {
  const work = realpathSync(mkdtempSync(join(tmpdir(), "ff-e2e-")));
  const scratchBase = join(homedir(), "ardia-scratch", `ff-t-${process.pid}-${Date.now().toString(36).slice(-4)}`);
  const outDir = join(work, "out");
  const outMp4 = join(outDir, "split-proof.mp4");
  const beforeSrc = createFakeApp(join(work, "src/before/Ardia.app"));
  const afterSrc = createFakeApp(join(work, "src/after/Ardia.app"));
  const ls = makeFakeLsRegister(work);

  try {
    const options = parseArgs([
      "--scenario",
      "split-view",
      "--before",
      beforeSrc,
      "--after",
      afterSrc,
      "--out",
      outMp4,
      "--mode",
      "dark",
      "--scratch-root",
      scratchBase,
    ]);
    const plan = buildPlan(options, { runId: "e2e1" });

    const launched = [];
    const rpcLog = [];
    const ffmpegCalls = [];
    const order = [];
    let tick = 1000;

    const result = await executePlan(plan, {
      now: () => (tick += 50),
      waitMs: async () => {},
      prepareAppCopy: (sourceApp, copyDir) => {
        const copy = join(copyDir, "Ardia.app");
        createFakeApp(copy);
        return copy;
      },
      launchApp: async ({ appCopy, env }) => {
        launched.push({ appCopy, env });
        writeFileSync(join(env.ARDIA_DATA_DIR, "ArdiaControl.sock"), "mock");
        mkdirSync(env.ARDIA_FRAME_TAP, { recursive: true });
        writeFileSync(join(env.ARDIA_FRAME_TAP, "window-0-0.mp4"), Buffer.from("ftypmp42mockvideo"));
      },
      connectSocket: async (socketPath) => {
        let tabSeq = 0;
        return {
          request: async (_id, method, params) => {
            rpcLog.push({ socketPath, method, params });
            if (method === "hello") return { app: "Ardia", version: "0.2.99", protocol: CONTROL_PROTOCOL };
            if (method === "status") return { started: true, windows: 1, engine: "chromium" };
            if (method === "new_tab") return { tab: `tab-${++tabSeq}`, window: "w1" };
            if (method === "splits.create") return { id: "split-1", tabs: params.tabs };
            if (method === "splits.resize") return { id: params.split, sizes: params.sizes };
            if (method === "quit") return { quitting: true };
            return { ok: true };
          },
          close: () => {},
        };
      },
      listPids: () => [],
      runFfmpeg: (args) => {
        ffmpegCalls.push(args);
        const target = args.at(-1);
        mkdirSync(dirname(target), { recursive: true });
        writeFileSync(target, Buffer.from("mock-ffmpeg-output"));
        return { status: 0 };
      },
      forgetLaunchServices: (paths, helperPath) => {
        order.push("forget");
        for (const p of paths) assert.equal(existsSync(p), true, `bundle must still exist during forget: ${p}`);
        const res = spawnSync("bash", [helperPath, "forget", ...paths], {
          encoding: "utf8",
          env: { ...process.env, ARDIA_LSREGISTER: ls.tool, ARDIA_INSTALLED_APP: ls.installed },
        });
        assert.equal(res.status, 0, res.stderr);
        return res;
      },
      removeDir: (dir) => {
        order.push("remove");
        rmSync(dir, { recursive: true, force: true });
      },
    });

    assert.equal(launched.length, 2);
    for (const run of launched) {
      assert.equal(run.env.ARDIA_BACKGROUND, "1");
      assert.equal(run.env.ARDIA_TEST_INPUT, "1");
      assert.ok(run.env.ARDIA_FRAME_TAP.endsWith("/tap"));
    }

    const splitCreateCalls = rpcLog.filter((entry) => entry.method === "splits.create");
    assert.equal(splitCreateCalls.length, 2);
    assert.deepEqual(splitCreateCalls[0].params, { tabs: ["tab-1", "tab-2"], orientation: "horizontal" });
    const splitResizeCalls = rpcLog.filter((entry) => entry.method === "splits.resize");
    assert.equal(splitResizeCalls.length, 2);
    assert.deepEqual(splitResizeCalls[0].params, { split: "split-1", sizes: [0.65, 0.35] });

    assert.equal(ffmpegCalls.length, 1 + SCENARIOS["split-view"].keyframes.length);
    const sideBySideCall = ffmpegCalls[0];
    assert.ok(sideBySideCall.includes("-filter_complex"));
    assert.ok(sideBySideCall.some((arg) => arg.includes("hstack=inputs=2")));
    assert.equal(sideBySideCall.at(-1), outMp4);
    assert.equal(existsSync(outMp4), true);

    assert.equal(result.keyframes.length, SCENARIOS["split-view"].keyframes.length);
    for (const kf of result.keyframes) {
      assert.equal(existsSync(kf.path), true);
    }

    assert.deepEqual(order, ["forget", "remove"]);
    assert.equal(existsSync(plan.scratchRoot), false);
    const lsCalls = ls.calls();
    assert.equal(lsCalls.filter((line) => line.startsWith("-u ")).length, 2);
    assert.equal(lsCalls.at(-1), `-f ${ls.installed}`);
  } finally {
    rmSync(work, { recursive: true, force: true });
    rmSync(scratchBase, { recursive: true, force: true });
  }
});

test("executePlan still forgets LaunchServices and deletes scratch dirs when a step fails", async () => {
  const work = realpathSync(mkdtempSync(join(tmpdir(), "ff-fail-")));
  const scratchBase = join(homedir(), "ardia-scratch", `ff-f-${process.pid}-${Date.now().toString(36).slice(-4)}`);
  const beforeSrc = createFakeApp(join(work, "src/before/Ardia.app"));
  const afterSrc = createFakeApp(join(work, "src/after/Ardia.app"));
  const ls = makeFakeLsRegister(work);

  try {
    const options = parseArgs([
      "--scenario",
      "omnibox",
      "--before",
      beforeSrc,
      "--after",
      afterSrc,
      "--out",
      join(work, "out/omnibox.mp4"),
      "--mode",
      "dark",
      "--scratch-root",
      scratchBase,
    ]);
    const plan = buildPlan(options, { runId: "fail1" });
    let launchCount = 0;
    const killed = [];
    const cleanupOrder = [];
    let tick = 1000;

    await assert.rejects(
      () =>
        executePlan(plan, {
          now: () => (tick += 50),
          waitMs: async () => {},
          prepareAppCopy: (_src, copyDir) => createFakeApp(join(copyDir, "Ardia.app")),
          launchApp: async ({ env }) => {
            launchCount += 1;
            writeFileSync(join(env.ARDIA_DATA_DIR, "ArdiaControl.sock"), "mock");
            mkdirSync(env.ARDIA_FRAME_TAP, { recursive: true });
            writeFileSync(join(env.ARDIA_FRAME_TAP, "window-0-0.mp4"), Buffer.from("ftypmp42mock"));
          },
          connectSocket: async () => {
            const side = launchCount;
            return {
              request: async (_id, method) => {
                if (method === "hello") return { app: "Ardia", version: "0.2.99", protocol: CONTROL_PROTOCOL };
                if (method === "status") return { started: true, windows: 1 };
                if (side === 2 && method === "input") throw new Error("injected synthetic input failure");
                return { ok: true, quitting: true };
              },
              close: () => {},
            };
          },
          listPids: () => (launchCount === 2 ? [999991] : []),
          isAlive: (pid) => pid === 999991 && !killed.includes(pid),
          killPid: (pid) => killed.push(pid),
          forgetLaunchServices: (paths, helperPath) => {
            cleanupOrder.push("forget");
            assert.equal(paths.length, 2, "both before and after copies must be unregistered");
            for (const p of paths) assert.equal(existsSync(p), true, `copy must exist before forget: ${p}`);
            return spawnSync("bash", [helperPath, "forget", ...paths], {
              encoding: "utf8",
              env: { ...process.env, ARDIA_LSREGISTER: ls.tool, ARDIA_INSTALLED_APP: ls.installed },
            });
          },
          removeDir: (dir) => {
            cleanupOrder.push("remove");
            rmSync(dir, { recursive: true, force: true });
          },
        }),
      /injected synthetic input failure/,
    );

    assert.deepEqual(cleanupOrder, ["forget", "remove"]);
    assert.equal(existsSync(plan.scratchRoot), false);
    assert.ok(killed.includes(999991), "lingering pid terminated on failure");
    const lsCalls = ls.calls();
    assert.equal(lsCalls.filter((line) => line.startsWith("-u ")).length, 2);
    assert.equal(lsCalls.at(-1), `-f ${ls.installed}`);
  } finally {
    rmSync(work, { recursive: true, force: true });
    rmSync(scratchBase, { recursive: true, force: true });
  }
});

test("executePlan supports --mode both by running dark and light passes, concatenating into --out, and forgetting all copies", async () => {
  const work = realpathSync(mkdtempSync(join(tmpdir(), "ff-both-")));
  const scratchBase = join(homedir(), "ardia-scratch", `ff-b-${process.pid}-${Date.now().toString(36).slice(-4)}`);
  const outMp4 = join(work, "out/sidebar-both.mp4");
  const beforeSrc = createFakeApp(join(work, "src/before/Ardia.app"));
  const afterSrc = createFakeApp(join(work, "src/after/Ardia.app"));
  const ls = makeFakeLsRegister(work);

  try {
    const options = parseArgs([
      "--scenario",
      "sidebar",
      "--before",
      beforeSrc,
      "--after",
      afterSrc,
      "--out",
      outMp4,
      "--mode",
      "both",
      "--scratch-root",
      scratchBase,
    ]);
    const plan = buildPlan(options, { runId: "both1" });
    const ffmpegCalls = [];
    const seededAppearances = [];
    let tick = 1000;

    const result = await executePlan(plan, {
      now: () => (tick += 50),
      waitMs: async () => {},
      prepareAppCopy: (_src, copyDir) => createFakeApp(join(copyDir, "Ardia.app")),
      launchApp: async ({ env }) => {
        const seeded = JSON.parse(readFileSync(join(env.ARDIA_DATA_DIR, "session.json"), "utf8"));
        seededAppearances.push(seeded.settings.appearance);
        writeFileSync(join(env.ARDIA_DATA_DIR, "ArdiaControl.sock"), "mock");
        mkdirSync(env.ARDIA_FRAME_TAP, { recursive: true });
        writeFileSync(join(env.ARDIA_FRAME_TAP, "window-0-0.mp4"), Buffer.from("ftypmp42mock"));
      },
      connectSocket: async () => ({
        request: async (_id, method) => {
          if (method === "hello") return { app: "Ardia", version: "0.2.99", protocol: CONTROL_PROTOCOL };
          if (method === "status") return { started: true, windows: 1 };
          return { ok: true, quitting: true };
        },
        close: () => {},
      }),
      listPids: () => [],
      runFfmpeg: (args) => {
        ffmpegCalls.push(args);
        const target = args.at(-1);
        mkdirSync(dirname(target), { recursive: true });
        writeFileSync(target, Buffer.from("mock-ffmpeg-output"));
        return { status: 0 };
      },
      forgetLaunchServices: (paths, helperPath) =>
        spawnSync("bash", [helperPath, "forget", ...paths], {
          encoding: "utf8",
          env: { ...process.env, ARDIA_LSREGISTER: ls.tool, ARDIA_INSTALLED_APP: ls.installed },
        }),
    });

    assert.deepEqual(seededAppearances, ["dark", "dark", "light", "light"]);
    assert.equal(result.videos.length, 2);
    assert.equal(result.keyframes.length, SCENARIOS.sidebar.keyframes.length * 2);
    assert.equal(ffmpegCalls.at(-1).includes("concat"), true);
    assert.equal(ffmpegCalls.at(-1).at(-1), outMp4);
    assert.equal(existsSync(outMp4), true);
    assert.equal(existsSync(plan.scratchRoot), false);
    assert.equal(ls.calls().filter((line) => line.startsWith("-u ")).length, 4);
    assert.equal(ls.calls().at(-1), `-f ${ls.installed}`);
  } finally {
    rmSync(work, { recursive: true, force: true });
    rmSync(scratchBase, { recursive: true, force: true });
  }
});

test("pickTapVideo selects settings vs main window streams and makeBadgePng produces a valid PNG", () => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "ff-tap-")));
  try {
    writeFileSync(join(dir, "window-0-0.mp4"), Buffer.from("main0"));
    writeFileSync(join(dir, "window-0-1.mp4"), Buffer.from("main1-longer"));
    writeFileSync(join(dir, "window-1-0.mp4"), Buffer.from("settings0"));
    assert.equal(pickTapVideo(dir, "main"), join(dir, "window-0-1.mp4"));
    assert.equal(pickTapVideo(dir, "settings"), join(dir, "window-1-0.mp4"));

    const png = makeBadgePng("BEFORE DARK");
    assert.deepEqual([...png.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
    assert.equal(png.subarray(12, 16).toString("ascii"), "IHDR");
    assert.ok(png.includes(Buffer.from("IDAT", "ascii")));
    assert.ok(png.includes(Buffer.from("IEND", "ascii")));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
