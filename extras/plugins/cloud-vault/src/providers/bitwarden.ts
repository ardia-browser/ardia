import { toBase64, utf8 } from "../bytes.ts";
import { isLoopback, parseOrigin } from "../matching.ts";
import { parseTotp } from "../totp.ts";
import {
  CREDENTIAL_LIMITS,
  asRecord,
  asRecords,
  asString,
  firstLine,
  lastLine,
  mentionsAny,
  parseJson,
  parseTimestampMs,
  runGuarded,
  sanitizeMultiline,
  sanitizeSecret,
  sanitizeText,
} from "./runner.ts";
import { ProviderError } from "./types.ts";
import type { ExternalLogin, ExternalMatchMode, ProviderDeps, ProviderErrorCode } from "./types.ts";

export const BW_STATIC_ENV: Readonly<Record<string, string>> = {
  BW_NOINTERACTION: "true",
};

export const BW_SESSION_SECRET_KEY = "provider.bitwarden.session";
export const BW_SYNC_INTERVAL_MS = 300_000;

const LOGIN_TYPE = 1;
const GUID_PATTERN = /^[0-9a-fA-F-]{36}$/;
const CODE_PATTERN = /^[A-Za-z0-9]{1,64}$/;
const TWO_STEP_METHODS = new Set(["0", "1", "3"]);
const US_SERVER = /^(https?:\/\/)?(vault\.)?bitwarden\.com\/?$/i;
const EU_SERVER = /^(https?:\/\/)?(vault\.)?bitwarden\.eu\/?$/i;

const LOCKED_HINTS = ["vault is locked", "session key is invalid", "invalid session"];
const SIGNED_OUT_HINTS = ["you are not logged in", "not logged in"];
const WRONG_CREDENTIALS_HINTS = ["username or password is incorrect", "invalid_grant"];
const WRONG_PASSWORD_HINTS = ["invalid master password", "master password is required"];
const NO_PROVIDER_HINTS = ["no provider selected"];
const CODE_REQUIRED_HINTS = ["code is required"];
const WRONG_CODE_HINTS = ["two-step", "invalid code", "token"];
const REJECTED_HINTS = ["incorrect", "invalid_client", "invalid api key"];
const SIGN_OUT_FIRST_HINTS = ["logout required"];
const PREMIUM_HINTS = ["premium"];
const NOT_FOUND_HINTS = ["not found", "no password available", "no totp available", "no username available", "not a login", "more than one result"];

type BwDeps = Pick<ProviderDeps, "exec" | "fs" | "secrets" | "now" | "homeDir">;

export type BwStatus = {
  state: "unlocked" | "locked" | "signedOut";
  server: string;
  account: string;
  lastSync?: string;
};

export type BwLoginInput =
  | {
      method: "password";
      email: string;
      masterPassword: string;
      twoStepMethod?: "0" | "1" | "3";
      code?: string;
      server?: string;
    }
  | {
      method: "apiKey";
      clientId: string;
      clientSecret: string;
      masterPassword: string;
      server?: string;
    };

export type BwEditPatch = {
  title?: string;
  username?: string;
  password?: string;
  urls?: string[];
  notes?: string;
  totp?: string | null;
};

export function isBwGuid(id: string): boolean {
  return GUID_PATTERN.test(id);
}

export function classifyBwError(stderr: string, stdout = "", context: "default" | "login" | "apiKey" | "unlock" = "default"): ProviderErrorCode {
  const combined = `${stderr}\n${stdout}`;
  if (mentionsAny(combined, SIGN_OUT_FIRST_HINTS)) return "signOutFirst";
  if (mentionsAny(combined, PREMIUM_HINTS)) return "premiumNeeded";
  if (context === "apiKey") {
    if (mentionsAny(combined, ["organization"])) return "organizationKey";
    if (mentionsAny(combined, REJECTED_HINTS)) return "rejected";
  }
  if (context === "login") {
    if (mentionsAny(combined, NO_PROVIDER_HINTS)) return "noProvider";
    if (mentionsAny(combined, CODE_REQUIRED_HINTS)) return "codeRequired";
    if (mentionsAny(combined, WRONG_CREDENTIALS_HINTS)) return "wrongCredentials";
    if (mentionsAny(combined, WRONG_PASSWORD_HINTS)) return "wrongCredentials";
    if (mentionsAny(combined, WRONG_CODE_HINTS)) return "wrongCode";
  }
  if (context === "unlock") {
    if (mentionsAny(combined, SIGNED_OUT_HINTS)) return "signedOut";
    if (mentionsAny(combined, WRONG_PASSWORD_HINTS)) return "wrongPassword";
  }
  if (mentionsAny(combined, LOCKED_HINTS)) return "locked";
  if (mentionsAny(combined, SIGNED_OUT_HINTS)) return "signedOut";
  if (mentionsAny(combined, NOT_FOUND_HINTS)) return "notFound";
  return "failed";
}

function failBw(stderr: string, stdout = "", context: "default" | "login" | "apiKey" | "unlock" = "default"): never {
  const code = classifyBwError(stderr, stdout, context);
  const detail = firstLine(stderr) || firstLine(stdout);
  throw new ProviderError(code, detail || `Bitwarden CLI failed (${code})`, detail || undefined);
}

async function runBw(
  deps: BwDeps,
  args: string[],
  options: { env?: Record<string, string>; stdin?: string; timeoutMs?: number; maxBytes?: number; session?: string | null } = {},
) {
  const env: Record<string, string> = { ...BW_STATIC_ENV, ...(options.env ?? {}) };
  if (options.session) env.BW_SESSION = options.session;
  return runGuarded(deps, "bw", args, {
    env,
    stdin: options.stdin,
    timeoutMs: options.timeoutMs ?? 60_000,
    maxBytes: options.maxBytes,
  });
}

async function requireSession(deps: BwDeps): Promise<string> {
  const session = await deps.secrets.get(BW_SESSION_SECRET_KEY);
  if (!session) throw new ProviderError("locked", "Bitwarden vault is locked; unlock with your master password");
  return session;
}

export function normalizeBitwardenServer(input: string): string | null {
  const trimmed = input.trim().replace(/\/+$/, "");
  if (!trimmed || US_SERVER.test(trimmed)) return "bitwarden.com";
  if (EU_SERVER.test(trimmed)) return "https://vault.bitwarden.eu";
  if (/\s/.test(trimmed) || /^[a-z][a-z0-9+.-]*:\/\/[^/?#]*@/i.test(trimmed)) return null;
  const parsed = parseOrigin(trimmed);
  if (!parsed) return null;
  if (parsed.scheme === "https") return trimmed;
  if (parsed.scheme === "http" && isLoopback(parsed.host)) return trimmed;
  return null;
}

export async function status(deps: BwDeps): Promise<BwStatus> {
  const session = await deps.secrets.get(BW_SESSION_SECRET_KEY);
  const result = await runBw(deps, ["status", "--nointeraction"], { session, timeoutMs: 20_000 });
  if (result.code !== 0) failBw(result.stderr, result.stdout);
  const fields = asRecord(parseJson(result.stdout));
  if (!fields) throw new ProviderError("unreadable", "Bitwarden returned unreadable status JSON");
  const rawStatus = asString(fields.status) ?? "";
  const server = asString(fields.serverUrl) ?? "https://vault.bitwarden.com";
  const account = asString(fields.userEmail) ?? "";
  const lastSync = asString(fields.lastSync);
  if (rawStatus === "unlocked") {
    return { state: session ? "unlocked" : "locked", server, account, ...(lastSync ? { lastSync } : {}) };
  }
  if (rawStatus === "locked") {
    return { state: "locked", server, account, ...(lastSync ? { lastSync } : {}) };
  }
  return { state: "signedOut", server, account: "", ...(lastSync ? { lastSync } : {}) };
}

export async function configureServer(deps: BwDeps, server: string): Promise<string> {
  const target = normalizeBitwardenServer(server);
  if (!target) throw new ProviderError("badServer", "Bitwarden server must be bitwarden.com, bitwarden.eu, https://, or localhost");
  const current = await status(deps);
  if (current.state !== "signedOut") {
    throw new ProviderError("signOutFirst", "Sign out of Bitwarden before changing the server");
  }
  const result = await runBw(deps, ["config", "server", target, "--nointeraction"], { timeoutMs: 30_000 });
  if (result.code !== 0) failBw(result.stderr, result.stdout);
  return target;
}

export async function unlock(deps: BwDeps, masterPassword: string): Promise<string> {
  if (!masterPassword) throw new ProviderError("wrongPassword", "Master password is required to unlock Bitwarden");
  const result = await runBw(deps, ["unlock", "--passwordenv", "ARDIA_BW_PASSWORD", "--raw", "--nointeraction"], {
    env: { ARDIA_BW_PASSWORD: masterPassword },
    timeoutMs: 60_000,
  });
  if (result.code !== 0) failBw(result.stderr, result.stdout, "unlock");
  const session = lastLine(result.stdout);
  if (!session) throw new ProviderError("unreadable", "Bitwarden unlock did not return a session key");
  await deps.secrets.set(BW_SESSION_SECRET_KEY, session);
  return session;
}

function validEmail(email: string): boolean {
  return email.includes("@") && !email.startsWith("-") && !/\s/.test(email) && email.length <= 320;
}

export async function login(deps: BwDeps, input: BwLoginInput): Promise<string> {
  if (input.server) await configureServer(deps, input.server);
  if (input.method === "apiKey") {
    if (!input.clientId || !input.clientSecret) {
      throw new ProviderError("rejected", "Bitwarden client ID and client secret are required");
    }
    const result = await runBw(deps, ["login", "--apikey", "--nointeraction"], {
      env: { BW_CLIENTID: input.clientId, BW_CLIENTSECRET: input.clientSecret },
      timeoutMs: 60_000,
    });
    if (result.code !== 0 && !mentionsAny(`${result.stderr}\n${result.stdout}`, ["already logged in"])) {
      failBw(result.stderr, result.stdout, "apiKey");
    }
    return unlock(deps, input.masterPassword);
  }
  const email = input.email.trim();
  if (!validEmail(email)) throw new ProviderError("wrongCredentials", "Enter a valid Bitwarden email address");
  if (!input.masterPassword) throw new ProviderError("wrongCredentials", "Master password is required");
  if (input.twoStepMethod !== undefined && !TWO_STEP_METHODS.has(input.twoStepMethod)) {
    throw new ProviderError("noProvider", "Unsupported Bitwarden two-step method");
  }
  const code = input.code?.replace(/\s/g, "");
  if (code !== undefined && !CODE_PATTERN.test(code)) {
    throw new ProviderError("wrongCode", "Enter a valid Bitwarden verification code");
  }
  const args = ["login", email, "--passwordenv", "ARDIA_BW_PASSWORD", "--raw", "--nointeraction"];
  if (input.twoStepMethod !== undefined) args.push("--method", input.twoStepMethod);
  if (code !== undefined) args.push("--code", code);
  const result = await runBw(deps, args, {
    env: { ARDIA_BW_PASSWORD: input.masterPassword },
    timeoutMs: 60_000,
  });
  if (result.code !== 0) {
    if (mentionsAny(`${result.stderr}\n${result.stdout}`, ["already logged in"])) {
      return unlock(deps, input.masterPassword);
    }
    if (code !== undefined && mentionsAny(`${result.stderr}\n${result.stdout}`, CODE_REQUIRED_HINTS)) {
      throw new ProviderError("needsApiKey", "This Bitwarden account requires API key sign-in");
    }
    failBw(result.stderr, result.stdout, "login");
  }
  const session = lastLine(result.stdout);
  if (!session) throw new ProviderError("unreadable", "Bitwarden login did not return a session key");
  await deps.secrets.set(BW_SESSION_SECRET_KEY, session);
  return session;
}

export async function lock(deps: BwDeps): Promise<void> {
  const session = await deps.secrets.get(BW_SESSION_SECRET_KEY);
  try {
    await runBw(deps, ["lock", "--nointeraction"], { session, timeoutMs: 20_000 });
  } finally {
    await deps.secrets.remove(BW_SESSION_SECRET_KEY);
  }
}

export async function logout(deps: BwDeps): Promise<void> {
  const session = await deps.secrets.get(BW_SESSION_SECRET_KEY);
  try {
    await runBw(deps, ["logout", "--nointeraction"], { session, timeoutMs: 20_000 });
  } finally {
    await deps.secrets.remove(BW_SESSION_SECRET_KEY);
  }
}

export async function sync(deps: BwDeps, lastBwSyncAt: number | null, force = false): Promise<{ synced: boolean; syncedAt: number | null }> {
  const now = deps.now();
  if (!force && lastBwSyncAt !== null && now - lastBwSyncAt < BW_SYNC_INTERVAL_MS) {
    return { synced: false, syncedAt: lastBwSyncAt };
  }
  const session = await requireSession(deps);
  const result = await runBw(deps, ["sync", "--nointeraction"], { session, timeoutMs: 30_000 });
  if (result.code !== 0) {
    const code = classifyBwError(result.stderr, result.stdout);
    if (code === "locked" || code === "signedOut") failBw(result.stderr, result.stdout);
    return { synced: false, syncedAt: lastBwSyncAt };
  }
  return { synced: true, syncedAt: now };
}

export function mapBitwardenUriMatch(match: unknown): ExternalMatchMode | null {
  if (match === 4 || match === 5) return null;
  if (match === 2 || match === 3) return "exact";
  if (match === 0) return "site";
  if (match === 1 || match === undefined || match === null) return "host";
  return "host";
}

function validTotp(raw: string): string | undefined {
  const cleaned = sanitizeSecret(raw.trim(), CREDENTIAL_LIMITS.password);
  if (!cleaned) return undefined;
  try {
    parseTotp(cleaned);
    return cleaned;
  } catch {
    return undefined;
  }
}

export function parseBitwardenLogin(entry: Record<string, unknown>, now: number): ExternalLogin | null {
  if (entry.type !== LOGIN_TYPE) return null;
  const id = asString(entry.id);
  const login = asRecord(entry.login);
  if (!id || !isBwGuid(id) || !login) return null;
  if (entry.reprompt === 1 || asString(entry.deletedDate) || asString(entry.archivedDate)) return null;
  const urls: string[] = [];
  let primaryMatch: ExternalMatchMode | undefined;
  for (const uriEntry of asRecords(login.uris)) {
    const rawUri = asString(uriEntry.uri)?.trim();
    const mapped = mapBitwardenUriMatch(uriEntry.match);
    if (!rawUri || mapped === null) continue;
    if (rawUri.length > CREDENTIAL_LIMITS.url || /[\s\u0000-\u001f\u007f-\u009f]/.test(rawUri)) continue;
    if (!urls.includes(rawUri)) {
      urls.push(rawUri);
      if (primaryMatch === undefined) primaryMatch = mapped;
    }
    if (urls.length >= CREDENTIAL_LIMITS.urlsPerItem) break;
  }
  const passwordRaw = typeof login.password === "string" ? login.password : "";
  const password = sanitizeSecret(passwordRaw, CREDENTIAL_LIMITS.password);
  const notes = sanitizeMultiline(entry.notes, CREDENTIAL_LIMITS.notes);
  const totpRaw = asString(login.totp);
  const totp = totpRaw ? validTotp(totpRaw) : undefined;
  const remoteUpdatedAt = asString(entry.revisionDate);
  const updatedAt = parseTimestampMs(remoteUpdatedAt) ?? now;
  const vaultName = asString(entry.organizationId) ? "Organization" : undefined;
  return {
    externalId: id,
    title: sanitizeText(entry.name, CREDENTIAL_LIMITS.title),
    username: sanitizeText(login.username, CREDENTIAL_LIMITS.username),
    password,
    urls,
    ...(notes ? { notes } : {}),
    ...(totp ? { totp } : {}),
    ...(primaryMatch ? { match: primaryMatch } : {}),
    ...(vaultName ? { vaultName } : {}),
    updatedAt,
    ...(remoteUpdatedAt ? { remoteUpdatedAt } : {}),
  };
}

export async function listLogins(
  deps: BwDeps,
  options: { lastBwSyncAt?: number | null; forceSync?: boolean } = {},
): Promise<{ items: ExternalLogin[]; syncedAt: number | null }> {
  const session = await requireSession(deps);
  const syncResult = await sync(deps, options.lastBwSyncAt ?? null, options.forceSync ?? false);
  const result = await runBw(deps, ["list", "items", "--nointeraction"], {
    session,
    timeoutMs: 90_000,
    maxBytes: CREDENTIAL_LIMITS.maxOutputBytes,
  });
  if (result.code !== 0) failBw(result.stderr, result.stdout);
  const parsed = parseJson(result.stdout);
  if (!Array.isArray(parsed)) throw new ProviderError("unreadable", "Bitwarden returned unreadable items JSON");
  const now = deps.now();
  const items: ExternalLogin[] = [];
  const seen = new Set<string>();
  for (const record of asRecords(parsed)) {
    const login = parseBitwardenLogin(record, now);
    if (!login || seen.has(login.externalId)) continue;
    seen.add(login.externalId);
    items.push(login);
  }
  return { items, syncedAt: syncResult.syncedAt };
}

function encodeBwPayload(payload: Record<string, unknown>): string {
  return toBase64(utf8(JSON.stringify(payload)));
}

export async function createLogin(
  deps: BwDeps,
  login: Pick<ExternalLogin, "title" | "username" | "password" | "urls" | "notes" | "totp">,
): Promise<ExternalLogin> {
  const session = await requireSession(deps);
  const payload = {
    type: LOGIN_TYPE,
    name: login.title,
    notes: login.notes ?? null,
    favorite: false,
    folderId: null,
    organizationId: null,
    reprompt: 0,
    fields: [],
    login: {
      username: login.username || null,
      password: login.password || null,
      uris: login.urls.map((uri) => ({ uri, match: null })),
      totp: login.totp ?? null,
    },
  };
  const result = await runBw(deps, ["create", "item", "--nointeraction"], {
    session,
    stdin: encodeBwPayload(payload),
    timeoutMs: 60_000,
  });
  if (result.code !== 0) failBw(result.stderr, result.stdout);
  const record = asRecord(parseJson(result.stdout));
  const created = record ? parseBitwardenLogin(record, deps.now()) : null;
  if (!created) throw new ProviderError("savedNotReturned", "Bitwarden did not return the created login");
  return created;
}

export async function editLogin(deps: BwDeps, id: string, patch: BwEditPatch): Promise<ExternalLogin> {
  const session = await requireSession(deps);
  if (!isBwGuid(id)) throw new ProviderError("notFound", "Invalid Bitwarden item ID");
  const existingResult = await runBw(deps, ["get", "item", id, "--nointeraction"], { session, timeoutMs: 30_000 });
  if (existingResult.code !== 0) failBw(existingResult.stderr, existingResult.stdout);
  const existing = asRecord(parseJson(existingResult.stdout));
  const existingLogin = asRecord(existing?.login);
  if (!existing || !existingLogin || existing.type !== LOGIN_TYPE) {
    throw new ProviderError("notFound", "Bitwarden login item not found");
  }
  const nextLogin: Record<string, unknown> = { ...existingLogin };
  if (patch.username !== undefined) nextLogin.username = patch.username === "" ? null : patch.username;
  if (patch.password !== undefined) nextLogin.password = patch.password;
  if (patch.totp !== undefined) nextLogin.totp = patch.totp;
  if (patch.urls !== undefined) {
    const existingUris = Array.isArray(existingLogin.uris) ? existingLogin.uris : [];
    const nextUris: Record<string, unknown>[] = [];
    for (let index = 0; index < patch.urls.length; index++) {
      const prior = asRecord(existingUris[index]);
      if (prior) {
        const { uriChecksum: _checksum, ...kept } = prior;
        nextUris.push({ ...kept, uri: patch.urls[index] });
      } else {
        nextUris.push({ uri: patch.urls[index], match: null });
      }
    }
    nextLogin.uris = nextUris;
  }
  const nextItem: Record<string, unknown> = {
    ...existing,
    ...(patch.title !== undefined ? { name: patch.title } : {}),
    ...(patch.notes !== undefined ? { notes: patch.notes || null } : {}),
    login: nextLogin,
  };
  const editResult = await runBw(deps, ["edit", "item", id, "--nointeraction"], {
    session,
    stdin: encodeBwPayload(nextItem),
    timeoutMs: 60_000,
  });
  if (editResult.code !== 0) failBw(editResult.stderr, editResult.stdout);
  const updatedRecord = asRecord(parseJson(editResult.stdout));
  const updated = updatedRecord ? parseBitwardenLogin(updatedRecord, deps.now()) : null;
  if (updated) return updated;
  const reread = await runBw(deps, ["get", "item", id, "--nointeraction"], { session, timeoutMs: 30_000 });
  const rereadRecord = reread.code === 0 ? asRecord(parseJson(reread.stdout)) : null;
  const rereadLogin = rereadRecord ? parseBitwardenLogin(rereadRecord, deps.now()) : null;
  if (!rereadLogin) throw new ProviderError("savedNotReturned", "Bitwarden did not return the edited login");
  return rereadLogin;
}
