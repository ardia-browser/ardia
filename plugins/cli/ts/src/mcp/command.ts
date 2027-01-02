import { accessSync, constants as fsConstants, readFileSync, realpathSync, statSync } from "node:fs";
import { win32 } from "node:path";
import { isCompiledPath } from "../install.ts";
import { expandUser, WINDOWS } from "../paths.ts";
import { isWindowsFile, WINDOWS_EXTENSIONS, windowsProgram } from "../proc/program.ts";
import { windowsFold } from "../windows.ts";

const LAUNCHER_MARKER = '@set "ARDIA_LAUNCHER=cli/current/bin/ardia.exe"';
const LAUNCHER_POINTER = /^@set \/p ARDIA_VERSION=<"%~dp0([^"%]+)"\r?$/mu;
const WINDOWS_ABSOLUTE_DIR = /^(?:[a-z]:[\\/]|[\\/]{2}[^\\/])/iu;
const WINDOWS_DRIVE_ABSOLUTE = /^(?:[\\/]{2}[?.][\\/])?[a-z]:[\\/]/iu;
const QUOTED = /^(?:"([^"]+)"|'([^']+)')$/u;

export type Installed = {
  self: string | null;
  onPath: () => string | null;
  isFile?: (path: string) => boolean;
  readFile?: (path: string) => string;
  realpath?: (path: string) => string | null;
};

const RUNNING: Installed = {
  self: isCompiledPath(import.meta.path) ? process.execPath : null,
  onPath: () => windowsProgram("ardia.exe"),
};

export function isBareName(command: string): boolean {
  return !/[\\/:]/u.test(command);
}

function real(path: string): string | null {
  try {
    return windowsFold(realpathSync.native(path));
  } catch {
    return null;
  }
}

function launcherFor(self: string, installed: Installed): string | null {
  const onPath = installed.onPath();
  const isFile = installed.isFile ?? isWindowsFile;
  const readFile = installed.readFile ?? ((file: string) => readFileSync(file, "utf8"));
  const resolveReal = installed.realpath ?? real;
  const plugin = win32.resolve(self, "..", "..", "..");
  const pointer = resolveReal(win32.join(plugin, "current"));
  if (pointer === null) return null;
  for (const folder of [win32.resolve(plugin, "..", "..", "bin"), ...(onPath === null ? [] : [win32.dirname(onPath)])]) {
    if (!WINDOWS_ABSOLUTE_DIR.test(folder)) continue;
    const launcher = win32.join(folder, "ardia.exe");
    if (!isFile(launcher)) continue;
    try {
      const text = readFile(win32.join(folder, "ardia.cmd"));
      const target = LAUNCHER_POINTER.exec(text)?.[1];
      if (text.includes(LAUNCHER_MARKER) && target !== undefined && resolveReal(win32.join(folder, target)) === pointer) return launcher;
    } catch {}
  }
  return null;
}

function isPosixExecutable(file: string): boolean {
  try {
    const info = statSync(file);
    if (!info.isFile() || (info.mode & 0o111) === 0) return false;
    accessSync(file, fsConstants.X_OK);
    return true;
  } catch {
    return false;
  }
}

export function windowsExtensions(pathext: string | undefined = process.env["PATHEXT"]): readonly string[] {
  if (!pathext) return WINDOWS_EXTENSIONS;
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of pathext.split(";")) {
    const ext = raw.trim().toLowerCase();
    if (!/^\.[^.\\/:*?"<>|\s]+$/u.test(ext) || seen.has(ext)) continue;
    seen.add(ext);
    out.push(ext);
  }
  return out.length > 0 ? out : WINDOWS_EXTENSIONS;
}

function isCheckedAbsolute(command: string, windows: boolean): boolean {
  return windows ? WINDOWS_DRIVE_ABSOLUTE.test(command) : command.startsWith("/");
}

export type CommandCheck = {
  exists?: (file: string) => boolean;
  pathext?: string;
};

export function missingCommand(command: string, windows: boolean = WINDOWS, check: CommandCheck = {}): boolean {
  if (command.trim() === "") return true;
  const quoted = QUOTED.exec(command);
  if (quoted !== null) {
    const inner = (quoted[1] ?? quoted[2]) as string;
    return isCheckedAbsolute(inner, windows);
  }
  if (!isCheckedAbsolute(command, windows)) return false;
  const exists = check.exists ?? (windows ? isWindowsFile : isPosixExecutable);
  if (!windows) return !exists(command);
  if (exists(command)) return false;
  if (/[\\/]$/u.test(command)) return true;
  const extensions = windowsExtensions(check.pathext);
  const ext = win32.extname(command).toLowerCase();
  if (extensions.includes(ext) || (WINDOWS_EXTENSIONS as readonly string[]).includes(ext)) return true;
  return !extensions.some((suffix) => exists(command + suffix));
}

export function savedCommand(given: string | null, windows: boolean = WINDOWS, installed: Installed = RUNNING): string | null {
  if (!windows) return given;
  if (given !== null && given.trim()) return isBareName(given) ? windowsProgram(given) : win32.resolve(expandUser(given));
  return installed.self === null ? null : launcherFor(installed.self, installed) ?? installed.self;
}
