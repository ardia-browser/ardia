import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import { ServerResponse } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  CONTROL_PROTOCOL,
  DEFAULT_FPS,
  DEFAULT_FRAME,
  HIGH_FPS,
  LAUNCHSERVICES_HELPER,
  MAX_DATA_DIR_BYTES,
  SCENARIOS,
  SLOW_PAGE,
  bundleShortVersion,
  buildSessionSeed,
  buildSideBySideFilterGraph,
  UsageError,
  assertMotionCoverage,
  assertSomethingMoves,
  FOOTAGE_SAMPLE,
  inspectFootage,
  buildPlan,
  clampKeyframeSec,
  computeSyncOffsets,
  executePlan,
  serveBurstyPage,
  serveSlowPage,
  getScenario,
  makeBadgePng,
  motionIntervals,
  parseArgs,
  pickTapVideo,
  actionForSide,
  paramsForSide,
  requestWithFallback,
  requestOrSkipClosedWindow,
  resolveWarmBefore,
} from "./film-flow-lib.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const cli = join(here, "film-flow");

const EXPECTED_SCENARIOS = [
  "settings-page",
  "settings-tab-keys",
  "sidebar-grain",
  "omnibox",
  "sidebar",
  "sidebar-peek",
  "sidebar-peek-corners",
  "sidebar-peek-corners-classic",
  "sidebar-outer-edge",
  "ntp-whats-sent",
  "settings-updates",
  "settings-general",
  "settings-profile-theme",
  "group-merge",
  "group-header",
  "peek",
  "split-view",
  "profile-switch",
  "swipe-history",
  "page-overlays",
  "update-button",
  "minimalism-top-tabs",
  "media-marquee",
  "settings-strip-modes",
  "settings-filter-lists",
  "page-loading",
  "page-loading-bursts",
  "tab-clone",
  "tab-hover-card-glass",
  "close-last-tab-home",
  "settings-rule-drag",
  "cmd-t-pinned",
  "little-ardia",
  "close-second-window",
  "incognito-rock-mode",
];

process.env.ARDIA_FILM_PLATFORM = "darwin";

test("tab-hover-card-glass aims both moves at the first row below the toolbar-aligned divider", () => {
  const scenario = SCENARIOS["tab-hover-card-glass"];
  const seed = buildSessionSeed({ scenario, mode: "light" });
  assert.deepEqual(seed.windows[0].frame, DEFAULT_FRAME);
  assert.deepEqual(seed.tabs.map((tab) => tab.pinned), [false]);
  const firstRowTop = 54;
  const toolbarBottom = 9 + 41;
  const dividerHeight = 21;
  const rowHeight = 34;
  const lift = Math.max(0, firstRowTop + dividerHeight / 2 - toolbarBottom);
  const y = Math.round(firstRowTop - lift + dividerHeight + rowHeight / 2);
  const hover = scenario.actions.find((step) => step.label === "hover-tab");
  assert.deepEqual(hover.params.actions, [{ type: "move", x: 90, y }, { type: "move", x: 100, y }]);
});

test("a step with a fallback asks the older method when the newer one fails, and renames what it answers", async () => {
  const asked = [];
  const client = {
    async request(id, method, params) {
      asked.push({ id, method, params });
      if (method === "tabs.clone") throw new Error("unknown_method: tabs.clone");
      return { id: "tab-9", window: "w-1" };
    },
  };
  let next = 0;
  const action = SCENARIOS["tab-clone"].actions.find((step) => step.method === "tabs.clone");
  const saved = { page: { tab: "tab-1" } };
  const answer = await requestWithFallback(client, () => next++, action, { tab: "tab-1" }, saved);
  assert.deepEqual(asked.map((call) => call.method), ["tabs.clone", "tabs.duplicate"]);
  assert.deepEqual(asked[1].params, { tab: "tab-1" });
  assert.equal(answer.tabId, "tab-9");
  assert.equal(answer.fellBackTo, "tabs.duplicate");
  const strict = { method: "tabs.clone" };
  await assert.rejects(requestWithFallback(client, () => next++, strict, {}, saved), /unknown_method/);
  const refusing = { async request(_id, method) { if (method === "tabs.clone") throw new Error("refused: Tab tab-1 wasn't cloned"); return { id: "tab-9" }; } };
  await assert.rejects(requestWithFallback(refusing, () => next++, action, {}, saved), /refused/, "a build that has tabs.clone never hides its failure behind tabs.duplicate");
  const missing = { async request(_id, method) { if (method === "tabs.clone") throw new Error("unknown_method: tabs.clone"); return { id: "tab-9" }; } };
  await assert.rejects(
    requestWithFallback(missing, () => next++, actionForSide(action, "after"), {}, saved),
    /unknown_method/,
    "the After build must answer tabs.clone itself, never film tabs.duplicate in its place",
  );
  assert.equal(actionForSide(action, "before"), action, "Before keeps its compatibility path");
  const direct = { async request() { return { tabId: "tab-3" }; } };
  assert.deepEqual(await requestWithFallback(direct, () => next++, action, {}, saved), { tabId: "tab-3" });
});

test("Before can aim the same step at the old layout while After keeps the scenario's params", () => {
  const press = { type: "rpc", method: "input", params: { actions: [{ type: "click", x: 10, y: 20 }] } };
  const aimed = { ...press, beforeParams: { actions: [{ type: "click", x: 30, y: 40 }] } };
  assert.deepEqual(paramsForSide(aimed, "before"), aimed.beforeParams);
  assert.deepEqual(paramsForSide(aimed, "after"), press.params);
  assert.deepEqual(paramsForSide(press, "before"), press.params);
  assert.deepEqual(paramsForSide({ type: "rpc", method: "status" }, "after"), {});
});

test("a scenario that holds its frames pads both sides so a static window still spans the scenario", () => {
  const held = buildSideBySideFilterGraph({ holdSec: 27 });
  assert.match(held, /\[0:v\]setpts=PTS-STARTPTS,fps=60,tpad=stop_mode=clone:stop_duration=27,setsar=1\[left_t\]/);
  assert.match(held, /\[1:v\]setpts=PTS-STARTPTS,fps=60,tpad=stop_mode=clone:stop_duration=27,setsar=1\[right_t\]/);
  assert.doesNotMatch(buildSideBySideFilterGraph(), /tpad/);
  const holds = { "settings-page": 2, "settings-filter-lists": 27, "settings-profile-theme": 2, "close-last-tab-home": 9, "little-ardia": 2 };
  for (const [name, seconds] of Object.entries(holds)) assert.equal(SCENARIOS[name].holdSec, seconds);
  for (const name of EXPECTED_SCENARIOS.filter((scenario) => !(scenario in holds))) {
    assert.equal(SCENARIOS[name].holdSec, undefined, `${name} keeps its own length`);
  }
});

test("bundleShortVersion reads the version a filmed app reports", () => {
  const plist = "<dict>\n\t<key>CFBundleShortVersionString</key>\n\t<string>0.3.0</string>\n</dict>";
  assert.equal(bundleShortVersion(plist), "0.3.0");
  assert.equal(bundleShortVersion("<dict></dict>"), null);
});

test("only ntp-whats-sent seeds an undecided sharing choice so the New Tab ask shows", () => {
  for (const name of EXPECTED_SCENARIOS) {
    const telemetry = SCENARIOS[name].seed?.telemetry;
    if (name === "ntp-whats-sent") {
      assert.deepEqual(telemetry, { sharing: false, installId: null });
      assert.equal(SCENARIOS[name].seed.releaseNotesSeen, true);
    } else {
      assert.equal(telemetry, undefined, name);
    }
  }
});

function scratchFolder(t, base = tmpdir()) {
  const dir = realpathSync(mkdtempSync(join(base, "ff-test-")));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function makeShortFixtureHome(t) {
  return scratchFolder(t, existsSync("/tmp") ? "/tmp" : tmpdir());
}

function dryRunArgs(scenario, ...extra) {
  return ["--scenario", scenario, "--before", "/tmp/builds/before/Ardia.app", "--after", "/tmp/builds/after/Ardia.app", "--out", "/tmp/proof/out.mp4", "--dry-run", ...extra];
}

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
    [
      "#!/usr/bin/env bash",
      `printf '%s\\0' "$*" >> ${JSON.stringify(log)}`,
      '[ "$1" = -u ] && [ -n "${ARDIA_TEST_FAIL_UNREGISTER:-}" ] && exit 1',
      "exit 0",
      "",
    ].join("\n"),
  );
  chmodSync(tool, 0o755);
  return {
    tool,
    installed,
    calls: () => readFileSync(log, "utf8").split("\0").filter(Boolean),
  };
}

function writeFfmpegTarget(args) {
  const target = args.at(-1);
  mkdirSync(dirname(target), { recursive: true });
  writeFileSync(target, Buffer.from("mock-ffmpeg-output"));
  return { status: 0 };
}

function createFakeApp(appPath) {
  mkdirSync(join(appPath, "Contents/MacOS"), { recursive: true });
  writeFileSync(join(appPath, "Contents/Info.plist"), "<plist/>");
  return appPath;
}

function forgetWith(ls, env = {}) {
  return (paths, helperPath) =>
    spawnSync("bash", [helperPath, "forget", "--strict", ...paths], {
      encoding: "utf8",
      env: { ...process.env, ARDIA_LSREGISTER: ls.tool, ARDIA_INSTALLED_APP: ls.installed, ...env },
    });
}

function prepareFilm(t, scenario, ...extra) {
  const home = makeShortFixtureHome(t);
  const work = scratchFolder(t);
  const scratchBase = join(home, "sc");
  const outMp4 = join(work, "out/film.mp4");
  mkdirSync(scratchBase);
  const args = [
    "--scenario", scenario,
    "--before", createFakeApp(join(work, "src/before/Ardia.app")),
    "--after", createFakeApp(join(work, "src/after/Ardia.app")),
    "--out", outMp4,
    "--scratch-root", scratchBase,
    ...extra,
  ];
  const plan = buildPlan(parseArgs(args), { runId: "run1", home });
  return { home, work, scratchBase, outMp4, args, plan, ls: makeFakeLsRegister(work) };
}

function filmDeps({ onLaunch = () => {}, onRequest = () => {}, ...changes } = {}) {
  let clock = 1000;
  return {
    now: () => clock,
    waitMs: async (ms) => {
      clock += ms;
    },
    prepareAppCopy: (_sourceApp, copyDir) => createFakeApp(join(copyDir, "Ardia.app")),
    launchApp: async (launch) => {
      writeFileSync(join(launch.env.ARDIA_DATA_DIR, "ArdiaControl.sock"), "mock");
      mkdirSync(launch.env.ARDIA_FRAME_TAP, { recursive: true });
      writeFileSync(join(launch.env.ARDIA_FRAME_TAP, "window-0-0.mp4"), "ftypmp42mock");
      onLaunch(launch);
    },
    connectSocket: async () => ({
      request: async (_id, method, params) => {
        const answer = onRequest(method, params);
        if (answer) return answer;
        if (method === "hello") return { app: "Ardia", version: "0.2.99", protocol: CONTROL_PROTOCOL };
        if (method === "status") return { started: true, windows: 1 };
        return { ok: true };
      },
      close: () => {},
    }),
    listPids: () => [],
    inspectFootage: () => ({ frames: 1, moves: true }),
    runFfmpeg: writeFfmpegTarget,
    forgetLaunchServices: () => ({ status: 0 }),
    ...changes,
  };
}

test("--list and --list --json expose the declarative scenario catalog at 60fps, and at 120fps for the tab fork", () => {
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
    assert.equal(item.fps, item.name === "tab-clone" ? HIGH_FPS : DEFAULT_FPS);
    assert.ok(/^(ardia:\/\/|https:\/\/example\.com\/)/.test(item.route), `${item.name} route`);
    assert.ok(item.steps.length > 0, `${item.name} steps`);
    assert.ok(item.keyframes.length >= 2, `${item.name} keyframes`);
  }
});

test("settings-page films the page named by --page, from another page and down by --scroll", (t) => {
  const fixtureHome = makeShortFixtureHome(t);
  const film = (...args) => runCliProc(dryRunArgs(...args, "--json"), { HOME: fixtureHome });
  const planned = (...args) => {
    const result = film("settings-page", ...args);
    assert.equal(result.status, 0, result.stderr);
    return JSON.parse(result.stdout);
  };
  const steps = (plan) => plan.passes[0].actions.filter((action) => action.type === "rpc").map((action) => action.params.url ?? action.params.actions[0].dy);
  const engine = planned("--page", "webEngine", "--scroll", "600");
  assert.equal(engine.scenario.window, "settings");
  assert.equal(engine.scenario.route, "ardia://settings/webEngine");
  assert.deepEqual(steps(engine), ["ardia://settings/general", "ardia://settings/webEngine", -600]);
  assert.equal(engine.passes[0].syncAnchor.label, "open-page");
  assert.equal(engine.passes[0].sideBySide.holdSec, 2);
  assert.deepEqual(engine.passes[0].keyframes.map((kf) => kf.label), ["another-page", "page", "scrolled"]);
  assert.deepEqual(steps(planned("--page", "General")), ["ardia://settings/tabs", "ardia://settings/General"]);

  for (const [args, says] of [
    [["settings-page"], /needs --page <name>/],
    [["settings-page", "--page", "../newtab"], /--page is a name such as/],
    [["settings-page", "--page", "tabs", "--scroll", "0"], /--scroll must be a whole number/],
    [["settings-page", "--page", "tabs", "--scroll", "far"], /--scroll must be a whole number/],
    [["omnibox", "--page", "tabs"], /are for scenario "settings-page", not "omnibox"/],
    [["omnibox", "--scroll", "5"], /are for scenario "settings-page", not "omnibox"/],
  ]) {
    const refused = film(...args);
    assert.equal(refused.status, 64, args.join(" "));
    assert.match(refused.stderr, says);
  }
});

test("--help exits 0 and invalid CLI arguments, unknown scenarios, and prototype names exit with usage error", (t) => {
  const env = { HOME: makeShortFixtureHome(t) };
  const help = runCliProc(["--help"], env);
  assert.equal(help.status, 0, help.stderr);
  assert.match(help.stdout, /scripts\/dev\/agent\/film-flow --list/);
  const scenarios = help.stdout.match(/^Scenarios: (.+)\.$/m);
  assert.deepEqual(scenarios?.[1].split(", ").sort(), [...EXPECTED_SCENARIOS].sort());

  const protoNames = ["constructor", "toString", "__proto__", "valueOf"];
  for (const name of protoNames) assert.throws(() => getScenario(name), UsageError);
  for (const [args, says] of [
    ...["nonexistent-flow", ...protoNames].map((name) => [dryRunArgs(name), new RegExp(`unknown scenario "${name}"`)]),
    [["--scenario", "omnibox", "--dry-run"], /--before, --after, and --out are required/],
    [dryRunArgs("omnibox", "--mode", "sepia"), /--mode must be one of dark\|light\|both/],
    [dryRunArgs("omnibox", "--before", "/Applications/Ardia.app"), /refusing installed app bundle/],
  ]) {
    const refused = runCliProc(args, env);
    assert.equal(refused.status, 64, args.join(" "));
    assert.match(refused.stderr, says);
  }
});

test("--dry-run --json resolves hidden launch env, ffmpeg side-by-side filter graph, and strict LaunchServices cleanup under a short fixture HOME", (t) => {
  const fixtureHome = makeShortFixtureHome(t);
  const res = runCliProc(dryRunArgs("update-button", "--mode", "both", "--json"), { HOME: fixtureHome });
  assert.equal(res.status, 0, res.stderr);
  const plan = JSON.parse(res.stdout);

  assert.equal(plan.scenario.name, "update-button");
  assert.equal(plan.scenario.fps, 60);
  assert.deepEqual(plan.modes, ["dark", "light"]);
  assert.equal(plan.passes.length, 2);
  assert.ok(plan.concat, "mode=both emits concat step");
  assert.equal(plan.concat.outPath, resolve("/tmp/proof/out.mp4"));

  for (const pass of plan.passes) {
    for (const side of [pass.before, pass.after]) {
      assert.deepEqual(side.openCommand.slice(0, 3), ["open", "-g", "-n"]);
      assert.deepEqual(side.openCommand.slice(-2), ["--args", "--disable-features=MediaRouter"]);
      assert.equal(side.env.ARDIA_BACKGROUND, "1");
      assert.equal(side.env.ARDIA_TEST_INPUT, "1");
      assert.equal(side.env.ARDIA_TEST_PENDING_UPDATE, "99.0.0");
      assert.ok(side.env.ARDIA_FRAME_TAP.startsWith(side.env.ARDIA_DATA_DIR));
      assert.ok(side.env.ARDIA_DATA_DIR.startsWith(`${fixtureHome}/`), `data dir under fixture home: ${side.env.ARDIA_DATA_DIR}`);
      assert.ok(
        Buffer.byteLength(side.env.ARDIA_DATA_DIR) <= MAX_DATA_DIR_BYTES,
        `data dir <= ${MAX_DATA_DIR_BYTES} bytes: ${side.env.ARDIA_DATA_DIR}`,
      );
      assert.equal(side.sessionSeed.settings.appearance, pass.mode);
      assert.equal(side.sessionSeed.settings.cliControl, true);
    }
    for (const part of [/setpts=PTS-STARTPTS/, /scale2ref=/, /fps=60/, /hstack=inputs=2/, /overlay=/]) {
      assert.match(pass.sideBySide.filterGraph, part);
    }
    assert.doesNotMatch(pass.sideBySide.filterGraph, /drawtext/);
    assert.equal(pass.keyframes.length, SCENARIOS["update-button"].keyframes.length);
  }

  assert.equal(plan.cleanup.launchServices.command, "bash");
  assert.deepEqual(plan.cleanup.launchServices.args.slice(0, 3), [LAUNCHSERVICES_HELPER, "forget", "--strict"]);
  assert.equal(plan.cleanup.launchServices.args.slice(3).length, 4);

  const humanDryRun = runCliProc(dryRunArgs("omnibox"), { HOME: fixtureHome });
  assert.equal(humanDryRun.status, 0, humanDryRun.stderr);
  for (const part of [/ARDIA_BACKGROUND=1/, /ARDIA_TEST_INPUT=1/, /ARDIA_FRAME_TAP/, /launchservices\.sh forget --strict/]) {
    assert.match(humanDryRun.stdout, part);
  }
});

test("long HOME exceeding the 82-byte socket-path boundary is rejected with a clear error", (t) => {
  const root = makeShortFixtureHome(t);
  const padLen = Math.max(10, 80 - Buffer.byteLength(root) - 1);
  const longHome = join(root, "h".repeat(padLen));
  mkdirSync(longHome, { recursive: true });
  assert.ok(Buffer.byteLength(longHome) >= 80);
  const res = runCliProc(dryRunArgs("omnibox"), { HOME: longHome });
  assert.notEqual(res.status, 0);
  assert.match(res.stderr, new RegExp(`<= ${MAX_DATA_DIR_BYTES} bytes`));
});

test("executePlan drives split-view end-to-end, omits deleted scratch paths from output, preserves existing --scratch-root, and cleans up only its run subdir", async (t) => {
  const { scratchBase, args, home, ls } = prepareFilm(t, "split-view", "--mode", "dark");
  const outMp4 = join(scratchBase, "split-proof.mp4");
  const plan = buildPlan(parseArgs([...args, "--out", outMp4]), { runId: "e2e1", home });
  mkdirSync(join(scratchBase, "existing-dir"));
  writeFileSync(join(scratchBase, "keep.txt"), "do-not-delete");
  writeFileSync(join(scratchBase, "existing-dir/nested.txt"), "still-here");

  const launched = [];
  const rpcLog = [];
  const ffmpegCalls = [];
  const order = [];
  const removedDirs = [];
  let tabSeq = 0;

  const result = await executePlan(plan, filmDeps({
    closeScreen: async () => order.push("screen"),
    onLaunch: (launch) => {
      launched.push(launch);
      tabSeq = 0;
    },
    onRequest: (method, params) => {
      rpcLog.push({ method, params });
      if (method === "new_tab") return { tab: `tab-${++tabSeq}`, window: "w1" };
      if (method === "splits.create") return { id: "split-1", tabs: params.tabs };
    },
    runFfmpeg: (args) => {
      ffmpegCalls.push(args);
      return writeFfmpegTarget(args);
    },
    forgetLaunchServices: (paths, helperPath) => {
      order.push("forget");
      for (const p of paths) assert.equal(existsSync(p), true, `bundle must still exist during forget: ${p}`);
      const res = forgetWith(ls)(paths, helperPath);
      assert.equal(res.status, 0, res.stderr);
      return res;
    },
    removeDir: (dir) => {
      order.push("remove");
      removedDirs.push(dir);
      rmSync(dir, { recursive: true, force: true });
    },
  }));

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

  assert.equal(result.videos.length, 1);
  assert.equal("beforeVideo" in result.videos[0], false);
  assert.equal("afterVideo" in result.videos[0], false);
  assert.equal(result.videos[0].path, outMp4);
  assert.equal(existsSync(outMp4), true);

  assert.equal(result.keyframes.length, SCENARIOS["split-view"].keyframes.length);
  for (const kf of result.keyframes) {
    assert.equal(existsSync(kf.path), true);
  }

  assert.deepEqual(order, ["forget", "remove", "screen"]);
  assert.equal(removedDirs.length, 1);
  assert.ok(removedDirs[0].startsWith(`${scratchBase}/ff-`));
  assert.equal(readFileSync(join(scratchBase, "keep.txt"), "utf8"), "do-not-delete");
  assert.equal(readFileSync(join(scratchBase, "existing-dir/nested.txt"), "utf8"), "still-here");
  assert.equal(readdirSync(scratchBase).some((name) => name.startsWith("ff-")), false);

  const lsCalls = ls.calls();
  assert.equal(lsCalls.filter((line) => line.startsWith("-u ")).length, 2);
  assert.equal(lsCalls.at(-1), `-f ${ls.installed}`);
});

test("existing --scratch-root is never deleted when execution fails before or after mkdtemp", async (t) => {
  const { scratchBase, plan } = prepareFilm(t, "omnibox");
  writeFileSync(join(scratchBase, "precious.txt"), "keep-me");

  const removedBefore = [];
  await assert.rejects(
    executePlan(plan, {
      mkdtemp: () => {
        throw new Error("simulated mkdtemp failure");
      },
      removeDir: (dir) => removedBefore.push(dir),
    }),
    /simulated mkdtemp failure/,
  );
  assert.deepEqual(removedBefore, []);
  assert.equal(readFileSync(join(scratchBase, "precious.txt"), "utf8"), "keep-me");

  const removedAfter = [];
  const problems = [];
  await assert.rejects(
    executePlan(plan, {
      closeScreen: async () => {
        throw new Error("it hangs");
      },
      reportCleanupError: (error) => problems.push(error.message),
      prepareAppCopy: () => {
        throw new Error("failed before first app launch");
      },
      removeDir: (dir) => {
        removedAfter.push(dir);
        rmSync(dir, { recursive: true, force: true });
      },
    }),
    /failed before first app launch/,
  );
  assert.deepEqual(problems, ["the 2x screen didn't go away: it hangs"], "a failed film closes the screen too");
  assert.equal(removedAfter.length, 1);
  assert.ok(removedAfter[0].startsWith(`${scratchBase}/ff-`));
  assert.equal(existsSync(removedAfter[0]), false);
  assert.equal(readFileSync(join(scratchBase, "precious.txt"), "utf8"), "keep-me");
});

test("output paths and keyframe paths inside the run scratch directory are rejected before capture", async (t) => {
  const { home, work, scratchBase, args, plan } = prepareFilm(t, "omnibox");
  const insidePlanned = parseArgs([...args, "--out", join(scratchBase, "ff-out1/proof.mp4")]);
  assert.throws(() => buildPlan(insidePlanned, { runId: "out1", home }), UsageError);

  const createdRunDir = mkdtempSync(join(scratchBase, "ff-"));
  const linkToRunDir = join(work, "sneaky-link");
  symlinkSync(createdRunDir, linkToRunDir);
  plan.passes[0].keyframes[0].outPath = join(linkToRunDir, "kf.png");

  let launched = false;
  await assert.rejects(
    executePlan(plan, {
      mkdtemp: () => realpathSync(createdRunDir),
      prepareAppCopy: () => {
        launched = true;
        return "";
      },
    }),
    (err) => err instanceof UsageError && /must not be inside scratch run directory/.test(err.message),
  );
  assert.equal(launched, false);
  assert.equal(existsSync(createdRunDir), false);
  assert.equal(existsSync(scratchBase), true);
});

test("motion coverage rejects sparse sources and local stalls even in otherwise dense captures", () => {
  const check = (times) => assertMotionCoverage("source.mov", [{ label: "swipe", startSec: 0, endSec: 1 }], { probe: () => times });
  const full = Array.from({ length: 120 }, (_, i) => i / 120);
  assert.throws(() => check(Array.from({ length: 32 }, (_, i) => i * 7.306 / 32)), /swipe .*5 frames .*minimum 30/);
  assert.throws(() => check(full.filter((time) => time <= 0.4 || time >= 0.6)), /longest gap 200ms/);
  assert.throws(() => check(full.slice(24)), /longest gap 200ms/);
  assert.throws(() => check(full.slice(0, 97)), /longest gap 200ms/);
  assert.throws(() => check(full.filter((_, i) => i % 6 === 0)), /20 frames .*minimum 30/);
});

test("motion coverage permits idle holds before, between and after actions and skips static clips", () => {
  const times = Array.from({ length: 15 }, (_, i) => i / 60);
  const probe = () => [0, ...times.map((t) => 2 + t), ...times.map((t) => 5 + t), 9];
  const coverage = assertMotionCoverage("source.mov", [{ startSec: 2, endSec: 2.25 }, { startSec: 5, endSec: 5.25 }], { probe });
  assert.deepEqual(coverage.map((sample) => sample.frames), [15, 15]);
  assert.deepEqual(assertMotionCoverage("static.mov", [], { probe: assert.fail }), []);
});

test("motion coverage uses distinct source slots before frame tap pads a constant-rate movie", (t) => {
  const dir = makeShortFixtureHome(t);
  const video = join(dir, "window-0-0.mp4");
  const log = join(dir, "window-0-0.frames.txt");
  const probe = () => Array.from({ length: 60 }, (_, i) => i / 60);
  const slots = probe().map((time, i) => `${(time * 1000).toFixed(3)} slot ${i - i % 3} dropped 0`);
  writeFileSync(log, slots.join("\n"));
  assert.throws(() => assertMotionCoverage(video, [{ startSec: 0, endSec: 1 }], { probe }), /frames\.txt .*20 frames .*minimum 30/);
});

test("late redraws cannot stand in for a missing sidebar transition", () => {
  const motions = [{ label: "expand", startMs: 2000, durationMs: 150 }];
  const frames = Array.from({ length: 9 }, (_, i) =>
    `${1300 + i * 17} slot ${78 + i} dropped 0 capture_unix_ms ${2300 + i * 17}`).join("\n");
  assert.throws(() => motionIntervals(frames, motions, 0.35), /within 150ms of expand/);
  assert.throws(() => motionIntervals("0 slot 0 dropped 0\n400 slot 24 dropped 0", motions, 0.35), /Ambiguous legacy/);
});

test("computeSyncOffsets trims both sides to the same lead-in, and never before a recording starts", () => {
  assert.deepEqual(computeSyncOffsets({ beforeAnchorSec: 1.05, afterAnchorSec: 2.45, leadInSec: 0.35 }), {
    beforeTrimSec: 0.7,
    afterTrimSec: 2.1,
    anchorOutputSec: 0.35,
  });
  assert.deepEqual(computeSyncOffsets({ beforeAnchorSec: 0.4, afterAnchorSec: 0.2, leadInSec: 0.5 }), {
    beforeTrimSec: 0.2,
    afterTrimSec: 0,
    anchorOutputSec: 0.2,
  });
});

test("a missing frame probe stops the film before an app is copied", async (t) => {
  const { plan } = prepareFilm(t, "sidebar");
  await assert.rejects(executePlan(plan, {
    prefersReducedMotion: () => false,
    checkFrameProbe: () => { throw new Error("missing ffprobe"); },
    prepareAppCopy: assert.fail,
  }), /missing ffprobe/);
});

for (const pattern of ["matching bursts", "continuous redraws", "extra burst"]) {
  test(`sidebar compares timestamped frames with legacy ${pattern}`, (t) => checkSidebarComparison(t, pattern));
}

async function checkSidebarComparison(t, pattern) {
  const { plan, ls } = prepareFilm(t, "sidebar");
  let clockMs = 1_700_000_000_000;
  let sideIndex = 0;
  const statusPolls = [3, 8];
  let currentPolls = 0;
  const sideFramesLogs = [];
  const ffmpegCalls = [];
  const motions = [];
  let checks = 0;

  const result = await executePlan(plan, filmDeps({
    prefersReducedMotion: () => false,
    checkFrameProbe: () => { checks += 1; },
    assertMotionCoverage: (video, intervals) => {
      assert.equal(ffmpegCalls.length, 0);
      assert.equal(video, sideFramesLogs.at(-1).logPath.replace(".frames.txt", ".mp4"));
      assertMotionCoverage(video, intervals, { probe: () => Array.from({ length: 180 }, (_, i) => i / DEFAULT_FPS) });
      motions.push(intervals.map(({ label, startSec, endSec }) => [label, Math.round(startSec * 1000), Math.round(endSec * 1000)]));
    },
    now: () => clockMs,
    waitMs: async (ms) => {
      clockMs += ms;
    },
    onLaunch: ({ env }) => {
      assert.equal(checks, 1);
      sideIndex += 1;
      currentPolls = 0;
      const firstFrameWallMs = clockMs + 100;
      sideFramesLogs.push({
        logPath: join(env.ARDIA_FRAME_TAP, "window-0-0.frames.txt"),
        firstFrameWallMs,
        inputSlots: [],
      });
      const stamp = sideIndex === 2 ? ` capture_unix_ms ${firstFrameWallMs}` : "";
      writeFileSync(sideFramesLogs.at(-1).logPath, `0.000 slot 0 dropped 0${stamp}\n`);
    },
    onRequest: (method) => {
      if (method === "status") {
        currentPolls += 1;
        const needed = statusPolls[sideIndex - 1];
        return currentPolls >= needed ? { started: true, windows: 1 } : { started: false, windows: 0 };
      }
      const info = sideFramesLogs[sideIndex - 1];
      const currentSlot = Math.round((clockMs - info.firstFrameWallMs) * DEFAULT_FPS / 1000);
      if (method === "input") {
        if (!info.inputSlots.length) info.inputSlots.push(12);
        const delay = sideIndex === 2 ? 8 : 0;
        info.inputSlots.push(...Array.from({ length: 9 }, (_, i) => currentSlot + delay + i));
      }
      if (method === "input" || method === "quit") {
        const timestamped = sideIndex === 2;
        let slots = [0, ...info.inputSlots, ...(method === "quit" ? [currentSlot] : [])];
        if (!timestamped && method === "quit") {
          if (pattern === "continuous redraws") slots = Array.from({ length: currentSlot + 1 }, (_, i) => i);
          if (pattern === "extra burst") slots.splice(-1, 0, currentSlot - 12, currentSlot - 11);
        }
        const lines = slots.map((slot) => {
          const ms = slot * 1000 / DEFAULT_FPS;
          const stamp = timestamped ? ` capture_unix_ms ${info.firstFrameWallMs + Math.floor(ms)}` : "";
          return `${ms.toFixed(3)} slot ${slot} dropped 0${stamp}\n`;
        });
        writeFileSync(info.logPath, lines.join(""));
        const mtimeSec = (clockMs + 200) / 1000;
        utimesSync(info.logPath, mtimeSec, mtimeSec);
        return { quitting: true };
      }
    },
    runFfmpeg: (args) => {
      ffmpegCalls.push(args);
      return writeFfmpegTarget(args);
    },
    forgetLaunchServices: forgetWith(ls),
  }));

  const matched = pattern === "matching bursts";
  assert.deepEqual(motions, [
    [["collapse-sidebar", 550, 700], ["expand-sidebar", 1050, 1200]],
    [["collapse-sidebar", 1433, 1583], ["expand-sidebar", 1933, 2083]],
  ].slice(matched ? 0 : 1));
  const { sync, motion } = result.videos[0];
  assert.equal(sync.anchorAction, "collapse-sidebar");
  assert.equal(sync.anchorOutputSec, 0.35);
  assert.equal(sync.beforeTrimSec, 0.2);
  assert.equal(sync.afterTrimSec, 1.083);
  assert.deepEqual(motion.before.map((m) => m.firstCaptureAfterRequestMs), [null, null]);
  assert.ok(motion.before.every((m) => m.inferred));
  assert.ok(motion.before.every((m) => m.coverage === (matched ? "inferred" : "unverified")));
  if (!matched) assert.ok(motion.before.every((m) => m.startSec === null && m.endSec === null));
  assert.ok(motion.after.every((m) => m.coverage === "verified"));
  assert.deepEqual(motion.after.map((m) => m.firstCaptureAfterRequestMs), [133, 133]);

  const filterIdx = ffmpegCalls[0].indexOf("-filter_complex");
  const filterGraph = ffmpegCalls[0][filterIdx + 1];
  assert.match(filterGraph, /^\[0:v\]trim=start=0\.2,setpts=PTS-STARTPTS,fps=60,setsar=1\[left_t\];\[1:v\]trim=start=1\.083,setpts=PTS-STARTPTS,fps=60,setsar=1\[right_t\];/);
  assert.ok(filterGraph.indexOf("trim=start=1.083") < filterGraph.indexOf("scale2ref="));
  assert.ok(filterGraph.indexOf("scale2ref=") < filterGraph.indexOf("hstack=inputs=2:shortest=1"));
}

test("page overlay keyframes follow both recordings' actions despite unequal RPC delays", async (t) => {
  const { plan } = prepareFilm(t, "page-overlays");
  let clock = 0;
  let latency = 0;
  const result = await executePlan(plan, filmDeps({
    now: () => clock,
    waitMs: async (ms) => { clock += ms; },
    onLaunch: () => { latency += 50; },
    onRequest: (method) => {
      if (method === "input" || method === "new_tab") clock += latency;
    },
  }));
  const times = Object.fromEntries(result.keyframes.map(({ label, atSec }) => [label, atSec]));
  assert.ok(times.find > 2 && times.find < 2.4);
  assert.ok(times.zoom > 2.6 && times.zoom < 3.15);
  assert.ok(times.toast > 3.4 && times.toast < 4.1);
  assert.ok(times["find-closed"] > 4.4 && times["find-closed"] < 5.35);
});

test("the slow page holds its headers, then streams its body in chunks, so a load lasts long enough to film", async (t) => {
  const events = [];
  const writeHead = ServerResponse.prototype.writeHead;
  t.mock.method(ServerResponse.prototype, "writeHead", function (...args) {
    events.push("headers");
    return writeHead.apply(this, args);
  });
  const schedule = (run, ms) => setTimeout(() => {
    events.push(ms);
    run();
  }, 0);
  const served = await serveSlowPage({ headerDelayMs: 120, chunks: 3, chunkMs: 60, schedule });
  try {
    const response = await fetch(served.url);
    const body = await response.text();
    assert.equal(response.status, 200);
    assert.match(response.headers.get("content-type"), /^text\/html/);
    assert.deepEqual(events, [120, "headers", 60, 60, 60]);
    assert.deepEqual(body.match(/Chunk \d+ of 3/g), ["Chunk 1 of 3", "Chunk 2 of 3", "Chunk 3 of 3"]);
    assert.match(body, /Loaded\./);
  } finally {
    served.close();
  }
  assert.ok(SLOW_PAGE.headerDelayMs + SLOW_PAGE.chunks * SLOW_PAGE.chunkMs >= 6000);
});

test("the bursty page announces every stylesheet at once and sends each piece at its arrival time", async () => {
  const held = [];
  const schedule = (run, ms) => {
    held.push(ms);
    return setTimeout(run, 0);
  };
  const served = await serveBurstyPage({ arrivals: [300, 360, 440, 520, 640, 700, 1500], now: () => 1000, schedule });
  try {
    const body = await (await fetch(served.url)).text();
    const sheets = [...body.matchAll(/href="([^"]+)"/g)].map((match) => match[1]);
    assert.equal(sheets.length, 6);
    const sizes = [];
    for (const sheet of sheets) {
      const response = await fetch(new URL(sheet, served.url));
      const bytes = (await response.arrayBuffer()).byteLength;
      assert.equal(response.headers.get("content-type"), "text/css");
      assert.equal(Number(response.headers.get("content-length")), bytes);
      sizes.push(bytes);
    }
    assert.deepEqual(held, [300, 1500, 360, 440, 520, 640, 700]);
    assert.ok(sizes[0] > sizes[1], "the first stylesheet carries the seventh arrival");
    assert.equal((await fetch(new URL("/favicon.ico", served.url))).status, 404);
  } finally {
    served.close();
  }
});

test("page-loading opens the slow page it serves for each side and closes it afterwards", async (t) => {
  const { plan } = prepareFilm(t, "page-loading");
  const started = [];
  const opened = [];
  let open = 0;
  await executePlan(plan, filmDeps({
    startFixture: async (name) => {
      started.push(name);
      open += 1;
      const url = `http://127.0.0.1:${4000 + started.length}/`;
      return { url, close: () => { open -= 1; } };
    },
    onRequest: (method, params) => {
      if (method === "new_tab") opened.push(params);
    },
  }));
  assert.deepEqual(started, ["slow-page", "slow-page"]);
  assert.deepEqual(opened, [
    { url: "http://127.0.0.1:4001/", background: false },
    { url: "http://127.0.0.1:4002/", background: false },
  ]);
  assert.equal(open, 0, "every side closes the page it served");
});

test("executePlan surfaces LaunchServices cleanup failures, retains bundles for unregister, and preserves capture errors separately", async (t) => {
  const { plan, ls } = prepareFilm(t, "omnibox");
  const retainedDirs = [];
  let removedOnFail = false;
  await assert.rejects(
    executePlan(plan, filmDeps({
      forgetLaunchServices: (paths, helperPath) => {
        retainedDirs.push(...paths);
        return forgetWith(ls, { ARDIA_TEST_FAIL_UNREGISTER: "1" })(paths, helperPath);
      },
      removeDir: () => {
        removedOnFail = true;
      },
    })),
    /LaunchServices cleanup failed/,
  );
  assert.equal(removedOnFail, false);
  assert.equal(retainedDirs.length, 2);
  for (const copy of retainedDirs) {
    assert.equal(existsSync(copy), true, `bundle retained on unregister failure: ${copy}`);
  }

  for (const forgetLaunchServices of [
    () => ({ status: null, error: new Error("spawn bash ENOENT") }),
    () => ({ status: null, signal: "SIGTERM" }),
    () => {
      throw new Error("helper crashed");
    },
  ]) {
    await assert.rejects(executePlan(plan, filmDeps({ forgetLaunchServices })), /LaunchServices cleanup failed/);
  }

  const reportedCleanupErrors = [];
  await assert.rejects(
    executePlan(plan, filmDeps({
      onRequest: (method) => {
        if (method === "input") throw new Error("primary capture failure");
      },
      forgetLaunchServices: () => ({ status: 1, stderr: "unregister denied" }),
      reportCleanupError: (err) => reportedCleanupErrors.push(err),
    })),
    (error) => {
      assert.match(error.message, /primary capture failure/);
      assert.ok(error.cleanupError instanceof Error);
      assert.match(error.cleanupError.message, /LaunchServices cleanup failed/);
      return true;
    },
  );
  assert.equal(reportedCleanupErrors.length, 1);
  assert.match(reportedCleanupErrors[0].message, /unregister denied/);
});

test("executePlan still forgets LaunchServices and deletes scratch run subdir when a step fails", async (t) => {
  const { plan, ls, scratchBase } = prepareFilm(t, "omnibox", "--mode", "dark");
  let launchCount = 0;
  const killed = [];
  const cleanupOrder = [];
  const removedDirs = [];

  await assert.rejects(
    executePlan(plan, filmDeps({
      onLaunch: () => {
        launchCount += 1;
      },
      onRequest: (method) => {
        if (launchCount === 2 && method === "input") throw new Error("injected synthetic input failure");
      },
      listPids: () => (launchCount === 2 ? [999991] : []),
      isAlive: (pid) => pid === 999991 && !killed.includes(pid),
      killPid: (pid) => killed.push(pid),
      forgetLaunchServices: (paths, helperPath) => {
        cleanupOrder.push("forget");
        assert.equal(paths.length, 2, "both before and after copies must be unregistered");
        for (const p of paths) assert.equal(existsSync(p), true, `copy must exist before forget: ${p}`);
        return forgetWith(ls)(paths, helperPath);
      },
      removeDir: (dir) => {
        cleanupOrder.push("remove");
        removedDirs.push(dir);
        rmSync(dir, { recursive: true, force: true });
      },
    })),
    /injected synthetic input failure/,
  );

  assert.deepEqual(cleanupOrder, ["forget", "remove"]);
  assert.equal(removedDirs.length, 1);
  assert.equal(existsSync(removedDirs[0]), false);
  assert.equal(existsSync(scratchBase), true);
  assert.ok(killed.includes(999991), "lingering pid terminated on failure");
  const lsCalls = ls.calls();
  assert.equal(lsCalls.filter((line) => line.startsWith("-u ")).length, 2);
  assert.equal(lsCalls.at(-1), `-f ${ls.installed}`);
});

test("executePlan supports --mode both by running dark and light passes, concatenating into --out, and forgetting all copies", async (t) => {
  const { plan, ls, scratchBase, outMp4 } = prepareFilm(t, "sidebar", "--mode", "both");
  const ffmpegCalls = [];
  const seededAppearances = [];

  const result = await executePlan(plan, filmDeps({
    prefersReducedMotion: () => true,
    checkFrameProbe: assert.fail,
    assertMotionCoverage: assert.fail,
    onLaunch: ({ env }) => {
      const seeded = JSON.parse(readFileSync(join(env.ARDIA_DATA_DIR, "session.json"), "utf8"));
      seededAppearances.push(seeded.settings.appearance);
    },
    runFfmpeg: (args) => {
      ffmpegCalls.push(args);
      return writeFfmpegTarget(args);
    },
    forgetLaunchServices: forgetWith(ls),
  }));

  assert.deepEqual(seededAppearances, ["dark", "dark", "light", "light"]);
  assert.equal(result.videos.length, 2);
  for (const video of result.videos) {
    assert.equal("beforeVideo" in video, false);
    assert.equal("afterVideo" in video, false);
    assert.equal(existsSync(video.path), true);
  }
  assert.equal(result.keyframes.length, SCENARIOS.sidebar.keyframes.length * 2);
  assert.equal(ffmpegCalls.at(-1).includes("concat"), true);
  assert.equal(ffmpegCalls.at(-1).at(-1), outMp4);
  assert.equal(existsSync(outMp4), true);
  assert.equal(readdirSync(scratchBase).some((name) => name.startsWith("ff-")), false);
  assert.equal(ls.calls().filter((line) => line.startsWith("-u ")).length, 4);
  assert.equal(ls.calls().at(-1), `-f ${ls.installed}`);
});

test("pickTapVideo selects settings vs main window streams and makeBadgePng produces a valid PNG", (t) => {
  const dir = scratchFolder(t);
  writeFileSync(join(dir, "window-0-0.mp4"), "main0");
  writeFileSync(join(dir, "window-0-1.mp4"), "main1-longer");
  writeFileSync(join(dir, "window-1-0.mp4"), "settings0");
  assert.equal(pickTapVideo(dir, "main"), join(dir, "window-0-1.mp4"));
  assert.equal(pickTapVideo(dir, "settings"), join(dir, "window-1-0.mp4"));
  assert.equal(pickTapVideo(dir, "little"), join(dir, "window-1-0.mp4"));
  rmSync(join(dir, "window-1-0.mp4"));
  for (const kind of ["settings", "little"]) {
    assert.throws(() => pickTapVideo(dir, kind), new RegExp(`the ${kind} window was never drawn; .* has only window-0-0.mp4, window-0-1.mp4`), "the browser window never stands in for another one");
  }

  const png = makeBadgePng("BEFORE DARK");
  assert.deepEqual([...png.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
  assert.equal(png.subarray(12, 16).toString("ascii"), "IHDR");
  assert.ok(png.includes(Buffer.from("IDAT", "ascii")));
  assert.ok(png.includes(Buffer.from("IEND", "ascii")));
});

test("little-ardia sends every key to the window it opened, and films that window", () => {
  const { actions, window } = SCENARIOS["little-ardia"];
  assert.equal(window, "little");
  assert.deepEqual([actions[0].method, actions[0].saveAs], ["littleArdia.open", "little"]);
  const inputs = actions.filter((step) => step.method === "input");
  assert.deepEqual(inputs.map((step) => step.params.actions[0].key ?? step.params.actions[0].text), ["cmd-l", "example", "escape"]);
  for (const step of inputs) assert.equal(step.params.window, "$little.id", step.label);
  assert.ok(!actions.some((step) => /close|toMain/.test(step.method ?? "")), "--visible finds the window by what is open at the end");
});

test("a keyframe timed past the last written frame of a static ending is taken from that frame, never dropped", async (t) => {
  const { plan } = prepareFilm(t, "page-overlays");
  const lastFrameSec = 2.5004;
  const seeks = [];
  const result = await executePlan(plan, filmDeps({
    lastFrameSec: () => lastFrameSec,
    runFfmpeg: (args) => {
      const seek = args.indexOf("-ss");
      if (seek >= 0) {
        seeks.push(Number(args[seek + 1]));
        if (Number(args[seek + 1]) > lastFrameSec) return { status: 0 };
      }
      return writeFfmpegTarget(args);
    },
  }));
  assert.equal(result.keyframes.length, SCENARIOS["page-overlays"].keyframes.length);
  for (const kf of result.keyframes) {
    assert.equal(existsSync(kf.path), true, `${kf.label} keyframe PNG`);
    assert.ok(kf.atSec <= lastFrameSec, `${kf.label} at ${kf.atSec}s stays within the video`);
  }
  assert.equal(result.keyframes.at(-1).atSec, 2.5);
  assert.ok(seeks.every((sec) => sec <= lastFrameSec));
});

test("executePlan fails loudly when ffmpeg writes no keyframe instead of reporting a missing PNG", async (t) => {
  const { plan } = prepareFilm(t, "page-overlays");
  await assert.rejects(
    executePlan(plan, filmDeps({
      lastFrameSec: () => null,
      runFfmpeg: (args) => (args.includes("-ss") ? { status: 0 } : writeFfmpegTarget(args)),
    })),
    /ffmpeg wrote no page keyframe at 0.2s/,
  );
});

test("clampKeyframeSec keeps in-range times, clamps past-the-end times to the last frame, and ignores a failed probe", () => {
  assert.equal(clampKeyframeSec(1.23456, 4), 1.235);
  assert.equal(clampKeyframeSec(5.2, 3.0339), 3.033);
  assert.equal(clampKeyframeSec(-1, 3), 0);
  assert.equal(clampKeyframeSec(5.2, null), 5.2);
  assert.equal(clampKeyframeSec(5.2, Number.NaN), 5.2);
});

test("--before main reuses the prebuilt main.app only when its stamped SHA matches --base", (t) => {
  const home = makeShortFixtureHome(t);
  const saved = process.env.ARDIA_WARM_MAIN_APP;
  t.after(() => {
    if (saved === undefined) delete process.env.ARDIA_WARM_MAIN_APP;
    else process.env.ARDIA_WARM_MAIN_APP = saved;
  });
  const sha = "a".repeat(40);
  const warmApp = createFakeApp(join(home, "warm/main.app"));
  const after = createFakeApp(join(home, "after/Ardia.app"));
  process.env.ARDIA_WARM_MAIN_APP = warmApp;
  const args = (base) => ["--scenario", "sidebar", "--before", "main", "--base", base, "--after", after, "--out", join(home, "o.mp4")];

  assert.throws(() => parseArgs(args(sha)), (error) => error instanceof UsageError && /is stamped with nothing/.test(error.message));

  writeFileSync(`${warmApp}.sha`, `${sha}\n`);
  assert.equal(parseArgs(args(sha)).before, realpathSync(warmApp));
  assert.equal(resolveWarmBefore(sha, { env: process.env, home }), warmApp);

  assert.throws(
    () => parseArgs(args("b".repeat(40))),
    (error) => error instanceof UsageError && /is stamped a{40}/.test(error.message) && /warm-main --sync --app/.test(error.message),
  );

  rmSync(warmApp, { recursive: true, force: true });
  assert.throws(() => parseArgs(args(sha)), /doesn't exist/);

  const cliRes = runCliProc([...args(sha), "--dry-run"], { ARDIA_WARM_MAIN_APP: warmApp });
  assert.equal(cliRes.status, 64, cliRes.stderr);
  assert.match(cliRes.stderr, /warm-main --sync --app/);
});

test("a step marked windowMayClose is skipped once the window it drives has closed, and any other failure still stops the film", async () => {
  const closed = { request: async () => { throw new Error("no_window: no browser window is open"); } };
  const press = { type: "rpc", method: "input", windowMayClose: true };
  assert.deepEqual(await requestOrSkipClosedWindow(closed, () => 1, press, {}, {}), { skipped: "no_window" });
  await assert.rejects(requestOrSkipClosedWindow(closed, () => 1, { ...press, windowMayClose: false }, {}, {}), /^Error: no_window/);
  const broken = { request: async () => { throw new Error("bad_request: Values is required."); } };
  await assert.rejects(requestOrSkipClosedWindow(broken, () => 1, press, {}, {}), /bad_request/);
  const answered = { request: async () => ({ ok: true }) };
  assert.deepEqual(await requestOrSkipClosedWindow(answered, () => 1, press, {}, {}), { ok: true });
});

const footageFrame = (paint = () => {}) => {
  const frame = Buffer.alloc(FOOTAGE_SAMPLE.width * FOOTAGE_SAMPLE.height, 200);
  paint(frame);
  return frame;
};
const textOn = (frame) => frame.fill(30, 4000, 4060);
const inspect = (frames, mode = "light") => inspectFootage("side.mp4", { mode, side: "after", sample: () => frames });

test("blank and empty footage is refused, and an ordinary window isn't", () => {
  assert.throws(() => inspect([]), /after capture has no frames/);
  assert.throws(() => inspect([footageFrame(), footageFrame()]), /after capture is blank/);
  assert.throws(() => inspect([footageFrame((frame) => frame.fill(0))], "dark"), /blank/);
  assert.deepEqual(inspect([footageFrame(textOn), footageFrame(textOn)]), { frames: 2, moves: false });
});

test("see-through areas filmed as black are refused in light mode only", () => {
  const blackSidebar = footageFrame((frame) => frame.fill(0, 0, frame.length * 0.15));
  assert.throws(() => inspect([blackSidebar]), /15% solid black in light mode/);
  assert.equal(inspect([blackSidebar], "dark").frames, 1);
});

test("only what happens from the first action on counts", () => {
  const moving = [footageFrame(), footageFrame(textOn), footageFrame(textOn)];
  const from = (anchorSec) => inspectFootage("side.mp4", { anchorSec, fps: 1, mode: "light", side: "before", sample: () => moving });
  assert.deepEqual(from(0), { frames: 3, moves: true });
  assert.deepEqual(from(1), { frames: 2, moves: false });
  assert.deepEqual(from(99), { frames: 1, moves: false });
});

test("a pair needs one side that changes, so a dead control can still be the before", () => {
  assert.doesNotThrow(() => assertSomethingMoves({ moves: false }, { moves: true }));
  assert.doesNotThrow(() => assertSomethingMoves({ moves: true }, { moves: false }));
  assert.throws(() => assertSomethingMoves({ moves: false }, { moves: false }), /proves nothing/);
});

test("filming stops before the app quits, and the private screen closes only after it is gone", () => {
  const source = readFileSync(new URL("./film-flow-lib.mjs", import.meta.url), "utf8");
  const order = ["deps.stopFilming(side", 'client.request(seq++, "quit", {});', "waitForExit(launchedPids, 15_000", "deps.finishRecording(side"].map((step) => source.indexOf(step));
  assert.ok(order.every((at) => at > 0));
  assert.deepEqual(order, order.toSorted((a, b) => a - b));
});
