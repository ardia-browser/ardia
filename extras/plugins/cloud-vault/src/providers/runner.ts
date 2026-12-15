import { ProviderError } from "./types.ts";
import type { ExecOptions, ExecResult, FsLike, ProviderDeps } from "./types.ts";

export const ALLOWED_BINARIES = ["op", "bw", "pass-cli", "open"] as const;

export type AllowedBinary = (typeof ALLOWED_BINARIES)[number];

export const VETTED_DIRS = [
  "/opt/homebrew/bin",
  "/usr/local/bin",
  "~/.local/bin",
  "~/.npm-global/bin",
  "/opt/local/bin",
  "~/bin",
] as const;

export const CREDENTIAL_LIMITS = {
  title: 1024,
  username: 1024,
  password: 4096,
  url: 2048,
  urlsPerItem: 64,
  notes: 4096,
  vaultName: 256,
  itemId: 512,
  defaultOutputBytes: 33_554_432,
  maxOutputBytes: 167_772_160,
  defaultTimeoutMs: 30_000,
} as const;

export const UNKNOWN_LEADING_OPTION = "an option Ardia doesn't know comes before the command";

type DeniedRule = {
  argv: readonly string[];
  withFlags?: readonly string[];
  reason: string;
};

const GLOBAL_FLAGS: Readonly<Record<string, readonly string[]>> = {
  op: ["--account", "--config", "--encoding", "--format", "--iso-timestamps", "--no-color", "--session", "--cache", "--debug"],
  bw: ["--nointeraction", "--raw", "--pretty", "--response", "--cleanexit", "--quiet", "--session"],
  "pass-cli": ["--output", "--quiet", "--verbose"],
};

const VALUED_GLOBAL_FLAGS: Readonly<Record<string, readonly string[]>> = {
  op: ["--account", "--config", "--encoding", "--format", "--session"],
  bw: ["--session"],
  "pass-cli": ["--output"],
};

const DENIED_COMMANDS: Readonly<Record<string, readonly DeniedRule[]>> = {
  op: [
    { argv: ["run"], reason: "runs other programs" },
    { argv: ["inject"], reason: "runs other programs" },
    { argv: ["plugin"], reason: "runs other programs" },
    { argv: ["read"], withFlags: ["--out-file", "-o"], reason: "writes files" },
    { argv: ["document", "get"], withFlags: ["--out-file", "-o"], reason: "writes files" },
    { argv: ["service-account"], reason: "mints credentials" },
    { argv: ["connect"], reason: "mints credentials" },
    { argv: ["events-api"], reason: "mints credentials" },
    { argv: ["item", "share"], reason: "shares data" },
    { argv: ["update"], withFlags: ["--directory"], reason: "writes files" },
  ],
  bw: [
    { argv: ["serve"], reason: "opens a server" },
    { argv: ["send"], reason: "shares data" },
    { argv: ["export"], reason: "writes files" },
    { argv: ["encode"], reason: "writes files" },
    { argv: ["get", "attachment"], reason: "writes files" },
    { argv: ["import"], reason: "reads files" },
    { argv: ["create", "attachment"], withFlags: ["--file"], reason: "reads files" },
    { argv: ["receive"], withFlags: ["--output"], reason: "writes files" },
  ],
  "pass-cli": [
    { argv: ["run"], reason: "runs other programs" },
    { argv: ["inject"], reason: "runs other programs" },
    { argv: ["ssh-agent"], reason: "opens an agent" },
  ],
};

const CONTROL_AND_BIDI = /[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb]/g;
const HAS_CONTROL_AND_BIDI = new RegExp(CONTROL_AND_BIDI.source);
const MULTILINE_CONTROL_AND_BIDI = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb]/g;
const URL_FORBIDDEN = /[\s\u0000-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb]/;

export function isAllowedBinary(binary: string): binary is AllowedBinary {
  return (ALLOWED_BINARIES as readonly string[]).includes(binary);
}

function flagName(token: string): string {
  const eq = token.indexOf("=");
  return eq < 0 ? token : token.slice(0, eq);
}

function spellsFlag(token: string, flag: string): boolean {
  return token === flag || token.startsWith(`${flag}=`) || (!flag.startsWith("--") && flag.length === 2 && token.startsWith(flag));
}

function afterGlobals(binary: string, args: readonly string[]): readonly string[] {
  const globals = GLOBAL_FLAGS[binary] ?? [];
  const valued = VALUED_GLOBAL_FLAGS[binary] ?? [];
  let index = 0;
  while (index < args.length) {
    const token = args[index]!;
    const flag = flagName(token);
    if (!globals.includes(flag)) break;
    index += !token.includes("=") && valued.includes(flag) ? 2 : 1;
  }
  return args.slice(index);
}

export type DeniedCheck =
  | { denied: false }
  | { denied: true; command: string; reason: string; flag?: string };

export function checkDeniedCommand(binary: string, args: readonly string[]): DeniedCheck {
  if (!isAllowedBinary(binary)) {
    return { denied: true, command: binary, reason: `${binary} is not an allowed CLI binary` };
  }
  if (binary === "open") {
    const allowed = args.length === 2 && args[0] === "-b" && args[1] === "com.apple.Passwords";
    return allowed ? { denied: false } : { denied: true, command: `open ${args.join(" ")}`.trim(), reason: "open is restricted to launching Apple Passwords" };
  }
  const rules = DENIED_COMMANDS[binary];
  if (!rules) return { denied: false };
  const rest = afterGlobals(binary, args);
  const first = rest[0];
  if (first !== undefined && first.startsWith("-")) {
    return { denied: true, command: `${binary} ${flagName(first)}`, reason: UNKNOWN_LEADING_OPTION };
  }
  const words = rest.filter((token) => !token.startsWith("-"));
  for (const rule of rules) {
    const matchesDirect = rule.argv.every((word, idx) => rest[idx] === word);
    const matchesWords = rule.argv.every((word, idx) => words[idx] === word);
    if (!matchesDirect && !matchesWords) continue;
    if (!rule.withFlags?.length) {
      return { denied: true, command: `${binary} ${rule.argv.join(" ")}`, reason: `it ${rule.reason}` };
    }
    const flag = rule.withFlags.find((candidate) => rest.some((token) => spellsFlag(token, candidate)));
    if (flag) {
      return { denied: true, command: `${binary} ${rule.argv.join(" ")} with ${flag}`, reason: `it ${rule.reason}`, flag };
    }
  }
  return { denied: false };
}

function candidatePaths(binary: AllowedBinary, homeDir?: string): string[] {
  const dirs: string[] = binary === "open" ? ["/usr/bin", ...VETTED_DIRS] : [...VETTED_DIRS];
  const resolved: string[] = [];
  const home = homeDir ? homeDir.replace(/\/+$/, "") : "";
  for (const dir of dirs) {
    if (dir.startsWith("~/")) {
      if (home) {
        const expanded = `${home}/${dir.slice(2)}/${binary}`;
        if (!resolved.includes(expanded)) resolved.push(expanded);
      }
      const tilde = `${dir}/${binary}`;
      if (!resolved.includes(tilde)) resolved.push(tilde);
    } else {
      const full = `${dir}/${binary}`;
      if (!resolved.includes(full)) resolved.push(full);
    }
  }
  return resolved;
}

export async function resolveBinary(binary: string, fs: Pick<FsLike, "exists">, homeDir?: string): Promise<string | null> {
  if (!isAllowedBinary(binary)) return null;
  for (const candidate of candidatePaths(binary, homeDir)) {
    if (await fs.exists(candidate)) return candidate;
  }
  return null;
}

function clipCodePoints(text: string, maxLen: number): string {
  if (text.length <= maxLen) return text;
  const chars = Array.from(text);
  return chars.length <= maxLen ? text : chars.slice(0, maxLen).join("");
}

export function sanitizeText(value: unknown, maxLen: number): string {
  if (typeof value !== "string") return "";
  const cleaned = value.replace(CONTROL_AND_BIDI, "").trim();
  return clipCodePoints(cleaned, maxLen);
}

export function sanitizeMultiline(value: unknown, maxLen: number): string {
  if (typeof value !== "string") return "";
  const normalized = value.replace(/\r\n?/g, "\n").replace(MULTILINE_CONTROL_AND_BIDI, "");
  return clipCodePoints(normalized, maxLen);
}

export function sanitizeSecret(value: unknown, maxLen: number): string {
  if (typeof value !== "string") return "";
  if (value.length > maxLen) return "";
  if (HAS_CONTROL_AND_BIDI.test(value)) return "";
  return value;
}

export function sanitizeUrls(rawUrls: readonly unknown[], maxCount: number = CREDENTIAL_LIMITS.urlsPerItem): string[] {
  const urls: string[] = [];
  for (const raw of rawUrls) {
    if (typeof raw !== "string") continue;
    const trimmed = raw.trim();
    if (!trimmed || trimmed.length > CREDENTIAL_LIMITS.url || URL_FORBIDDEN.test(trimmed)) continue;
    if (urls.includes(trimmed)) continue;
    urls.push(trimmed);
    if (urls.length >= maxCount) break;
  }
  return urls;
}

export class ProviderLane {
  private queues = new Map<string, Promise<void>>();

  enqueue<T>(key: string, work: () => Promise<T>): Promise<T> {
    const prior = this.queues.get(key) ?? Promise.resolve();
    const run = prior.then(work, work);
    const settled = run.then(
      () => undefined,
      () => undefined,
    );
    this.queues.set(key, settled);
    void settled.then(() => {
      if (this.queues.get(key) === settled) this.queues.delete(key);
    });
    return run;
  }
}

export async function runGuarded(
  deps: Pick<ProviderDeps, "exec" | "fs" | "homeDir">,
  binary: AllowedBinary,
  args: string[],
  options: ExecOptions = {},
): Promise<ExecResult> {
  const denied = checkDeniedCommand(binary, args);
  if (denied.denied) {
    throw new ProviderError("denied", `Refused ${denied.command}: ${denied.reason}`);
  }
  const path = await resolveBinary(binary, deps.fs, deps.homeDir);
  if (!path) {
    throw new ProviderError("notInstalled", `${binary} CLI was not found in vetted install directories`);
  }
  return deps.exec(path, args, {
    timeoutMs: options.timeoutMs ?? CREDENTIAL_LIMITS.defaultTimeoutMs,
    maxBytes: options.maxBytes ?? CREDENTIAL_LIMITS.defaultOutputBytes,
    ...(options.env ? { env: options.env } : {}),
    ...(options.stdin !== undefined ? { stdin: options.stdin } : {}),
  });
}

export function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

export function asRecords(value: unknown): Record<string, unknown>[] {
  if (!Array.isArray(value)) return [];
  const out: Record<string, unknown>[] = [];
  for (const item of value) {
    const rec = asRecord(item);
    if (rec) out.push(rec);
  }
  return out;
}

export function asString(value: unknown): string | undefined {
  return typeof value === "string" && value.length > 0 ? value : undefined;
}

export function parseTimestampMs(value: unknown): number | undefined {
  if (typeof value === "number" && Number.isFinite(value) && value > 0) {
    return value < 1e12 ? Math.trunc(value * 1000) : Math.trunc(value);
  }
  if (typeof value === "string" && value.trim()) {
    const parsed = Date.parse(value);
    if (Number.isFinite(parsed) && parsed > 0) return parsed;
  }
  return undefined;
}

export function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

export function firstLine(text: string): string {
  for (const line of text.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed) return trimmed;
  }
  return "";
}

export function lastLine(text: string): string {
  const lines = text.split(/\r?\n/);
  for (let index = lines.length - 1; index >= 0; index--) {
    const trimmed = lines[index]!.trim();
    if (trimmed) return trimmed;
  }
  return "";
}

export function mentionsAny(text: string, hints: readonly string[]): boolean {
  const lower = text.toLowerCase();
  return hints.some((hint) => lower.includes(hint));
}
