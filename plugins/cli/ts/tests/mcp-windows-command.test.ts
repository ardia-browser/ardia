import { afterEach, expect, test } from "bun:test";
import "./libc-loaded.ts";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, win32 } from "node:path";
import { type CommandCheck, type Installed, savedCommand, windowsExtensions } from "../src/mcp/command.ts";
import { MCP_HELP } from "../src/mcp/index.ts";
import { CLIENTS, configPaths, manage, type ManageArgs, manageMain, outcomeLine, tomlEntry } from "../src/mcp/install.ts";

const WINDOWS = process.platform === "win32";
const windows = test.skipIf(!WINDOWS);
const posix = test.skipIf(WINDOWS);
const SELF = "C:\\Tools\\ardia-cli-0.1.0\\bin\\ardia.exe";
const folders: string[] = [];

afterEach(() => {
  for (const folder of folders.splice(0)) rmSync(folder, { recursive: true, force: true });
});

function scratch(): string {
  const folder = realpathSync.native(mkdtempSync(join(tmpdir(), "ardia-mcp-command-")));
  folders.push(folder);
  return folder;
}

function configs(root: string) {
  return configPaths({ ARDIA_MCP_CLAUDE_CONFIG: join(root, "claude.json"), ARDIA_MCP_CODEX_CONFIG: join(root, "codex", "config.toml"), ARDIA_MCP_CURSOR_CONFIG: join(root, "cursor", "mcp.json"), ARDIA_MCP_ANTIGRAVITY_CONFIG: join(root, "antigravity", "mcp_config.json") }, root);
}

const install = (extra: Partial<ManageArgs> = {}): ManageArgs => ({ action: "install", clients: [...CLIENTS], dryRun: false, json: false, command: null, help: false, ...extra });
const installed = (self: string | null, onPath: string | null = null): Installed => ({ self, onPath: () => onPath });

function savedCommands(root: string): (string | undefined)[] {
  const paths = configs(root);
  const json = (file: string) => (JSON.parse(readFileSync(file, "utf8")) as { mcpServers: { ardia: { command: string } } }).mcpServers.ardia.command;
  return [json(paths.claude), tomlEntry(readFileSync(paths.codex, "utf8"))?.command, json(paths.cursor), json(paths.antigravity)];
}

test("on Windows every client gets the full path, also where a bare name was saved before", () => {
  const root = scratch();
  const paths = configs(root);
  manage(install(), paths, () => "ardia", false);
  expect(savedCommands(root)).toEqual(["ardia", "ardia", "ardia", "ardia"]);
  const outcomes = manage(install(), paths, (given) => savedCommand(given, true, installed(SELF)), true);
  expect(outcomes.map((outcome) => outcome.change)).toEqual(["updated", "updated", "updated", "updated"]);
  expect(savedCommands(root)).toEqual([SELF, SELF, SELF, SELF]);
});

test("on Windows an install that can't find the command saves nothing", () => {
  const root = scratch();
  for (const command of [null, "no-such-ardia"]) {
    expect(() => manage(install({ command }), configs(root), (given) => savedCommand(given, true, installed(null)), true)).toThrow("--command");
  }
  for (const file of Object.values(configs(root))) expect(existsSync(file)).toBe(false);
});

test("macOS and Linux keep the name on PATH and any command given", () => {
  const root = scratch();
  manage(install(), configs(root), (given) => savedCommand(given, false), false);
  expect(savedCommands(root)).toEqual(["ardia", "ardia", "ardia", "ardia"]);
  expect(savedCommand("./ardia", false)).toBe("./ardia");
});

test("status points out a bare name only on Windows", () => {
  const outcome = { client: "claude", name: "Claude Code", path: "/c.json", change: "unchanged", written: false, matches: true, entry: { command: "ardia", args: ["mcp"] } } as const;
  const entry = { ...outcome, entry: { command: "ardia", args: ["mcp"] } };
  expect(outcomeLine(entry, "status", false, true)).toContain("run ardia mcp install");
  expect(outcomeLine(entry, "status", false, false)).toBe("✓ Claude Code: ardia mcp (/c.json)");
  expect(outcomeLine({ ...entry, entry: { command: SELF, args: ["mcp"] } }, "status", false, true, { exists: (file) => file === SELF })).toBe(`✓ Claude Code: ${SELF} mcp (/c.json)`);
  const missingSelf = outcomeLine({ ...entry, entry: { command: SELF, args: ["mcp"] } }, "status", false, true, { exists: () => false });
  expect(missingSelf).toStartWith("✗");
  expect(missingSelf).toContain("executable not found");
  expect(outcomeLine({ ...entry, entry: { command: process.execPath, args: ["mcp"] } }, "status", false)).toBe(`✓ Claude Code: ${process.execPath} mcp (/c.json)`);
  expect(MCP_HELP.includes("-- ardia mcp")).toBe(!WINDOWS);
});

test("status flags missing, quoted, and PATHEXT-unmatched absolute commands across platforms", () => {
  const status = (command: string, isWin: boolean, check?: CommandCheck) =>
    outcomeLine({ client: "claude", name: "Claude Code", path: "/c.json", change: "unchanged", written: false, matches: false, entry: { command, args: ["mcp"] } }, "status", false, isWin, check);

  const present = new Set([
    "C:\\Tools\\ardia.exe",
    "C:\\Tools\\ardia.cmd",
    "C:\\Tools\\ardia.bat",
    "C:\\Tools\\ardia.com",
    "C:\\Tools\\ardia.ps1",
    "C:\\Tools\\ardia.v2.exe",
    "C:/Tools/ardia.exe",
    "\\\\?\\C:\\Tools\\ardia.exe",
    "C:\\root\\tools\\ardia.exe",
    "C:\\Tools\\.exe",
    "C:\\Tools\\ardia.exe.cmd",
    "/opt/ardia/bin/ardia",
    "/opt/tools/ardia",
  ]);
  const has = (file: string) => present.has(file);

  for (const good of ["C:\\Tools\\ardia.exe", "C:\\Tools\\ardia.cmd", "C:\\Tools\\ardia.bat", "C:\\Tools\\ardia.com", "C:/Tools/ardia.exe", "\\\\?\\C:\\Tools\\ardia.exe"]) {
    expect(status(good, true, { exists: has })).toStartWith("✓");
  }
  expect(status("C:\\Tools\\ARDIA.EXE", true, { exists: (file) => file.toLowerCase() === "c:\\tools\\ardia.exe" })).toStartWith("✓");
  expect(status("C:\\Missing\\ardia.exe", true, { exists: has })).toStartWith("✗");
  expect(status("C:\\root\\tools;previous\\ardia.exe", true, { exists: has })).toStartWith("✗");
  expect(status("C:\\root\\tools;previous\\ardia.exe", true, { exists: (file) => file === "C:\\root\\tools;previous\\ardia.exe" })).toStartWith("✓");

  expect(status("C:\\Tools\\ardia", true, { exists: (file) => file === "C:\\Tools\\ardia.exe", pathext: "" })).toStartWith("✓");
  expect(status("C:\\Tools\\ardia", true, { exists: (file) => file === "C:\\Tools\\ardia.cmd", pathext: ".COM;.EXE;.BAT;.CMD" })).toStartWith("✓");
  expect(status("C:\\Tools\\ardia", true, { exists: has, pathext: ".PS1;.CMD" })).toStartWith("✓");
  expect(status("C:\\Tools\\ardia", true, { exists: (file) => file === "C:\\Tools\\ardia.exe", pathext: ".PS1;.CMD" })).toStartWith("✗");
  expect(status("C:\\Tools\\ardia.v2", true, { exists: has })).toStartWith("✓");
  expect(status("C:\\Tools\\ardia.exe", true, { exists: (file) => file === "C:\\Tools\\ardia.exe.cmd" })).toStartWith("✗");
  expect(status("C:\\Tools\\", true, { exists: has })).toStartWith("✗");
  expect(windowsExtensions("")).toEqual([".com", ".exe", ".bat", ".cmd"]);
  expect(windowsExtensions(" ; bad; .PS1 ; .cmd ; .CMD ; no-dot ")).toEqual([".ps1", ".cmd"]);
  expect(windowsExtensions(" ; bad; no-dot ")).toEqual([".com", ".exe", ".bat", ".cmd"]);

  for (const quoted of ['"C:\\Tools\\ardia.exe"', "'C:\\Tools\\ardia.exe'"]) {
    expect(status(quoted, true, { exists: has })).toStartWith("✗");
  }
  const checked: string[] = [];
  for (const skipped of [".\\tools\\ardia.exe", "tools\\ardia.exe", "\\tools\\ardia.exe", "C:tools\\ardia.exe", "\\\\server\\share\\ardia.exe", "\\\\?\\UNC\\server\\share\\ardia.exe"]) {
    expect(status(skipped, true, { exists: (file) => { checked.push(file); return false; } })).toStartWith("✓");
  }
  expect(checked).toEqual([]);

  const missingPosix = status("/opt/ardia/bin/missing", false, { exists: has });
  expect(missingPosix).toStartWith("✗");
  expect(missingPosix).toContain("executable not found");
  expect(missingPosix).toContain("run ardia mcp install to update it");
  expect(status("/opt/ardia/bin/ardia", false, { exists: has })).toStartWith("✓");
  expect(status("/opt/tools;previous/ardia", false, { exists: has })).toStartWith("✗");
  expect(status("/opt/tools;previous/ardia", false, { exists: (file) => file === "/opt/tools;previous/ardia" })).toStartWith("✓");
  for (const quoted of ['"/opt/ardia/bin/ardia"', "'/opt/ardia/bin/ardia'"]) {
    expect(status(quoted, false, { exists: has })).toStartWith("✗");
  }
  for (const blank of ["", "   "]) {
    expect(status(blank, false, { exists: has })).toStartWith("✗");
  }
  for (const relative of ["ardia", "./ardia", "bin/ardia"]) {
    expect(status(relative, false, { exists: has })).toStartWith("✓");
  }
});

posix("status checks real executables, modes, directories, and symlinks on macOS and Linux", () => {
  const root = scratch();
  const status = (command: string) => outcomeLine({ client: "claude", name: "Claude Code", path: "/c.json", change: "unchanged", written: false, matches: false, entry: { command, args: ["mcp"] } }, "status", false, false);
  const decoy = join(root, "tools", "ardia");
  mkdirSync(dirname(decoy), { recursive: true });
  writeFileSync(decoy, "");
  chmodSync(decoy, 0o755);

  const toolDir = join(root, "tools;previous");
  const tool = join(toolDir, "ardia");
  expect(status(tool)).toStartWith("✗");
  expect(status(tool)).toContain("executable not found");

  mkdirSync(tool, { recursive: true });
  expect(status(tool)).toStartWith("✗");
  rmSync(tool, { recursive: true, force: true });

  writeFileSync(tool, "");
  chmodSync(tool, 0o644);
  expect(status(tool)).toStartWith("✗");

  chmodSync(tool, 0o755);
  expect(status(tool)).toStartWith("✓");
  expect(status(`"${tool}"`)).toStartWith("✗");

  const validLink = join(root, "valid-link");
  symlinkSync(tool, validLink);
  expect(status(validLink)).toStartWith("✓");

  const brokenLink = join(root, "broken-link");
  symlinkSync(join(root, "does-not-exist"), brokenLink);
  expect(status(brokenLink)).toStartWith("✗");

  const plainFile = join(root, "plain");
  writeFileSync(plainFile, "");
  chmodSync(plainFile, 0o644);
  const plainLink = join(root, "plain-link");
  symlinkSync(plainFile, plainLink);
  expect(status(plainLink)).toStartWith("✗");

  const loopA = join(root, "loop-a");
  const loopB = join(root, "loop-b");
  symlinkSync(loopB, loopA);
  symlinkSync(loopA, loopB);
  expect(status(loopA)).toStartWith("✗");
  expect(status("./tools/ardia")).toStartWith("✓");

  const paths = configs(root);
  manage(install({ command: tool }), paths, (given) => savedCommand(given, false), false);
  rmSync(tool);
  let textOut = "";
  expect(manageMain({ action: "status", clients: [...CLIENTS], dryRun: false, json: false, command: null, help: false }, (text) => (textOut += text), paths, (given) => savedCommand(given, false))).toBe(0);
  const statusLines = textOut.trim().split("\n");
  expect(statusLines).toHaveLength(3);
  for (const line of statusLines) {
    expect(line).toStartWith("✗");
    expect(line).toContain("executable not found");
  }
  let jsonOut = "";
  expect(manageMain({ action: "status", clients: [...CLIENTS], dryRun: false, json: true, command: null, help: false }, (text) => (jsonOut += text), paths, (given) => savedCommand(given, false))).toBe(0);
  const parsed = JSON.parse(jsonOut) as { success: boolean; action: string; clients: { client: string }[] };
  expect(parsed.success).toBe(true);
  expect(parsed.action).toBe("status");
  expect(parsed.clients.map((item) => item.client)).toEqual([...CLIENTS]);
});

test("managed launcher lookup handles semicolon folders and foreign launchers across platforms", () => {
  const self = "C:\\root\\ours;v1\\ProgramsV3\\cli\\0.1.0\\bin\\ardia.exe";
  const ours = "C:\\root\\ours;v1\\bin\\ardia.exe";
  const decoy = "C:\\root\\ours\\ardia.exe";
  const custom = "C:\\root\\custom;v2\\ardia.exe";
  const foreign = "C:\\root\\foreign\\ardia.exe";
  const relative = "relative\\ardia.exe";
  const cmd = (climb: string) => `@setlocal DisableDelayedExpansion\r\n@set "ARDIA_LAUNCHER=cli/current/bin/ardia.exe"\r\n@set "ARDIA_VERSION="\r\n@set /p ARDIA_VERSION=<"%~dp0${climb}cli\\current"\r\n`;
  const scripts = new Map<string, string>([
    ["C:\\root\\ours;v1\\bin\\ardia.cmd", cmd("..\\ProgramsV3\\")],
    ["C:\\root\\ours\\ardia.cmd", cmd("..\\ours;v1\\ProgramsV3\\")],
    ["C:\\root\\custom;v2\\ardia.cmd", cmd("..\\ours;v1\\ProgramsV3\\")],
    ["C:\\root\\foreign\\ardia.cmd", cmd("..\\other\\ProgramsV3\\")],
    ["relative\\ardia.cmd", cmd("..\\ours;v1\\ProgramsV3\\")],
  ]);
  const targets = new Map<string, string>([
    ["c:\\root\\ours;v1\\programsv3\\cli\\current", "C:\\root\\ours;v1\\ProgramsV3\\cli\\0.1.0"],
    ["c:\\root\\other\\programsv3\\cli\\current", "C:\\root\\other\\ProgramsV3\\cli\\0.1.0"],
  ]);
  const realpath = (file: string) => targets.get(win32.normalize(file).toLowerCase()) ?? null;
  const readFile = (file: string) => {
    const text = scripts.get(file);
    if (text === undefined) throw new Error(`missing ${file}`);
    return text;
  };
  const withFiles = (files: readonly string[], onPath: string | null = null): Installed => {
    const present = new Set(files);
    return { self, onPath: () => onPath, isFile: (file) => present.has(file), readFile, realpath };
  };

  expect(savedCommand(null, true, withFiles([ours, decoy]))).toBe(ours);
  expect(savedCommand(null, true, withFiles([decoy]))).toBe(self);
  expect(savedCommand(null, true, withFiles([custom, decoy], custom))).toBe(custom);
  expect(savedCommand(null, true, withFiles([foreign, decoy], foreign))).toBe(self);
  expect(savedCommand(null, true, withFiles([relative, decoy], relative))).toBe(self);
});

windows("status checks the exact saved executable after a standalone install moves", () => {
  const root = scratch();
  const status = (command: string) => outcomeLine({ client: "claude", name: "Claude Code", path: "/c.json", change: "unchanged", written: false, matches: false, entry: { command, args: ["mcp"] } }, "status", false, true);
  const toolDir = join(root, "tools;previous");
  const tool = join(toolDir, "ardia.exe");
  const withoutExt = join(toolDir, "ardia");
  mkdirSync(join(root, "tools"));
  writeFileSync(join(root, "tools", "ardia.exe"), "");
  expect(status(tool)).toContain("run ardia mcp install");
  mkdirSync(tool, { recursive: true });
  expect(status(tool)).toStartWith("✗");
  rmSync(tool, { recursive: true, force: true });
  writeFileSync(tool, "");
  expect(status(tool)).toStartWith("✓");
  expect(status(`"${tool}"`)).toStartWith("✗");
  expect(status(withoutExt)).toStartWith("✓");
  rmSync(tool);
  expect(status(withoutExt)).toStartWith("✗");
  expect(status(".\\tools\\ardia.exe")).toStartWith("✓");
});

windows("a managed launcher in a folder with a semicolon is still found", () => {
  const root = scratch();
  const self = store(join(root, "ours;v1"));
  const decoy = join(root, "ours", "ardia.exe");
  mkdirSync(dirname(decoy), { recursive: true });
  writeFileSync(decoy, "");
  const ours = launcher(join(root, "ours;v1", "bin"), "..\\ProgramsV3\\");
  expect(savedCommand(null, true, installed(self, null))).toBe(ours);
});

function launcher(folder: string, climb: string): string {
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "ardia.exe"), "");
  writeFileSync(join(folder, "ardia.cmd"), `@setlocal DisableDelayedExpansion\r\n@set "ARDIA_LAUNCHER=cli/current/bin/ardia.exe"\r\n@set "ARDIA_VERSION="\r\n@set /p ARDIA_VERSION=<"%~dp0${climb}cli\\current"\r\n`);
  return join(folder, "ardia.exe");
}

function store(root: string): string {
  const self = join(root, "ProgramsV3", "cli", "0.1.0", "bin", "ardia.exe");
  mkdirSync(dirname(self), { recursive: true });
  writeFileSync(self, "");
  writeFileSync(join(root, "ProgramsV3", "cli", "current"), "0.1.0\r\n");
  return self;
}

windows("an install Ardia manages saves its launcher, which outlives updates, whatever is on PATH", () => {
  const root = scratch();
  const self = store(join(root, "ours"));
  const other = store(join(root, "other"));
  const ours = launcher(join(root, "ours", "bin"), "..\\ProgramsV3\\");
  const foreign = launcher(join(root, "other", "bin"), "..\\ProgramsV3\\");
  for (const onPath of [null, foreign, ours]) expect(savedCommand(null, true, installed(self, onPath))).toBe(ours);
  expect(savedCommand(null, true, installed(other, ours))).toBe(foreign);
});

windows("a launcher elsewhere counts only when it starts this install", () => {
  const root = scratch();
  const self = store(join(root, "ours"));
  store(join(root, "other"));
  const custom = launcher(join(root, "custom"), "..\\ours\\ProgramsV3\\");
  const foreign = launcher(join(root, "foreign"), "..\\other\\ProgramsV3\\");
  const bare = join(root, "bare", "ardia.exe");
  mkdirSync(dirname(bare));
  writeFileSync(bare, "");
  expect(savedCommand(null, true, installed(self, custom))).toBe(custom);
  for (const onPath of [null, foreign, bare]) expect(savedCommand(null, true, installed(self, onPath))).toBe(self);
});

windows("a command given by name or relative path is saved in full", () => {
  const root = scratch();
  const tool = join(root, "ardia.exe");
  writeFileSync(tool, "");
  const program = `
    const { savedCommand } = await import(${JSON.stringify(join(import.meta.dir, "..", "src", "mcp", "command.ts"))});
    console.log(JSON.stringify([savedCommand(".\\\\ardia.exe"), savedCommand("ardia"), savedCommand(null)]));
  `;
  const run = (search: string) => {
    const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => name.toUpperCase() !== "PATH"));
    const ran = spawnSync(process.execPath, ["-e", program], { cwd: root, encoding: "utf8", windowsHide: true, timeout: 20_000, env: { ...env, PATH: search } });
    expect(ran.stderr).toBe("");
    return JSON.parse(ran.stdout) as (string | null)[];
  };
  expect(run("")).toEqual([tool, null, null]);
  expect(run(root)).toEqual([tool, tool, null]);
}, 60_000);
