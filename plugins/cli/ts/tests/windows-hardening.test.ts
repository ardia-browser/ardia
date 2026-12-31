import { afterEach, describe, expect, spyOn, test } from "bun:test";
import "./libc-loaded.ts";
import { spawn, spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { EventEmitter, once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { helpFor } from "../src/argparse-env.ts";
import { type ArdiaProcess, isCommand, windowsSeen } from "../src/browser-process.ts";
import { browseDir, closeFd, openPrivateFile } from "../src/browse/paths.ts";
import { type AppTabState, appCall, connectFailure, resetControlPool, SocketFull } from "../src/browse/state/apptabs.ts";
import { openLink } from "../src/browse/state/controllink.ts";
import { call } from "../src/control.ts";
import { noRoom, SOCKET_FULL } from "../src/full-socket.ts";
import { Decider } from "../src/hooks/decide.ts";
import { hooksInstall, hooksList, hooksUninstall } from "../src/hooks/commands.ts";
import { type Hook, hookFrom } from "../src/hooks/model.ts";
import { HookRunner } from "../src/hooks/runner.ts";
import type { JsonObject } from "../src/json.ts";
import { listing, openFolder, runRequest, siteOfStem, siteStem } from "../src/notes-files.ts";
import { commandStarted, HelperUntracked, type Reporter, run, RunCancelled, RunTimedOut, spawnGroup, SpawnFailed } from "../src/proc/group.ts";
import { firstAccepting } from "../src/socket-folder.ts";
import { connectStream } from "../src/stream.ts";
import { decodeJson } from "../src/util/json-decode.ts";
import { defaultCliHome } from "../src/usage.ts";
import { canonicalDestination, INVALID_HANDLE, type NamedProcess, ownerOnlyPipe, privateWindows, win32Api, WindowsJob, withWindowsMutex } from "../src/windows.ts";
import { controlPipePaths, PipeSocket, WindowsPipeServer } from "../src/windows-pipe.ts";

const windows = test.skipIf(process.platform !== "win32");
const SOURCE = join(import.meta.dir, "..", "src");
const cleanups: (() => void)[] = [];

afterEach(() => {
  resetControlPool();
  for (const clean of cleanups.splice(0).reverse()) clean();
});

function scratch(name: string): string {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), `ardia-${name}-`)));
  cleanups.push(() => rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 }));
  return root;
}

const object = (value: unknown) => decodeJson(JSON.stringify(value)) as JsonObject;
const memoryLog = () => {
  const lines: string[] = [];
  return { lines, write: (line: string) => void lines.push(line), close: () => {} };
};
const BUN = process.execPath;

describe("whether Ardia is running on Windows", () => {
  const browser: NamedProcess = { pid: 900_001, path: "C:\\Programs\\Ardia\\Ardia.exe", uptime: 5 };
  const cli: NamedProcess = { pid: 900_002, path: "C:\\Store\\cli\\2\\bin\\ardia.exe", uptime: 1 };
  const launcher: NamedProcess = { pid: 900_003, path: "C:\\Users\\me\\.local\\bin\\ardia.exe", uptime: 1 };
  const files = new Set(["C:\\Store\\cli\\2\\libexec\\esbuild.exe", "C:\\Users\\me\\.local\\bin\\ardia.cmd"]);
  const command = (path: string) => isCommand(path, (file) => files.has(file), "C:\\Other\\ardia.exe");
  const seen = (named: NamedProcess[], detailed: ArdiaProcess[] | null) => windowsSeen(named, undefined, Number.POSITIVE_INFINITY, () => detailed, command);

  test("another ardia command or its launcher isn't the browser", () => {
    expect(seen([cli, launcher], [{ pid: cli.pid, uptime: 1, launch: "ardia.exe mcp" }])).toEqual({ running: false });
    expect(isCommand("c:\\other\\ARDIA.exe", () => false, "C:\\Other\\ardia.exe")).toBe(true);
    expect(seen([browser, cli], [{ pid: browser.pid, uptime: 5, launch: "Ardia.exe" }, { pid: cli.pid, uptime: 1, launch: "ardia.exe mcp" }])).toEqual({ running: true, uptime: 5 });
  });

  test("a process query that times out keeps the browser the native lookup found", () => {
    expect(seen([browser, cli], null)).toEqual({ running: true, uptime: null });
    expect(seen([browser], [])).toEqual({ running: true, uptime: null });
    expect(seen([{ ...browser, path: "" }], null)).toEqual({ running: true, uptime: null });
  });

  test("an Ardia that has run for long needs no process query", () => {
    const asked = () => { throw new Error("asked"); };
    expect(windowsSeen([{ ...browser, uptime: 500 }], undefined, 60, asked, command)).toEqual({ running: true, uptime: 500 });
  });
});

describe("the start of a command inside its job", () => {
  const helper = () => new EventEmitter() as EventEmitter & Reporter;
  const settled = (started: Promise<void>) => started.then(() => "started", (error: unknown) => error);

  test("a started command and one that couldn't start are told apart", async () => {
    const good = helper();
    const started = settled(commandStarted(good, 5));
    good.emit("message", { started: true });
    expect(await started).toBe("started");
    const bad = helper();
    const failed = settled(commandStarted(bad, 5));
    bad.emit("message", { failed: "ENOENT" });
    expect(await failed).toMatchObject({ code: "ENOENT", errno: 2 });
    const gone = helper();
    const ended = settled(commandStarted(gone, 5));
    gone.emit("exit", 1, null);
    expect(await ended).toBeInstanceOf(HelperUntracked);
  });

  test("a late or cancelled start settles once and stops listening", async () => {
    const late = helper();
    const outcome = settled(commandStarted(late, 0.01));
    expect(await outcome).toBeInstanceOf(RunTimedOut);
    expect(late.listenerCount("message") + late.listenerCount("exit")).toBe(0);
    late.emit("message", { started: true });
    const stopping = helper();
    const abort = new AbortController();
    const cancelled = settled(commandStarted(stopping, 5, abort.signal));
    abort.abort();
    expect(await cancelled).toBeInstanceOf(RunCancelled);
    expect(stopping.listenerCount("message") + stopping.listenerCount("exit")).toBe(0);
  });
});

describe("busy and missing pipes", () => {
  test("only a busy pipe counts as full, and it outranks a missing one", async () => {
    const coded = (code: string) => Object.assign(new Error(code), { code });
    expect(noRoom(coded("EBUSY"))).toBe(true);
    for (const code of ["ENOENT", "EACCES", "EIO"]) expect(noRoom(coded(code))).toBe(false);
    expect(connectFailure(coded("EBUSY"))).toBeInstanceOf(SocketFull);
    for (const order of [["missing", "busy"], ["busy", "missing"]] as const) {
      const failed = firstAccepting(order, async (name) => { throw new Error(name); }, () => true, (error) => (error as Error).message === "busy");
      await expect(failed).rejects.toThrow("busy");
    }
    await expect(firstAccepting(["first", "second"], async (name) => { throw new Error(name); }, () => true)).rejects.toThrow("first");
  });

  function busyPipe(file: string): () => void {
    const handle = ownerOnlyPipe(file, true);
    expect(handle).not.toBe(INVALID_HANDLE);
    const client = new PipeSocket(file);
    client.on("error", () => {});
    let open = true;
    const free = () => {
      if (!open) return;
      open = false;
      client.destroy();
      win32Api().CloseHandle(handle);
    };
    cleanups.push(free);
    return free;
  }

  async function rootWithSlot(): Promise<{ root: string; primary: string; slot: string; state: AppTabState }> {
    const root = scratch("busy");
    writeFileSync(join(root, "ardia.pipes"), `${"f".repeat(32)}\n`);
    const [primary, slot] = controlPipePaths(root) as [string, string];
    const state: AppTabState = {
      endpoint: { ws: "ws://unused", source: "--port 1", explicit: true, instance: "test", control: primary, servedBy: null } as unknown as AppTabState["endpoint"],
      caller: null,
      dataDir: root,
      targetInfos: new Map(),
      appTabs: new Map(),
      appGenerations: new Map(),
    };
    return { root, primary, slot, state };
  }

  for (const which of ["primary", "slot"] as const) {
    windows(`every control client says the pipes are busy when only the ${which} exists and is busy`, async () => {
      const found = await rootWithSlot();
      busyPipe(found[which]);
      await Bun.sleep(50);
      const [direct, stream, app, link] = await Promise.all([
        call(found.root, "tabs", undefined).catch((error: unknown) => error),
        connectStream([found.primary, found.slot], null, undefined, undefined, undefined, found.root).catch((error: unknown) => error),
        appCall(found.state, "tabs", null, 5).catch((error: unknown) => error),
        openLink(found.state).catch((error: unknown) => error),
      ]);
      expect(direct).toMatchObject({ failure: { message: SOCKET_FULL, sent: false } });
      expect((stream as Error).message).toBe(SOCKET_FULL);
      expect(app).toBeInstanceOf(SocketFull);
      expect(link).toBeInstanceOf(SocketFull);
    }, 20_000);
  }

  windows("a call waits for a busy pipe to free up and is sent once", async () => {
    const { slot, state } = await rootWithSlot();
    const free = busyPipe(slot);
    const asked: string[] = [];
    const freed = Bun.sleep(300).then(() => {
      free();
      const server = new WindowsPipeServer(slot, (socket) => {
        let buffer = "";
        socket.on("error", () => {});
        socket.on("data", (chunk: Buffer) => {
          buffer += chunk.toString("utf8");
          for (let at = buffer.indexOf("\n"); at >= 0; at = buffer.indexOf("\n")) {
            const request = JSON.parse(buffer.slice(0, at)) as { id: number; method: string };
            buffer = buffer.slice(at + 1);
            asked.push(request.method);
            socket.write(`${JSON.stringify({ id: request.id, result: request.method === "hello" ? { app: "Ardia", protocol: 4 } : "done" })}\n`);
          }
        });
      }, () => {});
      cleanups.push(() => server.close());
    });
    expect(await appCall(state, "close_tab", null, 5)).toBe("done");
    await freed;
    expect(asked).toEqual(["hello", "close_tab"]);
  }, 20_000);
});

describe("site notes in Windows file names", () => {
  const sites = ["docs.example", "docs.example:8443", "[::1]", "[::1]:8443", "aux.example", "con.example", "nul.example", "aux", "com1.example:80", "auxiliary.example", "com10.example"];

  test("every site has its own legal name that reads back", () => {
    const stems = sites.map((site) => siteStem(site, true));
    expect(new Set(stems.map((stem) => stem.toLowerCase())).size).toBe(sites.length);
    for (const [index, stem] of stems.entries()) {
      expect(stem).not.toMatch(/[<>:"/\\|?*]|[. ]$/u);
      expect(stem).not.toMatch(/^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/iu);
      expect(siteOfStem(stem, true)).toBe(sites[index] as string);
    }
    for (const stem of ["%", "%6", "docs%2Eexample", "aux.example"]) expect(siteOfStem(stem, true)).toBeNull();
    expect(siteStem("aux.example:80", false)).toBe("aux.example:80");
  });

  test("notes and approvals stay separate per port and leave nothing behind when removed", () => {
    const root = scratch("notes");
    for (const site of sites) runRequest(root, { action: "set", site, text: `about ${site}` }, null);
    runRequest(root, { action: "approve", site: "docs.example:8443", text: null }, null, () => true);
    const rows = runRequest(root, { action: "list", site: null, text: null }, null).data as { notes: { site: string; status: string }[] };
    expect(rows.notes.map((row) => row.site).sort()).toEqual([...sites].sort());
    expect(rows.notes.filter((row) => row.status === "active").map((row) => row.site)).toEqual(["docs.example:8443"]);
    for (const site of sites) {
      expect(runRequest(root, { action: "get", site, text: null }, null).data).toMatchObject({ notes: `about ${site}\n` });
      runRequest(root, { action: "rm", site, text: null }, null);
    }
    expect(readdirSync(join(root, "Notes")).filter((name) => name !== ".ardia-directory.lock")).toEqual([]);
  });

  test("a note that can't be saved leaves no temporary file and keeps the approval it had", () => {
    const root = scratch("notes-failed");
    const folder = openFolder(root, true) as number;
    closeFd(folder);
    mkdirSync(join(root, "Notes", `${siteStem("blocked.example")}.md`));
    expect(() => runRequest(root, { action: "set", site: "blocked.example", text: "x" }, null)).toThrow();
    expect(readdirSync(join(root, "Notes")).filter((name) => name !== ".ardia-directory.lock")).toEqual(["blocked.example.md"]);
    const again = openFolder(root, false) as number;
    expect(listing(again)).toEqual([]);
    closeFd(again);
  });
});

describe("one lock per skill folder", () => {
  test("a folder and its alias name one destination before it exists", () => {
    const root = scratch("alias");
    mkdirSync(join(root, "real"));
    symlinkSync(join(root, "real"), join(root, "alias"), "junction");
    const wanted = join(root, "real", "skills", "ardia");
    expect(canonicalDestination(join(root, "alias", "skills", "ardia"))).toBe(wanted);
    expect(canonicalDestination(wanted)).toBe(wanted);
    mkdirSync(wanted, { recursive: true });
    expect(canonicalDestination(join(root, "alias", "skills", "ardia"))).toBe(wanted);
  });

  windows("a writer through the junction waits for the writer in the folder", async () => {
    const root = scratch("junction");
    mkdirSync(join(root, "real"));
    symlinkSync(join(root, "real"), join(root, "alias"), "junction");
    const note = join(root, "released");
    const holder = spawn(BUN, ["-e", `
      const { withWindowsMutex } = await import(${JSON.stringify(join(SOURCE, "windows.ts"))});
      withWindowsMutex(${JSON.stringify(join(root, "alias", "skills", "ardia"))}, () => {
        require("node:fs").writeSync(1, "held");
        Bun.sleepSync(600);
        require("node:fs").writeFileSync(${JSON.stringify(note)}, "");
      });
    `], { stdio: ["ignore", "pipe", "inherit"], windowsHide: true });
    await once(holder.stdout, "data");
    let releasedFirst = false;
    withWindowsMutex(join(root, "real", "skills", "ardia"), () => {
      releasedFirst = existsSync(note);
    });
    expect(releasedFirst).toBe(true);
  }, 20_000);
});

describe("Windows help and folders", () => {
  test("hooks help offers ardia hooks run and no macOS service", () => {
    for (const spec of ["ardia hooks", "ardia hooks install", "ardia hooks list", "ardia hooks run", "ardia hooks uninstall"]) {
      const help = helpFor(spec, { linux: false, windows: true, columns: 100 });
      expect(help).not.toMatch(/LaunchAgent|~\/Library|launchctl/u);
      expect(helpFor(spec, { linux: false, windows: false, columns: 100 })).not.toContain("Windows");
    }
    expect(helpFor("ardia hooks install", { linux: false, windows: true, columns: 100 })).toContain("ardia hooks run");
  });

  test("the command keeps its state in LOCALAPPDATA", () => {
    const local = process.env["LOCALAPPDATA"];
    process.env["LOCALAPPDATA"] = "C:\\Local";
    try {
      expect(defaultCliHome(false, true).replaceAll("/", "\\")).toBe("C:\\Local\\Ardia\\CLI");
    } finally {
      if (local === undefined) delete process.env["LOCALAPPDATA"];
      else process.env["LOCALAPPDATA"] = local;
    }
  });

  windows("hooks install, list and uninstall point to ardia hooks run", async () => {
    const said: string[] = [];
    const io = { out: (text: string) => said.push(text), err: (text: string) => said.push(text) } as unknown as Parameters<typeof hooksInstall>[0];
    const refused = () => Promise.reject(new Error("a macOS tool ran"));
    expect(await hooksInstall(io, undefined, refused, refused)).toBe(1);
    expect(await hooksUninstall(io, undefined, refused, refused)).toBe(0);
    expect(await hooksList(io, scratch("hooks"), false, refused, refused)).toBe(0);
    expect(said.filter((line) => line.includes("`ardia hooks run`"))).toHaveLength(3);
    expect(said.join("\n")).not.toContain("LaunchAgent");
  });
});

windows("private files and folders belong to this user from the start, and a refused one isn't left behind", () => {
  const root = scratch("owner");
  const dir = browseDir(root);
  try {
    expect(privateWindows(dir)).toBe(true);
    const { O_CREAT, O_EXCL, O_RDWR } = require("node:fs").constants as Record<string, number>;
    const flags = (O_CREAT as number) | (O_EXCL as number) | (O_RDWR as number);
    const fd = openPrivateFile("state", dir, flags);
    expect(privateWindows(fd)).toBe(true);
    closeFd(fd);
    expect(() => openPrivateFile("state", dir, flags)).toThrow("EEXIST");
  } finally {
    closeFd(dir);
  }
});

windows("an elevated program whose files would belong to Administrators still owns its private ones", () => {
  const root = scratch("elevated");
  const program = `
    const { dlopen, ptr } = await import("bun:ffi");
    const { constants, writeFileSync } = await import("node:fs");
    const { openPath, O_DIRECTORY } = await import(${JSON.stringify(join(SOURCE, "libc.ts"))});
    const { browseDir, openPrivateFile } = await import(${JSON.stringify(join(SOURCE, "browse", "paths.ts"))});
    const { privateWindows, wide } = await import(${JSON.stringify(join(SOURCE, "windows.ts"))});
    const security = dlopen("advapi32.dll", {
      OpenProcessToken: { args: ["u64", "u32", "ptr"], returns: "bool" },
      ConvertStringSidToSidW: { args: ["ptr", "ptr"], returns: "bool" },
      SetTokenInformation: { args: ["u64", "u32", "ptr", "u32"], returns: "bool" },
    }).symbols;
    const token = Buffer.alloc(8);
    const administrators = Buffer.alloc(8);
    security.OpenProcessToken(0xffffffffffffffffn, 0x88, ptr(token));
    security.ConvertStringSidToSidW(ptr(wide("S-1-5-32-544")), ptr(administrators));
    if (!security.SetTokenInformation(token.readBigUInt64LE(), 4, ptr(administrators), 8)) {
      console.log("not elevated");
      process.exit(0);
    }
    const root = ${JSON.stringify(root)};
    writeFileSync(root + "\\\\ordinary", "");
    const plain = openPath(root + "\\\\ordinary", constants.O_RDONLY);
    const ordinary = [privateWindows(plain), privateWindows(plain, true)].join();
    const dir = browseDir(root);
    const file = openPrivateFile("state", dir, constants.O_CREAT | constants.O_EXCL | constants.O_RDWR);
    console.log(ordinary, privateWindows(dir), privateWindows(file));
  `;
  const ran = spawnSync(BUN, ["-e", program], { encoding: "utf8", windowsHide: true, timeout: 20_000 });
  expect(ran.stderr).toBe("");
  expect(["false,true true true", "not elevated"]).toContain(ran.stdout.trim());
  if (process.env["GITHUB_ACTIONS"]) expect(ran.stdout.trim()).toBe("false,true true true");
}, 30_000);

describe("commands started on Windows", () => {
  windows("a missing program is a startup error, and one that ran keeps its status and output", async () => {
    const missing = await run([join(scratch("missing"), "nothing.exe")], { timeout: 20 }).catch((error: unknown) => error);
    expect(missing).toBeInstanceOf(SpawnFailed);
    expect((missing as SpawnFailed).code).toBe("ENOENT");
    const code = "process.stdout.write(String(process.env.NODE_CHANNEL_FD)); process.stderr.write('err'); process.exit(1)";
    for (let index = 0; index < 5; index += 1) {
      const ran = await run([BUN, "-e", code], { timeout: 20 });
      expect([ran.code, ran.stdout.toString(), ran.stderr.toString()]).toEqual([1, "undefined", "err"]);
    }
    const echoed = await run([BUN, "-e", "process.stdout.write(require('node:fs').readFileSync(0))"], { timeout: 20, input: Buffer.from("given") });
    expect(echoed.stdout.toString()).toBe("given");
  }, 60_000);

  windows("npm is found the way a terminal finds it", async () => {
    const ran = await run(["npm", "--version"], { timeout: 30 });
    expect(ran.stdout.toString()).toMatch(/^\d+\.\d+\.\d+/u);
  }, 40_000);

  const marking = (name: string): { file: string; program: string[] } => {
    const file = join(scratch(name), "ran");
    return { file, program: [BUN, "-e", `require("node:fs").writeFileSync(${JSON.stringify(file)}, ""); setInterval(() => {}, 1000)`] };
  };

  windows("stopping a hook while its helper starts cancels the program", async () => {
    const { file, program } = marking("stopped");
    const log = memoryLog();
    const runner = new HookRunner(hookFrom(object({ name: "slow", on: ["tab.opened"], run: program })) as Hook, log, true);
    runner.offer(object({ event: "tab.opened", data: {} }));
    await Bun.sleep(0);
    const began = performance.now();
    await runner.stop();
    expect(performance.now() - began).toBeLessThan(2500);
    await Bun.sleep(1000);
    expect(existsSync(file)).toBe(false);
    expect(runner.done).toBe(true);
    expect(log.lines).toEqual([]);
  }, 20_000);

  windows("the helper's start counts toward a decision's deadline", async () => {
    const { file, program } = marking("decided");
    const neverReports = spyOn(WindowsJob.prototype, "assign").mockImplementation(() => true);
    cleanups.push(() => neverReports.mockRestore());
    let listened = false;
    const starting = spawnGroup(program, { startWithin: 0.05 }, () => { listened = true; });
    await expect(starting).rejects.toBeInstanceOf(RunTimedOut);
    expect(listened).toBe(false);
    const log = memoryLog();
    const hook = hookFrom(object({ name: "late", on: "link.opening", run: program })) as Hook;
    const decider = new Decider(log);
    const answers: unknown[] = [];
    const began = performance.now();
    decider.handle(object({ decide: "d", event: "link.opening", hook: "late", revision: "r", deadline: 50, data: {} }), new Map([["late", ["r", hook]]]), { answer: async (_id, answer) => answers.push(answer) > 0 });
    await decider.running.get("d")?.done;
    expect(performance.now() - began).toBeLessThan(1500);
    expect(log.lines).toEqual(["hook late: no answer in 50 ms; Ardia used its default"]);
    expect(answers).toEqual([]);
    await Bun.sleep(1000);
    expect(existsSync(file)).toBe(false);
  }, 20_000);
});

describe("the shutdown watchdog", () => {
  const child = (body: string) =>
    spawnSync(BUN, ["-e", `const { armWatchdog, disarmWatchdog, loadLibc } = await import(${JSON.stringify(join(SOURCE, "libc.ts"))}); loadLibc(${JSON.stringify(process.env["ARDIA_LIBC_FILE"] ?? "")} || undefined); ${body}`], { encoding: "utf8", windowsHide: true, timeout: 15_000 });

  windows("ends a process whose shutdown is stuck in synchronous work", () => {
    const began = performance.now();
    const ran = child("console.log(armWatchdog(0, '', 0n, 0n, 300, 7)); const until = Date.now() + 10000; while (Date.now() < until) {} process.exit(9);");
    expect([ran.status, ran.stdout.trim()]).toEqual([7, "0"]);
    expect(performance.now() - began).toBeLessThan(8000);
  }, 20_000);

  windows("leaves a finished shutdown alone and can be armed again", () => {
    const ran = child("console.log(armWatchdog(0, '', 0n, 0n, 300, 7), armWatchdog(0, '', 0n, 0n, 300, 7) < 0, disarmWatchdog(), disarmWatchdog()); Bun.sleepSync(700); console.log(armWatchdog(0, '', 0n, 0n, 60000, 7), disarmWatchdog()); process.exit(0);");
    expect([ran.status, ran.stdout.trim().split(/\r?\n/u)]).toEqual([0, ["0 true 0 0", "0 0"]]);
  }, 20_000);
});

