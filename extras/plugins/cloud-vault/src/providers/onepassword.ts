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
  sanitizeText,
  sanitizeUrls,
} from "./runner.ts";
import { ProviderError } from "./types.ts";
import type { ExternalLogin, ProviderDeps, ProviderErrorCode } from "./types.ts";

export const OP_STATIC_ENV: Readonly<Record<string, string>> = {
  OP_INTEGRATION_NAME: "Ardia",
  OP_INTEGRATION_ID: "ardia",
  OP_BIOMETRIC_UNLOCK_ENABLED: "true",
};

export const APPROVAL_SECONDS = 600;
export const APPROVAL_MS = APPROVAL_SECONDS * 1000;
export const APP_LINK_PREFIX = "https://start.1password.com/open/i?";

const ITEM_ID_PATTERN = /^[A-Za-z0-9]{1,64}$/;
const ACCOUNT_PATTERN = /^[A-Za-z0-9][A-Za-z0-9.@_-]{0,319}$/;
const SIGN_IN_HOST_PATTERN = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?)+$/;
const REFERENCE_KEYS = ["account_uuid", "shorthand", "url"] as const;
const NAME_KEYS = ["account_uuid", "shorthand", "url", "email", "user_uuid"] as const;
const PERSONAL_VAULT_NAMES = new Set(["private", "personal", "employee"]);
const PERSONAL_VAULT_TYPES = new Set(["PERSONAL", "PRIVATE", "EMPLOYEE"]);
const MOST_VAULTS_CHECKED = 12;

const SIGNED_OUT_HINTS = ["no accounts configured", "no accounts", "no account found"];
const LOCKED_HINTS = [
  "not signed in",
  "not currently signed in",
  "account is not signed in",
  "authorization prompt dismissed",
  "authorization timeout",
  "authorization denied",
  "session expired",
  "signin is required",
  "sign in again",
  "dismissed",
  "denied",
];
const APP_UNREACHABLE_HINTS = ["cannot connect", "connect to the 1password app", "desktop app"];
const OUTDATED_HINTS = ["unknown flag", "unknown shorthand flag"];
const NOT_FOUND_HINTS = [
  "isn't an item",
  "could not get item",
  "could not find item",
  "no item found",
  "does not have a field",
  "more than one item",
  "isn't a valid",
  "no one-time password",
];

type OpDeps = Pick<ProviderDeps, "exec" | "fs" | "now" | "homeDir">;

export type OpAccount = {
  reference: string;
  names: string[];
  uuid?: string;
  email?: string;
  url?: string;
};

export type OpVault = {
  id: string;
  name: string;
  type?: string;
};

export type OpConnectResult = {
  account: string;
  accountRef: string;
  accountUuid?: string;
  signInAddress?: string;
  approvalExpiresAt: number;
  vaults: OpVault[];
};

export type OpListOptions = {
  account?: string;
  knownUpdatedAt?: ReadonlyMap<string, string>;
  cachedLogins?: ReadonlyMap<string, ExternalLogin>;
  interactive?: boolean;
  approvalExpiresAt?: number | null;
};

export type OpListResult = {
  items: ExternalLogin[];
  unchangedIds: string[];
  revealedCount: number;
};

export function isOpItemId(id: string): boolean {
  return ITEM_ID_PATTERN.test(id);
}

export function isApprovalActive(approvalExpiresAt: number | null | undefined, now: number): boolean {
  return typeof approvalExpiresAt === "number" && Number.isFinite(approvalExpiresAt) && now < approvalExpiresAt;
}

export function classifyOpError(stderr: string, stdout = ""): ProviderErrorCode {
  const combined = `${stderr}\n${stdout}`;
  if (mentionsAny(combined, SIGNED_OUT_HINTS)) return "signedOut";
  if (mentionsAny(combined, LOCKED_HINTS)) return "locked";
  if (mentionsAny(combined, APP_UNREACHABLE_HINTS)) return "appUnreachable";
  if (mentionsAny(combined, OUTDATED_HINTS)) return "outdated";
  if (mentionsAny(combined, NOT_FOUND_HINTS)) return "notFound";
  return "failed";
}

function accountArgs(account?: string): string[] {
  return account && ACCOUNT_PATTERN.test(account) ? ["--account", account] : [];
}

async function runOp(deps: OpDeps, args: string[], options: { stdin?: string; timeoutMs?: number; maxBytes?: number } = {}) {
  return runGuarded(deps, "op", args, {
    env: { ...OP_STATIC_ENV },
    stdin: options.stdin,
    timeoutMs: options.timeoutMs ?? 60_000,
    maxBytes: options.maxBytes,
  });
}

function failOp(stderr: string, stdout = ""): never {
  const code = classifyOpError(stderr, stdout);
  const detail = firstLine(stderr) || firstLine(stdout);
  throw new ProviderError(code, detail || `1Password CLI failed (${code})`, detail || undefined);
}

function parseAccountRecord(record: Record<string, unknown>): OpAccount | null {
  const reference = REFERENCE_KEYS.map((key) => asString(record[key])).find((value) => value !== undefined && ACCOUNT_PATTERN.test(value));
  if (!reference) return null;
  const email = asString(record.email);
  const url = asString(record.url);
  const uuid = asString(record.account_uuid);
  const names = NAME_KEYS.flatMap((key) => {
    const value = asString(record[key]);
    return value ? [value] : [];
  });
  return {
    reference,
    names,
    ...(uuid ? { uuid } : {}),
    ...(email ? { email } : {}),
    ...(url ? { url } : {}),
  };
}

export async function listAccounts(deps: OpDeps): Promise<OpAccount[]> {
  const result = await runOp(deps, ["account", "list", "--format", "json"], { timeoutMs: 20_000 });
  if (result.code !== 0) {
    if (classifyOpError(result.stderr, result.stdout) === "signedOut") return [];
    failOp(result.stderr, result.stdout);
  }
  const parsed = parseJson(result.stdout);
  if (!Array.isArray(parsed)) throw new ProviderError("unreadable", "1Password returned unreadable account list");
  const seen = new Set<string>();
  const accounts: OpAccount[] = [];
  for (const record of asRecords(parsed)) {
    const account = parseAccountRecord(record);
    if (!account || seen.has(account.reference)) continue;
    seen.add(account.reference);
    accounts.push(account);
  }
  return accounts;
}

function parseVaultList(raw: unknown): OpVault[] {
  const vaults: OpVault[] = [];
  const seen = new Set<string>();
  for (const record of asRecords(raw)) {
    const id = asString(record.id);
    if (!id || !isOpItemId(id) || seen.has(id)) continue;
    seen.add(id);
    const name = sanitizeText(record.name, CREDENTIAL_LIMITS.vaultName);
    const type = asString(record.type);
    vaults.push({ id, name, ...(type ? { type } : {}) });
  }
  return vaults;
}

export async function connect(deps: OpDeps, requestedAccount?: string): Promise<OpConnectResult> {
  const accounts = await listAccounts(deps);
  if (!accounts.length) {
    throw new ProviderError("signedOut", "No 1Password accounts are configured in the 1Password CLI");
  }
  let chosen: OpAccount | undefined;
  if (requestedAccount) {
    chosen = accounts.find((candidate) => candidate.names.includes(requestedAccount));
    if (!chosen) throw new ProviderError("notFound", `1Password account "${requestedAccount}" was not found`);
  } else {
    chosen = accounts[0];
  }
  if (!chosen) throw new ProviderError("signedOut", "No 1Password account selected");
  const result = await runOp(deps, ["vault", "list", "--format", "json", ...accountArgs(chosen.reference)], { timeoutMs: 90_000 });
  if (result.code !== 0) failOp(result.stderr, result.stdout);
  const parsed = parseJson(result.stdout);
  if (!Array.isArray(parsed)) throw new ProviderError("unreadable", "1Password returned an unreadable vault list");
  return {
    account: chosen.email ?? chosen.url ?? chosen.reference,
    accountRef: chosen.reference,
    ...(chosen.uuid ? { accountUuid: chosen.uuid } : {}),
    ...(chosen.url ? { signInAddress: chosen.url } : {}),
    approvalExpiresAt: deps.now() + APPROVAL_MS,
    vaults: parseVaultList(parsed),
  };
}

function urlsFromEntry(entry: Record<string, unknown>): string[] {
  const hrefs = asRecords(entry.urls).map((url) => asString(url.href) ?? "");
  return sanitizeUrls(hrefs, CREDENTIAL_LIMITS.urlsPerItem);
}

function isOneTimeField(field: Record<string, unknown>): boolean {
  return (asString(field.type) ?? "").toUpperCase() === "OTP";
}

function purposeValue(fields: readonly Record<string, unknown>[], purpose: "USERNAME" | "PASSWORD" | "NOTES"): string {
  const found = fields.find((field) => asString(field.purpose) === purpose);
  return typeof found?.value === "string" ? found.value : "";
}

function notesValue(fields: readonly Record<string, unknown>[]): string {
  const byPurpose = purposeValue(fields, "NOTES");
  if (byPurpose) return sanitizeMultiline(byPurpose, CREDENTIAL_LIMITS.notes);
  const byId = fields.find((field) => asString(field.id) === "notesPlain");
  return typeof byId?.value === "string" ? sanitizeMultiline(byId.value, CREDENTIAL_LIMITS.notes) : "";
}

function validTotpSetup(value: string): string | undefined {
  const trimmed = value.trim();
  if (!trimmed) return undefined;
  try {
    parseTotp(trimmed);
    return trimmed;
  } catch {
    return undefined;
  }
}

function totpSetupFromFields(fields: readonly Record<string, unknown>[]): string | undefined {
  for (const field of fields) {
    if (!isOneTimeField(field)) continue;
    const raw = typeof field.value === "string" ? field.value.trim() : "";
    if (!raw) continue;
    const setup = validTotpSetup(raw);
    if (setup) return setup;
  }
  return undefined;
}

export async function revealLogin(deps: OpDeps, id: string, account?: string): Promise<ExternalLogin> {
  if (!isOpItemId(id)) throw new ProviderError("notFound", "Invalid 1Password item id");
  const result = await runOp(deps, ["item", "get", id, "--format", "json", "--reveal", ...accountArgs(account)], { timeoutMs: 60_000 });
  if (result.code !== 0) failOp(result.stderr, result.stdout);
  const entry = asRecord(parseJson(result.stdout));
  if (!entry) throw new ProviderError("unreadable", "1Password returned unreadable item JSON");
  const fields = asRecords(entry.fields);
  const username = sanitizeText(purposeValue(fields, "USERNAME") || asString(entry.additional_information) || "", CREDENTIAL_LIMITS.username);
  const passwordRaw = purposeValue(fields, "PASSWORD");
  const password = passwordRaw.length <= CREDENTIAL_LIMITS.password ? passwordRaw : passwordRaw.slice(0, CREDENTIAL_LIMITS.password);
  const notes = notesValue(fields);
  const otpFields = fields.filter(isOneTimeField);
  let totp = totpSetupFromFields(fields);
  if (!totp && otpFields.length > 0) {
    const hasInlineCode = otpFields.some((field) => asString(field.totp) !== undefined);
    if (!hasInlineCode) {
      const otpResult = await runOp(deps, ["item", "get", id, "--otp", ...accountArgs(account)], { timeoutMs: 60_000 });
      if (otpResult.code === 0) {
        const line = firstLine(otpResult.stdout);
        const parsed = validTotpSetup(line);
        if (parsed && line.toLowerCase().startsWith("otpauth://")) totp = parsed;
      }
    }
  }
  const vault = sanitizeText(asRecord(entry.vault)?.name, CREDENTIAL_LIMITS.vaultName);
  const remoteUpdatedAt = asString(entry.updated_at);
  const updatedAt = parseTimestampMs(remoteUpdatedAt) ?? deps.now();
  return {
    externalId: id,
    title: sanitizeText(entry.title, CREDENTIAL_LIMITS.title),
    username,
    password,
    urls: urlsFromEntry(entry),
    ...(notes ? { notes } : {}),
    ...(totp ? { totp } : {}),
    ...(vault ? { vaultName: vault } : {}),
    updatedAt,
    ...(remoteUpdatedAt ? { remoteUpdatedAt } : {}),
  };
}

export async function listLogins(deps: OpDeps, options: OpListOptions = {}): Promise<OpListResult> {
  if (!options.interactive && options.approvalExpiresAt !== undefined && !isApprovalActive(options.approvalExpiresAt, deps.now())) {
    throw new ProviderError("locked", "1Password approval window expired; reconnect to sync");
  }
  const result = await runOp(
    deps,
    ["item", "list", "--categories", "Login", "--format", "json", ...accountArgs(options.account)],
    { timeoutMs: 300_000, maxBytes: CREDENTIAL_LIMITS.maxOutputBytes },
  );
  if (result.code !== 0) failOp(result.stderr, result.stdout);
  const parsed = parseJson(result.stdout);
  if (!Array.isArray(parsed)) throw new ProviderError("unreadable", "1Password returned unreadable item list");
  const items: ExternalLogin[] = [];
  const unchangedIds: string[] = [];
  const seen = new Set<string>();
  let revealedCount = 0;
  for (const entry of asRecords(parsed)) {
    const id = asString(entry.id);
    if (!id || !isOpItemId(id) || seen.has(id)) continue;
    seen.add(id);
    const remoteUpdatedAt = asString(entry.updated_at);
    const knownStamp = options.knownUpdatedAt?.get(id);
    if (remoteUpdatedAt && knownStamp && knownStamp === remoteUpdatedAt) {
      unchangedIds.push(id);
      const cached = options.cachedLogins?.get(id);
      if (cached) items.push(cached);
      continue;
    }
    const revealed = await revealLogin(deps, id, options.account);
    revealedCount++;
    items.push(revealed);
  }
  return { items, unchangedIds, revealedCount };
}

function isPersonalVaultType(vault: Record<string, unknown>): boolean {
  return PERSONAL_VAULT_TYPES.has((asString(vault.type) ?? "").toUpperCase());
}

async function vaultForNewItems(deps: OpDeps, account?: string): Promise<string> {
  const listed = await runOp(deps, ["vault", "list", "--format", "json", ...accountArgs(account)], { timeoutMs: 60_000 });
  if (listed.code !== 0) failOp(listed.stderr, listed.stdout);
  const records = asRecords(parseJson(listed.stdout)).filter((vault) => isOpItemId(asString(vault.id) ?? ""));
  const named = records.find((vault) => PERSONAL_VAULT_NAMES.has((asString(vault.name) ?? "").toLowerCase()));
  if (named) return asString(named.id)!;
  const typed = records.find(isPersonalVaultType);
  if (typed) return asString(typed.id)!;
  for (const record of records.slice(0, MOST_VAULTS_CHECKED)) {
    const id = asString(record.id)!;
    const detail = await runOp(deps, ["vault", "get", id, "--format", "json", ...accountArgs(account)], { timeoutMs: 60_000 });
    const vault = detail.code === 0 ? asRecord(parseJson(detail.stdout)) : null;
    if (vault && isPersonalVaultType(vault)) return id;
  }
  if (records.length === 1) return asString(records[0]!.id)!;
  throw new ProviderError(records.length ? "unknownVault" : "noVault", records.length ? "Could not determine a personal 1Password vault" : "No 1Password vaults found");
}

function newLoginTemplate(login: Pick<ExternalLogin, "title" | "username" | "password" | "urls" | "notes" | "totp">): Record<string, unknown> {
  const fields: Record<string, unknown>[] = [
    { id: "username", type: "STRING", purpose: "USERNAME", label: "username", value: login.username },
    { id: "password", type: "CONCEALED", purpose: "PASSWORD", label: "password", value: login.password },
  ];
  if (login.notes) {
    fields.push({ id: "notesPlain", type: "STRING", purpose: "NOTES", label: "notesPlain", value: login.notes });
  }
  if (login.totp) {
    fields.push({ id: "one-time-password", type: "OTP", label: "one-time password", value: login.totp });
  }
  const urls = login.urls.map((href, index) => (index === 0 ? { href, primary: true } : { href }));
  return {
    title: login.title,
    category: "LOGIN",
    fields,
    urls,
  };
}

function holdsCredentials(item: Record<string, unknown>, wanted: { username: string; password: string }): boolean {
  const fields = asRecords(item.fields);
  return purposeValue(fields, "USERNAME") === wanted.username && purposeValue(fields, "PASSWORD") === wanted.password;
}

function repairedItemTemplate(item: Record<string, unknown>, login: Pick<ExternalLogin, "title" | "username" | "password" | "urls" | "notes" | "totp">): Record<string, unknown> | null {
  if ((asString(item.category) ?? "LOGIN").toUpperCase() !== "LOGIN") return null;
  const fields = asRecords(item.fields).map((field) => ({ ...field }));
  const desired = [
    { id: "username", type: "STRING", purpose: "USERNAME", label: "username", value: login.username },
    { id: "password", type: "CONCEALED", purpose: "PASSWORD", label: "password", value: login.password },
  ];
  for (const wanted of desired) {
    const at = fields.findIndex((field) => asString(field.purpose) === wanted.purpose);
    if (at < 0) fields.push(wanted);
    else {
      const { password_details: _details, entropy: _entropy, ...kept } = fields[at]!;
      fields[at] = { ...kept, value: wanted.value };
    }
  }
  return { ...item, fields };
}

export async function createLogin(
  deps: OpDeps,
  login: Pick<ExternalLogin, "title" | "username" | "password" | "urls" | "notes" | "totp">,
  options: { account?: string; vault?: string } = {},
): Promise<ExternalLogin> {
  const vault = options.vault && isOpItemId(options.vault) ? options.vault : await vaultForNewItems(deps, options.account);
  const template = newLoginTemplate(login);
  const createdResult = await runOp(
    deps,
    ["item", "create", "-", "--vault", vault, "--format=json", ...accountArgs(options.account)],
    { stdin: JSON.stringify(template), timeoutMs: 60_000 },
  );
  if (createdResult.code !== 0) failOp(createdResult.stderr, createdResult.stdout);
  const createdEntry = asRecord(parseJson(createdResult.stdout));
  const id = asString(createdEntry?.id);
  if (!createdEntry || !id || !isOpItemId(id)) {
    throw new ProviderError("savedNotReturned", "1Password did not return the created item");
  }
  const readBackResult = await runOp(deps, ["item", "get", id, "--format", "json", "--reveal", ...accountArgs(options.account)], { timeoutMs: 60_000 });
  if (readBackResult.code !== 0) failOp(readBackResult.stderr, readBackResult.stdout);
  let stored = asRecord(parseJson(readBackResult.stdout));
  if (!stored) throw new ProviderError("unreadable", "1Password returned unreadable read-back item");
  const wanted = { username: login.username, password: login.password };
  if (!holdsCredentials(stored, wanted)) {
    const repair = asString(stored.id) === id ? repairedItemTemplate(stored, login) : null;
    if (!repair) throw new ProviderError("incomplete", "1Password saved item was missing credentials and could not be repaired");
    const editResult = await runOp(
      deps,
      ["item", "edit", id, "--format=json", ...accountArgs(options.account)],
      { stdin: JSON.stringify(repair), timeoutMs: 60_000 },
    );
    if (editResult.code !== 0) failOp(editResult.stderr, editResult.stdout);
    const verifyResult = await runOp(deps, ["item", "get", id, "--format", "json", "--reveal", ...accountArgs(options.account)], { timeoutMs: 60_000 });
    if (verifyResult.code !== 0) failOp(verifyResult.stderr, verifyResult.stdout);
    stored = asRecord(parseJson(verifyResult.stdout));
    if (!stored || !holdsCredentials(stored, wanted)) {
      throw new ProviderError("incomplete", "1Password did not store the login credentials after repair");
    }
  }
  const vaultName = sanitizeText(asRecord(stored.vault)?.name, CREDENTIAL_LIMITS.vaultName);
  const remoteUpdatedAt = asString(stored.updated_at);
  return {
    externalId: id,
    title: sanitizeText(stored.title, CREDENTIAL_LIMITS.title) || login.title,
    username: login.username,
    password: login.password,
    urls: urlsFromEntry(stored).length ? urlsFromEntry(stored) : login.urls,
    ...(login.notes ? { notes: login.notes } : {}),
    ...(login.totp ? { totp: login.totp } : {}),
    ...(vaultName ? { vaultName } : {}),
    updatedAt: parseTimestampMs(remoteUpdatedAt) ?? deps.now(),
    ...(remoteUpdatedAt ? { remoteUpdatedAt } : {}),
  };
}

export async function signOut(deps: OpDeps, account?: string): Promise<void> {
  await runOp(deps, ["signout", ...accountArgs(account)], { timeoutMs: 15_000 });
}

export function signInHost(address: string): string | null {
  const host = address.trim().toLowerCase().replace(/^https:\/\//, "").replace(/\/+$/, "");
  return SIGN_IN_HOST_PATTERN.test(host) && host.length <= 253 ? host : null;
}

export function buildOnePasswordDeepLink(parts: { accountUuid: string; vaultId: string; itemId: string; signInAddress: string }): string | null {
  const host = signInHost(parts.signInAddress);
  if (!host || !ITEM_ID_PATTERN.test(parts.accountUuid) || !isOpItemId(parts.vaultId) || !isOpItemId(parts.itemId)) return null;
  return `${APP_LINK_PREFIX}a=${parts.accountUuid}&v=${parts.vaultId}&i=${parts.itemId}&h=${host}`;
}
