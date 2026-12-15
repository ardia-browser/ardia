import { parseOrigin } from "../matching.ts";
import { parseTotp } from "../totp.ts";
import {
  CREDENTIAL_LIMITS,
  asRecord,
  asRecords,
  asString,
  firstLine,
  mentionsAny,
  parseJson,
  parseTimestampMs,
  runGuarded,
  sanitizeMultiline,
  sanitizeSecret,
  sanitizeText,
  sanitizeUrls,
} from "./runner.ts";
import { ProviderError } from "./types.ts";
import type { ExternalLogin, ProviderDeps, ProviderErrorCode } from "./types.ts";

export const PROTON_STATIC_ENV: Readonly<Record<string, string>> = {
  PROTON_PASS_NO_UPDATE_CHECK: "1",
  PROTON_PASS_DISABLE_TELEMETRY: "1",
};

export const APPROVAL_HOSTS = ["proton.me"] as const;

const IDENTIFIER_PATTERN = /^[A-Za-z0-9_=+-]{1,200}$/;
const URL_IN_TEXT = /https:\/\/[^\s"'<>]+/g;

const SESSION_LOCK_HINTS = ["session is locked", "sessionlocked"];
const SIGNED_OUT_HINTS = ["requires an authenticated client", "session has been invalidated", "log in again", "not logged in", "no session"];
const EXTRA_PASSWORD_HINTS = ["extra password"];
const REJECTED_HINTS = ["invalid", "unauthorized", "expired"];
const NOT_FOUND_HINTS = ["error retrieving item", "no totp fields", "is not a totp field", "invalid item reference", "item not found", "field does not exist"];
const NO_SHOW_SECRETS_HINTS = [
  "unknown option",
  "unknown command",
  "unrecognized option",
  "unexpected argument",
  "please update",
  "show-secrets",
  "show secrets",
];

type ProtonDeps = Pick<ProviderDeps, "exec" | "fs" | "now" | "openUrl" | "homeDir">;

export type ProtonVault = {
  shareId: string;
  name: string;
  record: Record<string, unknown>;
};

export type ProtonInfo = {
  connected: boolean;
  account: string;
  problem: ProviderErrorCode | null;
};

export function isProtonIdentifier(value: string): boolean {
  return IDENTIFIER_PATTERN.test(value) && !value.startsWith("-");
}

export function classifyProtonError(stderr: string, stdout = ""): ProviderErrorCode {
  const combined = `${stderr}\n${stdout}`;
  if (mentionsAny(combined, SESSION_LOCK_HINTS)) return "sessionLock";
  if (mentionsAny(combined, SIGNED_OUT_HINTS)) return "signedOut";
  if (mentionsAny(combined, EXTRA_PASSWORD_HINTS)) return "extraPassword";
  if (mentionsAny(combined, NOT_FOUND_HINTS)) return "notFound";
  if (mentionsAny(combined, REJECTED_HINTS)) return "rejected";
  return "failed";
}

function failProton(stderr: string, stdout = ""): never {
  const code = classifyProtonError(stderr, stdout);
  const detail = firstLine(stderr) || firstLine(stdout);
  throw new ProviderError(code, detail || `Proton Pass CLI failed (${code})`, detail || undefined);
}

async function runProton(
  deps: ProtonDeps,
  args: string[],
  options: { env?: Record<string, string>; stdin?: string; timeoutMs?: number; maxBytes?: number } = {},
) {
  return runGuarded(deps, "pass-cli", args, {
    env: { ...PROTON_STATIC_ENV, ...(options.env ?? {}) },
    stdin: options.stdin,
    timeoutMs: options.timeoutMs ?? 90_000,
    maxBytes: options.maxBytes,
  });
}

export function extractApprovalUrl(text: string): string | null {
  for (const match of text.match(URL_IN_TEXT) ?? []) {
    const candidate = match.replace(/[.,;:!?)\]}]+$/, "");
    const parsed = parseOrigin(candidate);
    if (!parsed || parsed.scheme !== "https") continue;
    const host = parsed.host;
    if (APPROVAL_HOSTS.some((allowed) => host === allowed || host.endsWith(`.${allowed}`))) {
      return candidate;
    }
  }
  return null;
}

export async function info(deps: ProtonDeps): Promise<ProtonInfo> {
  const result = await runProton(deps, ["info", "--output=json"], { timeoutMs: 30_000 });
  if (result.code === 0) {
    const fields = asRecord(parseJson(result.stdout));
    if (!fields) throw new ProviderError("unreadable", "Proton Pass returned unreadable info JSON");
    const account =
      asString(fields.email) ??
      asString(fields.username) ??
      asString(fields.personal_access_token_name) ??
      "";
    return { connected: true, account, problem: null };
  }
  const problem = classifyProtonError(result.stderr, result.stdout);
  if (problem === "signedOut" || problem === "sessionLock") {
    return { connected: false, account: "", problem };
  }
  failProton(result.stderr, result.stdout);
}

export async function loginToken(deps: ProtonDeps, token: string, extraPassword?: string): Promise<void> {
  if (!token.trim()) throw new ProviderError("rejected", "Proton Pass personal access token is required");
  const env: Record<string, string> = {
    PROTON_PASS_PERSONAL_ACCESS_TOKEN: token.trim(),
  };
  if (extraPassword) env.PROTON_PASS_EXTRA_PASSWORD = extraPassword;
  const result = await runProton(deps, ["login"], { env, timeoutMs: 90_000 });
  if (result.code !== 0) failProton(result.stderr, result.stdout);
}

export async function loginBrowser(deps: ProtonDeps, extraPassword?: string): Promise<{ approvalUrl: string | null }> {
  const env: Record<string, string> = {};
  if (extraPassword) env.PROTON_PASS_EXTRA_PASSWORD = extraPassword;
  const result = await runProton(deps, ["login"], { env, timeoutMs: 660_000 });
  const approvalUrl = extractApprovalUrl(`${result.stdout}\n${result.stderr}`);
  if (approvalUrl && deps.openUrl) {
    await deps.openUrl(approvalUrl);
  }
  if (result.code !== 0) failProton(result.stderr, result.stdout);
  return { approvalUrl };
}

export async function logout(deps: ProtonDeps): Promise<void> {
  await runProton(deps, ["logout"], { timeoutMs: 30_000 });
}

export async function listVaults(deps: ProtonDeps): Promise<ProtonVault[]> {
  const result = await runProton(deps, ["vault", "list", "--output=json"], { timeoutMs: 90_000 });
  if (result.code !== 0) failProton(result.stderr, result.stdout);
  const parsed = parseJson(result.stdout);
  const root = asRecord(parsed);
  const rawList = root ? root.vaults : parsed;
  if (!Array.isArray(rawList)) throw new ProviderError("unreadable", "Proton Pass returned unreadable vault list");
  const seen = new Set<string>();
  const vaults: ProtonVault[] = [];
  for (const record of asRecords(rawList)) {
    const shareId = asString(record.share_id);
    if (!shareId || !isProtonIdentifier(shareId) || seen.has(shareId)) continue;
    seen.add(shareId);
    vaults.push({
      shareId,
      name: sanitizeText(record.name, CREDENTIAL_LIMITS.vaultName),
      record,
    });
  }
  return vaults;
}

function loginSection(entry: Record<string, unknown>): Record<string, unknown> | null {
  const content = asRecord(entry.content);
  const inner = asRecord(content?.content);
  return asRecord(inner?.Login);
}

function totpFromEntry(entry: Record<string, unknown>): string | undefined {
  const login = loginSection(entry);
  const direct = asString(login?.totp_uri)?.trim();
  if (direct) {
    try {
      parseTotp(direct);
      return direct;
    } catch {}
  }
  const content = asRecord(entry.content);
  for (const field of asRecords(content?.extra_fields)) {
    const totp = asString(asRecord(field.content)?.Totp)?.trim();
    if (!totp) continue;
    try {
      parseTotp(totp);
      return totp;
    } catch {}
  }
  return undefined;
}

function parseProtonEntry(entry: Record<string, unknown>, shareId: string, vaultName: string, now: number): { login: ExternalLogin; hasPassword: boolean } | null {
  const id = asString(entry.id);
  const content = asRecord(entry.content);
  const login = loginSection(entry);
  if (!id || !isProtonIdentifier(id) || !content || !login) return null;
  const state = asString(entry.state);
  if (state && state !== "Active") return null;
  const username = sanitizeText(asString(login.username) ?? asString(login.email) ?? "", CREDENTIAL_LIMITS.username);
  const rawPassword = typeof login.password === "string" ? login.password : "";
  const password = sanitizeSecret(rawPassword, CREDENTIAL_LIMITS.password);
  const rawUrls: string[] = [];
  if (Array.isArray(login.urls)) {
    for (const candidate of login.urls) {
      if (typeof candidate === "string") rawUrls.push(candidate);
    }
  }
  for (const autofill of asRecords(login.autofill_urls)) {
    if (asString(autofill.mode) === "Never") continue;
    const url = asString(autofill.url);
    if (url) rawUrls.push(url);
  }
  const urls = sanitizeUrls(rawUrls, CREDENTIAL_LIMITS.urlsPerItem);
  const totp = totpFromEntry(entry);
  const notes = sanitizeMultiline(content.note, CREDENTIAL_LIMITS.notes);
  const remoteUpdatedAt = asString(entry.modify_time) ?? (typeof entry.modify_time === "number" ? String(entry.modify_time) : undefined);
  const updatedAt = parseTimestampMs(entry.modify_time) ?? now;
  const externalLogin: ExternalLogin = {
    externalId: `${shareId}/${id}`,
    title: sanitizeText(content.title, CREDENTIAL_LIMITS.title),
    username,
    password,
    urls,
    ...(notes ? { notes } : {}),
    ...(totp ? { totp } : {}),
    ...(vaultName ? { vaultName } : {}),
    updatedAt,
    ...(remoteUpdatedAt ? { remoteUpdatedAt } : {}),
  };
  return { login: externalLogin, hasPassword: rawPassword.length > 0 };
}

async function viewItem(deps: ProtonDeps, shareId: string, itemId: string): Promise<Record<string, unknown> | null> {
  const result = await runProton(
    deps,
    ["item", "view", "--share-id", shareId, "--item-id", itemId, "--output=json"],
    { timeoutMs: 60_000 },
  );
  if (result.code !== 0) failProton(result.stderr, result.stdout);
  const parsed = asRecord(parseJson(result.stdout));
  if (!parsed) throw new ProviderError("unreadable", "Proton Pass item view returned unreadable JSON");
  return asRecord(parsed.item) ?? parsed;
}

export async function listLogins(deps: ProtonDeps): Promise<ExternalLogin[]> {
  const vaults = await listVaults(deps);
  const logins: ExternalLogin[] = [];
  const seen = new Set<string>();
  const now = deps.now();
  for (const vault of vaults) {
    const baseArgs = [
      "item",
      "list",
      "--share-id",
      vault.shareId,
      "--filter-type=login",
      "--filter-state=active",
      "--output=json",
    ];
    let usedFallback = false;
    let result = await runProton(deps, [...baseArgs, "--show-secrets"], {
      timeoutMs: 90_000,
      maxBytes: CREDENTIAL_LIMITS.maxOutputBytes,
    });
    if (result.code !== 0 && mentionsAny(`${result.stderr}\n${result.stdout}`, NO_SHOW_SECRETS_HINTS)) {
      usedFallback = true;
      result = await runProton(deps, baseArgs, {
        timeoutMs: 90_000,
        maxBytes: CREDENTIAL_LIMITS.maxOutputBytes,
      });
    }
    if (result.code !== 0) failProton(result.stderr, result.stdout);
    const parsed = parseJson(result.stdout);
    const root = asRecord(parsed);
    const rawItems = root ? root.items : parsed;
    if (!Array.isArray(rawItems)) throw new ProviderError("unreadable", "Proton Pass returned unreadable item list");
    for (const entry of asRecords(rawItems)) {
      const parsedEntry = parseProtonEntry(entry, vault.shareId, vault.name, now);
      if (!parsedEntry || seen.has(parsedEntry.login.externalId)) continue;
      let finalLogin = parsedEntry.login;
      if (usedFallback && !parsedEntry.hasPassword) {
        const rawItemId = asString(entry.id);
        if (rawItemId && isProtonIdentifier(rawItemId)) {
          const fullRecord = await viewItem(deps, vault.shareId, rawItemId);
          if (fullRecord) {
            const fullParsed = parseProtonEntry(fullRecord, vault.shareId, vault.name, now);
            if (fullParsed) finalLogin = fullParsed.login;
          }
        }
      }
      seen.add(finalLogin.externalId);
      logins.push(finalLogin);
    }
  }
  return logins;
}

function chooseVaultForCreate(vaults: readonly ProtonVault[]): ProtonVault {
  const personal = vaults.find((vault) => vault.name.toLowerCase() === "personal");
  if (personal) return personal;
  const owned = vaults.filter(({ record }) => record.owner === true || record.is_owner === true || record.shared === false);
  if (owned.length === 1) return owned[0]!;
  if (vaults.length === 1) return vaults[0]!;
  throw new ProviderError(vaults.length ? "unknownVault" : "noVault", vaults.length ? "Could not determine a personal Proton Pass vault" : "No Proton Pass vaults found");
}

function createdIdFromOutput(stdout: string): string | null {
  const start = stdout.indexOf("{");
  const end = stdout.lastIndexOf("}");
  if (start >= 0 && end >= start) {
    const parsed = asRecord(parseJson(stdout.slice(start, end + 1)));
    const nested = asRecord(parsed?.item);
    for (const key of ["item_id", "id"]) {
      const value = asString(parsed?.[key]) ?? asString(nested?.[key]);
      if (value && isProtonIdentifier(value)) return value;
    }
  }
  const lines = stdout.split(/\r?\n/).filter((line) => line.trim());
  const last = lines[lines.length - 1]?.trim() ?? "";
  const word = last.split(/[ :]/).pop() ?? "";
  return isProtonIdentifier(word) && word.length >= 8 && /[0-9_=+-]/.test(word) ? word : null;
}

export async function createLogin(
  deps: ProtonDeps,
  login: Pick<ExternalLogin, "title" | "username" | "password" | "urls" | "notes" | "totp">,
  shareId?: string,
): Promise<ExternalLogin> {
  const vaults = await listVaults(deps);
  const chosen = shareId ? vaults.find((vault) => vault.shareId === shareId) : chooseVaultForCreate(vaults);
  if (!chosen) throw new ProviderError("unknownVault", "Target Proton Pass vault was not found");
  const isEmail = login.username.includes("@") && !/\s/.test(login.username);
  const template: Record<string, unknown> = {
    title: login.title,
    password: login.password,
    urls: login.urls,
    extra_fields: [],
    [isEmail ? "email" : "username"]: login.username,
    ...(login.notes ? { note: login.notes } : {}),
    ...(login.totp ? { totp_uri: login.totp } : {}),
  };
  const result = await runProton(
    deps,
    ["item", "create", "login", "--share-id", chosen.shareId, "--from-template=-"],
    { stdin: JSON.stringify(template), timeoutMs: 60_000 },
  );
  if (result.code !== 0) failProton(result.stderr, result.stdout);
  const id = createdIdFromOutput(result.stdout);
  if (!id) throw new ProviderError("savedNotReturned", "Proton Pass did not return the created item ID");
  return {
    externalId: `${chosen.shareId}/${id}`,
    title: login.title,
    username: login.username,
    password: login.password,
    urls: login.urls,
    ...(login.notes ? { notes: login.notes } : {}),
    ...(login.totp ? { totp: login.totp } : {}),
    ...(chosen.name ? { vaultName: chosen.name } : {}),
    updatedAt: deps.now(),
  };
}
