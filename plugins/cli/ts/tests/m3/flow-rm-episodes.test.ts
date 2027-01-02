import { afterEach, expect, spyOn, test } from "bun:test";
import fs from "node:fs";
import { constants } from "node:os";
import path from "node:path";
import * as libc from "../../src/libc.ts";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { recordInteractions } from "../../src/browse/commands/record.ts";
import { BrowseError, Usage } from "../../src/browse/daemon-errors.ts";
import { renderPlain } from "../../src/browse/daemon/render.ts";
import { addEpisodes, loadEpisodes, writeEpisodes } from "../../src/browse/flows/episodes.ts";
import { logOf, type Step } from "../../src/browse/flows/flowlog.ts";
import { buildFlow, cmdFlow, load, remove, runLocal, save, type SaveCleanupFailure } from "../../src/browse/flows/flows.ts";
import type { Episode } from "../../src/browse/flows/replay.ts";
import type { Page } from "../../src/browse/state/page.ts";
import { State } from "../../src/browse/state/state.ts";
import { cleanup, scratchDir } from "./capture-helpers.ts";

const spies: { mockRestore(): void }[] = [];

afterEach(() => {
  for (const spy of spies.splice(0).reverse()) spy.mockRestore();
  cleanup();
});

const PAGE = "https://shop.example.com/";

function step(seq: number, replay: string[], url = PAGE): Step {
  return { seq, command: replay, before: url, replay, url, ok: true, origins: [], unkept: [], requests: [] };
}

function makeFlow(name = "find", url = PAGE, description: string | null = null) {
  return buildFlow(name, [step(1, ["open", url], url), step(2, ["click", "#go"], url)], {}, null, description, "", [], true)[0];
}

function failedEpisode(name = "find"): Episode {
  return {
    kind: "fallback",
    at: "2026-12-01T00:00:00Z",
    flow: name,
    site: "example.com",
    seq: 2,
    type: "click",
    intent: "click the element",
    url: PAGE,
    tier: null,
    candidate: null,
    fingerprint: null,
    tried: [],
    snapshot: "button Go",
  };
}

function dirEntries(root: string): string[] {
  return fs.readdirSync(path.join(root, "Flows", "example.com")).sort();
}

test("flow rm and its aliases remove both the flow and its recorded runs", () => {
  for (const verb of ["rm", "remove", "delete"]) {
    const root = scratchDir();
    const flow = makeFlow("find");
    save(root, flow);
    addEpisodes(root, "example.com", "find", [failedEpisode("find")]);
    expect(runLocal(root, [verb, "find"]).text).toBe("✓ Removed flow find for example.com");
    expect(dirEntries(root)).toEqual([]);
    save(root, flow);
    expect(runLocal(root, ["heal", "find"]).text).toBe("find on example.com: 0 recorded fallbacks");
    expect(runLocal(root, [verb, "find"]).text).toBe("✓ Removed flow find for example.com");
  }
});

test("the flow stays when its failed runs can't be removed, and the next flow rm removes both", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  save(root, makeFlow("find"));
  fs.mkdirSync(path.join(folder, "find.episodes.json"), { recursive: true, mode: 0o700 });
  expect(() => remove(root, "example.com", "find")).toThrow();
  expect(fs.existsSync(path.join(folder, "find.json"))).toBe(true);
  fs.rmdirSync(path.join(folder, "find.episodes.json"));
  expect(remove(root, "example.com", "find")).toBe(true);
  expect(dirEntries(root)).toEqual([]);
});

test("orphaned episodes are removed while reporting no flow existed", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  save(root, makeFlow("find"));
  fs.unlinkSync(path.join(folder, "find.json"));
  addEpisodes(root, "example.com", "find", [failedEpisode("find")]);
  expect(remove(root, "example.com", "find")).toBe(false);
  expect(dirEntries(root)).toEqual([]);

  addEpisodes(root, "example.com", "find", [failedEpisode("find")]);
  const res = runLocal(root, ["rm", "find", "--site", "example.com"]);
  expect(res.text).toBe("No flow find for example.com");
  expect((res.data as { removed: boolean }).removed).toBe(false);
  expect(dirEntries(root)).toEqual([]);
});

test("missing site folder, missing episodes file, and invalid flow names are handled properly", () => {
  const root = scratchDir();
  expect(remove(root, "example.com", "find")).toBe(false);
  expect(() => remove(root, "example.com", "../bad")).toThrow(Usage);
  expect(() => save(root, { ...makeFlow("find"), name: "../bad" })).toThrow(Usage);
  expect(fs.existsSync(path.join(root, "Flows"))).toBe(false);

  save(root, makeFlow("find"));
  expect(remove(root, "example.com", "find")).toBe(true);
  expect(dirEntries(root)).toEqual([]);
});

test("flow rm leaves sibling flows and their recorded runs untouched", () => {
  const root = scratchDir();
  save(root, makeFlow("find"));
  save(root, makeFlow("other"));
  addEpisodes(root, "example.com", "find", [failedEpisode("find")]);
  addEpisodes(root, "example.com", "other", [failedEpisode("other")]);
  expect(runLocal(root, ["rm", "find"]).text).toBe("✓ Removed flow find for example.com");
  expect(dirEntries(root)).toEqual(["other.episodes.json", "other.json"]);
  expect(runLocal(root, ["heal", "other"]).text).toContain("other on example.com: 1 recorded fallback");
});

test("removing a flow unlinks a symlinked episodes file without touching its target", () => {
  const root = scratchDir();
  const outside = scratchDir();
  const sentinel = path.join(outside, "sentinel.json");
  fs.writeFileSync(sentinel, '{"keep":true}', { mode: 0o600 });
  save(root, makeFlow("find"));
  fs.symlinkSync(sentinel, path.join(root, "Flows", "example.com", "find.episodes.json"), "file");
  expect(remove(root, "example.com", "find")).toBe(true);
  expect(dirEntries(root)).toEqual([]);
  expect(fs.readFileSync(sentinel, "utf8")).toBe('{"keep":true}');
});

test("removing a flow refuses a symlinked site directory without touching outside files", () => {
  const root = scratchDir();
  const outside = scratchDir();
  fs.writeFileSync(path.join(outside, "find.json"), "{}", { mode: 0o600 });
  fs.writeFileSync(path.join(outside, "find.episodes.json"), "[]", { mode: 0o600 });
  save(root, makeFlow("other", "https://other.test/"));
  fs.symlinkSync(outside, path.join(root, "Flows", "example.com"), process.platform === "win32" ? "junction" : "dir");
  expect(() => remove(root, "example.com", "find")).toThrow(BrowseError);
  expect(fs.readdirSync(outside).sort()).toEqual(["find.episodes.json", "find.json"]);
});

test("overwriting a flow via flow save clears stale recorded runs while plain save preserves them", async () => {
  const root = scratchDir();
  save(root, makeFlow("find", PAGE, "old"));
  addEpisodes(root, "example.com", "find", [failedEpisode("find")]);

  save(root, makeFlow("find", PAGE, "updated"));
  expect(runLocal(root, ["heal", "find"]).text).toContain("1 recorded fallback");

  const state = new State(
    { session: "s", key: "k", browseFd: null, noAutoDialog: false, pinTab: false, dataRoot: root },
    () => Promise.reject(new Error("unused")),
  );
  const log = logOf(state);
  log.steps.push(step(1, ["open", PAGE]), step(2, ["click", "#next"]));
  const ctx = new Ctx(state, {}, root, {}, null, "flow");
  await cmdFlow(ctx, ["save", "find", "--actions"]);
  expect(runLocal(root, ["heal", "find"]).text).toBe("find on example.com: 0 recorded fallbacks");
  expect(dirEntries(root)).toEqual(["find.json"]);
});

test("failed save with clearEpisodes keeps the old flow and leaves no temp file behind", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  save(root, makeFlow("find", PAGE, "original"));
  fs.mkdirSync(path.join(folder, "find.episodes.json"), { recursive: true, mode: 0o700 });
  expect(() => save(root, makeFlow("find", PAGE, "replacement"), true)).toThrow();
  expect(load(root, "example.com", "find")["description"]).toBe("original");
  expect(dirEntries(root).filter((entry) => entry.endsWith(".tmp"))).toEqual([]);
});

test("save with clearEpisodes restores recorded runs if replacing the flow fails", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  const episode = failedEpisode("find");
  save(root, makeFlow("find", PAGE, "original"));
  addEpisodes(root, "example.com", "find", [episode]);
  fs.unlinkSync(path.join(folder, "find.json"));
  fs.mkdirSync(path.join(folder, "find.json"), { mode: 0o700 });
  fs.writeFileSync(path.join(folder, "find.json", "marker"), "keep", { mode: 0o600 });

  const cleanupFailures: SaveCleanupFailure[] = [];
  expect(() => save(root, makeFlow("find", PAGE, "replacement"), true, (failure) => cleanupFailures.push(failure))).toThrow();
  expect(cleanupFailures).toEqual([]);
  expect(fs.statSync(path.join(folder, "find.json")).isDirectory()).toBe(true);
  expect(fs.readFileSync(path.join(folder, "find.json", "marker"), "utf8")).toBe("keep");
  expect(loadEpisodes(root, "example.com", "find")).toEqual([episode]);
  expect(dirEntries(root)).toEqual(["find.episodes.json", "find.json"]);

  fs.rmSync(path.join(folder, "find.json"), { recursive: true });
  save(root, makeFlow("find", PAGE, "original"));
  expect(runLocal(root, ["heal", "find"]).text).toContain("1 recorded fallback");
});

function failStagedUnlink(code: keyof typeof constants.errno, stagedName: string): { calls: () => number } {
  const realUnlinkAt = libc.unlinkAt;
  let calls = 0;
  const spy = spyOn(libc, "unlinkAt").mockImplementation((dir, name) => {
    if (String(name) === stagedName) {
      calls += 1;
      throw libc.errnoError(constants.errno[code], "unlinkat", name);
    }
    return realUnlinkAt(dir, name);
  });
  spies.push(spy);
  return { calls: () => calls };
}

function makeRecordState(root: string): State {
  const state = new State(
    { session: "s", key: "k", browseFd: null, noAutoDialog: false, pinTab: false, dataRoot: root },
    () => Promise.reject(new Error("unused")),
  );
  let drained = false;
  const event = JSON.stringify({
    kind: "click",
    at: Date.now(),
    target: {
      tag: "button",
      role: "button",
      name: "Go",
      ariaLabel: "",
      placeholder: "",
      fieldName: "",
      testId: "",
      text: "Go",
      id: "go",
      classes: [],
      css: "#go",
      xpath: "/button[1]",
      type: "",
      checked: null,
    },
    checked: null,
    method: null,
  });
  const fakePage = {
    url: PAGE,
    frames: new Map([["F1", {}]]),
    crashed: false,
    session: null,
    oopifs: new Map(),
    refreshFrames: async () => {},
    enableRuntime: async () => {},
    send: async () => ({}),
    ownWorld: () => true,
    call: async () => {
      if (drained) return [];
      drained = true;
      return [event];
    },
  } as unknown as Page;
  state.connect = async () => {};
  state.page = async () => fakePage;
  return state;
}

function flowPath(root: string, file: string): string {
  return `${root.replace(/\/+$/u, "")}/Flows/example.com/${file}`;
}

test("save succeeds and reports post-commit staged-episodes EIO without restoring stale episodes", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  const stagedName = `.find.episodes.json.${process.pid}.rm.tmp`;
  const stagedFsPath = path.join(folder, stagedName);
  const expectedFlowPath = flowPath(root, "find.json");
  const expectedStagedPath = flowPath(root, stagedName);
  const episode = failedEpisode("find");
  save(root, makeFlow("find", PAGE, "original"));
  addEpisodes(root, "example.com", "find", [episode]);

  const injected = failStagedUnlink("EIO", stagedName);
  const failures: SaveCleanupFailure[] = [];
  const savedPath = save(root, makeFlow("find", PAGE, "replacement"), true, (failure) => failures.push(failure));
  expect(injected.calls()).toBe(1);
  expect(savedPath).toBe(expectedFlowPath);
  expect(load(root, "example.com", "find")["description"]).toBe("replacement");
  expect(fs.existsSync(path.join(folder, "find.episodes.json"))).toBe(false);
  expect(loadEpisodes(root, "example.com", "find")).toEqual([]);
  expect(JSON.parse(fs.readFileSync(stagedFsPath, "utf8"))).toEqual([episode]);
  expect(failures).toHaveLength(1);
  expect(failures[0]?.staged).toBe(expectedStagedPath);
  expect(failures[0]?.warning).toContain("Saved flow find for example.com");
  expect(failures[0]?.warning).toContain(expectedStagedPath);
  expect(failures[0]?.warning).toContain("EIO");
  expect((failures[0]?.error as NodeJS.ErrnoException).code).toBe("EIO");

  const secondEpisode: Episode = { ...failedEpisode("find"), snapshot: "button Retry" };
  addEpisodes(root, "example.com", "find", [secondEpisode]);
  const secondPath = save(root, makeFlow("find", PAGE, "replacement2"), true);
  expect(injected.calls()).toBe(2);
  expect(secondPath).toBe(expectedFlowPath);
  expect(load(root, "example.com", "find")["description"]).toBe("replacement2");
  expect(fs.existsSync(path.join(folder, "find.episodes.json"))).toBe(false);
  expect(JSON.parse(fs.readFileSync(stagedFsPath, "utf8"))).toEqual([secondEpisode]);
  expect(failures).toHaveLength(1);
});

test("save ignores ENOENT when post-commit staged episodes disappear before unlink", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  const stagedName = `.find.episodes.json.${process.pid}.rm.tmp`;
  const expectedFlowPath = flowPath(root, "find.json");
  save(root, makeFlow("find", PAGE, "original"));
  addEpisodes(root, "example.com", "find", [failedEpisode("find")]);

  const injected = failStagedUnlink("ENOENT", stagedName);
  const failures: SaveCleanupFailure[] = [];
  const savedPath = save(root, makeFlow("find", PAGE, "replacement"), true, (failure) => failures.push(failure));
  expect(injected.calls()).toBe(1);
  expect(savedPath).toBe(expectedFlowPath);
  expect(failures).toEqual([]);
  expect(load(root, "example.com", "find")["description"]).toBe("replacement");
  expect(fs.existsSync(path.join(folder, "find.episodes.json"))).toBe(false);
});

test("cmdFlow save reports post-commit staged-episodes EIO as a warning without failing", async () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  const stagedName = `.find.episodes.json.${process.pid}.rm.tmp`;
  const stagedFsPath = path.join(folder, stagedName);
  const expectedFlowPath = flowPath(root, "find.json");
  const expectedStagedPath = flowPath(root, stagedName);
  const episode = failedEpisode("find");
  save(root, makeFlow("find", PAGE, "original"));
  addEpisodes(root, "example.com", "find", [episode]);

  const state = new State(
    { session: "s", key: "k", browseFd: null, noAutoDialog: false, pinTab: false, dataRoot: root },
    () => Promise.reject(new Error("unused")),
  );
  const log = logOf(state);
  log.steps.push(step(1, ["open", PAGE]), step(2, ["click", "#next"]));
  const ctx = new Ctx(state, {}, root, {}, null, "flow");

  const injected = failStagedUnlink("EIO", stagedName);
  const res = await cmdFlow(ctx, ["save", "find", "--actions", "--description", "updated"]);
  expect(injected.calls()).toBe(1);
  expect(log.savedThrough).toBe(2);
  expect(load(root, "example.com", "find")["description"]).toBe("updated");
  expect(fs.existsSync(path.join(folder, "find.episodes.json"))).toBe(false);
  expect(JSON.parse(fs.readFileSync(stagedFsPath, "utf8"))).toEqual([episode]);
  expect(res.text).toContain("✓ Saved flow find for example.com");
  expect(res.notice).toContain("Saved flow find for example.com");
  expect(res.notice).toContain(expectedStagedPath);
  expect(res.notice).toContain("EIO");
  const data = res.data as Record<string, unknown>;
  expect(data["warning"]).toBe(res.notice);
  expect(data["path"]).toBe(expectedFlowPath);

  const [plainCode, plainOut, plainErr] = renderPlain({}, res, null);
  expect(plainCode).toBe(0);
  expect(plainOut).toContain("✓ Saved flow find for example.com");
  expect(plainErr).toBe(`${res.notice}\n`);

  const [jsonCode, jsonOut, jsonErr] = renderPlain({ json: true }, res, null);
  expect(jsonCode).toBe(0);
  expect(jsonErr).toBe("");
  expect(JSON.parse(jsonOut)).toMatchObject({
    success: true,
    error: null,
    data: { path: expectedFlowPath, warning: res.notice },
  });

  spies.splice(0).reverse().forEach((spy) => spy.mockRestore());
  fs.unlinkSync(stagedFsPath);
  const clean = await cmdFlow(ctx, ["save", "find", "--actions", "--from", "1", "--to", "2", "--description", "clean"]);
  expect(clean.notice).toBeNull();
  expect("warning" in (clean.data as Record<string, unknown>)).toBe(false);
});

test("recordInteractions --save reports post-commit staged-episodes EIO as a warning without failing", async () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  const stagedName = `.find.episodes.json.${process.pid}.rm.tmp`;
  const stagedFsPath = path.join(folder, stagedName);
  const expectedFlowPath = flowPath(root, "find.json");
  const expectedStagedPath = flowPath(root, stagedName);
  const episode = failedEpisode("find");
  save(root, makeFlow("find", PAGE, "original"));
  addEpisodes(root, "example.com", "find", [episode]);

  const injected = failStagedUnlink("EIO", stagedName);
  const res = await recordInteractions(
    new Ctx(makeRecordState(root), {}, root, {}, null, "record"),
    ["--save", "find", "--here", "--idle", "1ms", "--timeout", "2s", "--description", "recorded"],
  );
  expect(injected.calls()).toBe(1);
  expect(load(root, "example.com", "find")["description"]).toBe("recorded");
  expect(fs.existsSync(path.join(folder, "find.episodes.json"))).toBe(false);
  expect(JSON.parse(fs.readFileSync(stagedFsPath, "utf8"))).toEqual([episode]);
  expect(res.text).toContain("✓ Saved flow find for example.com");
  expect(res.notice).toContain("Saved flow find for example.com");
  expect(res.notice).toContain(expectedStagedPath);
  expect(res.notice).toContain("EIO");
  const data = res.data as Record<string, unknown>;
  expect(data["warning"]).toBe(res.notice);
  expect(data["path"]).toBe(expectedFlowPath);

  const [plainCode, plainOut, plainErr] = renderPlain({}, res, null);
  expect(plainCode).toBe(0);
  expect(plainOut).toContain("✓ Saved flow find for example.com");
  expect(plainErr).toBe(`${res.notice}\n`);

  const [jsonCode, jsonOut, jsonErr] = renderPlain({ json: true }, res, null);
  expect(jsonCode).toBe(0);
  expect(jsonErr).toBe("");
  expect(JSON.parse(jsonOut)).toMatchObject({
    success: true,
    error: null,
    data: { path: expectedFlowPath, warning: res.notice },
  });

  spies.splice(0).reverse().forEach((spy) => spy.mockRestore());
  fs.unlinkSync(stagedFsPath);
  const clean = await recordInteractions(
    new Ctx(makeRecordState(root), {}, root, {}, null, "record"),
    ["--save", "find", "--here", "--idle", "1ms", "--timeout", "2s", "--description", "clean"],
  );
  expect(clean.notice).toBeNull();
  expect("warning" in (clean.data as Record<string, unknown>)).toBe(false);
});

test("save with clearEpisodes unlinks a symlinked episodes file without touching its target", () => {
  const root = scratchDir();
  const outside = scratchDir();
  const sentinel = path.join(outside, "sentinel.json");
  fs.writeFileSync(sentinel, '{"keep":true}', { mode: 0o600 });
  save(root, makeFlow("find", PAGE, "original"));
  fs.symlinkSync(sentinel, path.join(root, "Flows", "example.com", "find.episodes.json"), "file");
  save(root, makeFlow("find", PAGE, "replacement"), true);
  expect(load(root, "example.com", "find")["description"]).toBe("replacement");
  expect(dirEntries(root)).toEqual(["find.json"]);
  expect(fs.readFileSync(sentinel, "utf8")).toBe('{"keep":true}');
});

test("failed writeEpisodes leaves no temp file behind", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  save(root, makeFlow("find"));
  fs.mkdirSync(path.join(folder, "find.episodes.json"), { recursive: true, mode: 0o700 });
  expect(() => writeEpisodes(root, "example.com", "find", [failedEpisode("find")])).toThrow();
  expect(dirEntries(root).filter((entry) => entry.endsWith(".tmp"))).toEqual([]);
});
