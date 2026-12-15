import type { Login } from "../items.ts";
import { parseOrigin } from "../matching.ts";
import { parseTotp } from "../totp.ts";
import {
  CREDENTIAL_LIMITS,
  checkDeniedCommand,
  parseTimestampMs,
  runGuarded,
  sanitizeMultiline,
  sanitizeSecret,
  sanitizeText,
  sanitizeUrls,
} from "./runner.ts";
import { ProviderError } from "./types.ts";
import type { ExecFn, ExternalLogin, ProviderDeps } from "./types.ts";

export const APPLE_CSV_HEADERS = ["Title", "URL", "Username", "Password", "Notes", "OTPAuth"] as const;
export const CREDENTIAL_EXCHANGE_MAX_ITEMS = 2000;
export const CREDENTIAL_EXCHANGE_MAX_BYTES = 4 * 1024 * 1024;

export type PendingCredentialImportSummary = {
  id: string;
  receivedAt: number;
  exporterName: string;
  exporterRelyingParty: string;
  formatVersion: string;
  accountCount: number;
  itemCount: number;
  totalItemsInExport?: number;
  supportedItemCount?: number;
  unsupportedCounts: Record<string, number>;
  truncated: boolean;
  error?: string | null;
};

export type NativeCredentialBasicAuth = {
  type: "basic-auth";
  username: string;
  password: string;
};

export type NativeCredentialTotp = {
  type: "totp";
  uri: string;
  secretBase32: string;
  period: number;
  digits: number;
  algorithm: "SHA1" | "SHA256" | "SHA512";
  issuer: string;
  username: string;
};

export type NativeCredentialNote = {
  type: "note";
  content: string;
};

export type NativeCredentialCreditCard = {
  type: "credit-card";
  number: string;
  holderName: string;
  expiryMonth: string;
  expiryYear: string;
  verificationNumber: string;
  brand: string;
};

export type NativeCredentialAddress = {
  type: "address";
  street: string;
  city: string;
  state: string;
  zip: string;
  country: string;
  phone: string;
  email: string;
};

export type NativeCredentialPasskey = {
  type: "passkey";
  credentialId: string;
  rpId: string;
  userName: string;
  userDisplayName: string;
  userHandle: string;
  keyBase64Url: string;
};

export type NativeCredentialCustomFields = {
  type: "custom-fields";
  fields: Array<{ label: string; value: string; concealed: boolean }>;
};

export type NativeCredentialUnknown = {
  type: string;
  [key: string]: unknown;
};

export type NativeCredential =
  | NativeCredentialBasicAuth
  | NativeCredentialTotp
  | NativeCredentialNote
  | NativeCredentialCreditCard
  | NativeCredentialAddress
  | NativeCredentialPasskey
  | NativeCredentialCustomFields
  | NativeCredentialUnknown;

export type NativeCredentialExchangeItem = {
  id: string;
  title: string;
  subtitle: string;
  favorite: boolean;
  createdAt: number | null;
  updatedAt: number | null;
  urls: string[];
  tags: string[];
  credentials: NativeCredential[];
};

export type NativeCredentialExchangeAccount = {
  id: string;
  userName: string;
  email: string;
  fullName: string;
  items: NativeCredentialExchangeItem[];
};

export type NativeCredentialExchangeBatch = {
  id: string;
  receivedAt: number;
  exporterName: string;
  exporterRelyingParty: string;
  formatVersion: string;
  truncated: boolean;
  totalItemsInExport: number;
  unsupportedCounts: Record<string, number>;
  accounts: NativeCredentialExchangeAccount[];
};

export type ExternalLoginItem = ExternalLogin & {
  kind: "login";
  favorite?: boolean;
  tags?: string[];
};

export type ExternalCard = {
  externalId: string;
  kind: "card";
  title: string;
  holder: string;
  number: string;
  expiry: string;
  code: string;
  brand?: string;
  notes?: string;
  favorite?: boolean;
  tags?: string[];
  updatedAt: number;
};

export type ExternalAddress = {
  externalId: string;
  kind: "address";
  title: string;
  name: string;
  line1: string;
  line2?: string;
  city: string;
  region: string;
  postcode: string;
  country: string;
  email?: string;
  phone?: string;
  favorite?: boolean;
  tags?: string[];
  updatedAt: number;
};

export type ExternalNote = {
  externalId: string;
  kind: "note";
  title: string;
  body: string;
  favorite?: boolean;
  tags?: string[];
  updatedAt: number;
};

export type ExternalItem = ExternalLoginItem | ExternalCard | ExternalAddress | ExternalNote;

export type ParsedCredentialExchangeBatch = {
  exporterName: string;
  items: ExternalItem[];
  logins: ExternalLoginItem[];
  cards: ExternalCard[];
  addresses: ExternalAddress[];
  notes: ExternalNote[];
  skipped: number;
  truncated: boolean;
  totalItemsInExport: number;
  unsupportedCounts: Record<string, number>;
};

export type CredentialExchangeStatus = {
  supported: boolean;
  platform: string;
  maxItems: number;
  maxBytes: number;
};

export type CredentialExchangeImportResult = {
  batchId: string;
  exporterName: string;
  imported: number;
  added: number;
  updated: number;
  skipped: number;
  truncated: boolean;
  totalItemsInExport: number;
  unsupportedCounts: Record<string, number>;
  completedAt: number;
  summaryText: string;
  error?: string | null;
};

export type CredentialExchangeSnapshot = {
  supported: boolean;
  platform: string;
  maxItems: number;
  maxBytes: number;
  pending: PendingCredentialImportSummary[];
  lastResult: CredentialExchangeImportResult | null;
  lastError: string | null;
};

export type CredentialExchangeHost = {
  status(): Promise<CredentialExchangeStatus>;
  pending(): Promise<PendingCredentialImportSummary[]>;
  take(id: string): Promise<NativeCredentialExchangeBatch | null>;
  dismiss(id: string): Promise<boolean>;
  onReceived?(cb: (summary: PendingCredentialImportSummary) => void): (() => void) | void;
  onFailed?(cb: (error: { id?: string; error?: string; reason?: string; message?: string }) => void): (() => void) | void;
};

const HEADER_ALIASES: Readonly<Record<string, "title" | "url" | "username" | "password" | "notes" | "totp" | "type">> = {
  title: "title",
  name: "title",
  service: "title",
  account: "title",
  url: "url",
  urls: "url",
  website: "url",
  webaddress: "url",
  loginuri: "url",
  uri: "url",
  origin: "url",
  hostname: "url",
  username: "username",
  loginusername: "username",
  user: "username",
  email: "username",
  login: "username",
  password: "password",
  loginpassword: "password",
  pass: "password",
  notes: "notes",
  note: "notes",
  extra: "notes",
  comment: "notes",
  otpauth: "totp",
  otp: "totp",
  totp: "totp",
  logintotp: "totp",
  onetimepassword: "totp",
  otpauthurl: "totp",
  type: "type",
};

const FORMULA_TRIGGER = /^[=+\-@\t\r]/;
const BARE_HOST_PATTERN = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?)+(?::\d{1,5})?(?:\/[^\s]*)?$/i;

function normalizeHeaderKey(header: string): string {
  return header.trim().toLowerCase().replace(/[^a-z0-9]/g, "");
}

export function parseCsvRows(rawText: string): string[][] {
  const text = rawText.startsWith("\uFEFF") ? rawText.slice(1) : rawText;
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let inQuotes = false;
  let index = 0;

  while (index < text.length) {
    const ch = text[index]!;
    if (inQuotes) {
      if (ch === '"') {
        if (text[index + 1] === '"') {
          field += '"';
          index += 2;
        } else {
          inQuotes = false;
          index++;
        }
      } else {
        field += ch;
        index++;
      }
      continue;
    }
    if (ch === '"' && field.length === 0) {
      inQuotes = true;
      index++;
      continue;
    }
    if (ch === ",") {
      row.push(field);
      field = "";
      index++;
      continue;
    }
    if (ch === "\r" || ch === "\n") {
      row.push(field);
      field = "";
      if (row.some((cell) => cell.length > 0)) rows.push(row);
      row = [];
      if (ch === "\r" && text[index + 1] === "\n") index += 2;
      else index++;
      continue;
    }
    field += ch;
    index++;
  }

  if (field.length > 0 || row.length > 0) {
    row.push(field);
    if (row.some((cell) => cell.length > 0)) rows.push(row);
  }
  return rows;
}

function splitUrls(raw: string): string[] {
  const pieces = raw
    .split(/[\n,;]+/)
    .map((part) => part.trim())
    .filter(Boolean);
  const normalized: string[] = [];
  for (const piece of pieces) {
    if (parseOrigin(piece)) {
      normalized.push(piece);
    } else if (BARE_HOST_PATTERN.test(piece)) {
      const prefixed = `https://${piece}`;
      if (parseOrigin(prefixed)) normalized.push(prefixed);
    }
  }
  return sanitizeUrls(normalized, CREDENTIAL_LIMITS.urlsPerItem);
}

function validTotpValue(raw: string): string | undefined {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  try {
    parseTotp(trimmed, true);
    return trimmed;
  } catch {
    return undefined;
  }
}

function buildCsvExternalId(urls: readonly string[], username: string, title: string, fallbackIndex: number): string {
  const primaryOrigin = urls.map((url) => parseOrigin(url)?.origin).find((origin) => origin !== undefined) ?? "";
  const keyParts = [primaryOrigin, username.trim().toLowerCase(), primaryOrigin ? "" : title.trim().toLowerCase()].filter(Boolean);
  return keyParts.length ? `csv:${keyParts.join("|")}` : `csv:row-${fallbackIndex}`;
}

export function parsePasswordsCsv(text: string, now = Date.now()): { logins: ExternalLogin[]; skipped: number } {
  const rows = parseCsvRows(text);
  if (rows.length < 2) return { logins: [], skipped: 0 };
  const headers = rows[0]!;
  const columns: Partial<Record<"title" | "url" | "username" | "password" | "notes" | "totp" | "type", number>> = {};
  for (let col = 0; col < headers.length; col++) {
    const key = HEADER_ALIASES[normalizeHeaderKey(headers[col]!)];
    if (key && columns[key] === undefined) columns[key] = col;
  }
  if (columns.url === undefined && columns.username === undefined && columns.password === undefined) {
    return { logins: [], skipped: rows.length - 1 };
  }
  const logins: ExternalLogin[] = [];
  const seenIds = new Map<string, number>();
  let skipped = 0;

  for (let rowIndex = 1; rowIndex < rows.length; rowIndex++) {
    const cells = rows[rowIndex]!;
    const cell = (key: keyof typeof columns): string => {
      const col = columns[key];
      return col !== undefined && col < cells.length ? cells[col]! : "";
    };
    const itemType = cell("type").trim().toLowerCase();
    if (itemType && itemType !== "login") {
      skipped++;
      continue;
    }
    const rawTitle = sanitizeText(cell("title"), CREDENTIAL_LIMITS.title);
    const urls = splitUrls(cell("url"));
    const username = sanitizeText(cell("username"), CREDENTIAL_LIMITS.username);
    const password = sanitizeSecret(cell("password"), CREDENTIAL_LIMITS.password);
    const notes = sanitizeMultiline(cell("notes"), CREDENTIAL_LIMITS.notes);
    const totp = validTotpValue(cell("totp"));
    if (!rawTitle && urls.length === 0 && !username && !password) {
      skipped++;
      continue;
    }
    const fallbackTitle = urls[0] ? (parseOrigin(urls[0])?.host ?? "Untitled Login") : username || "Untitled Login";
    const title = rawTitle || fallbackTitle;
    const baseId = buildCsvExternalId(urls, username, title, rowIndex);
    const duplicateCount = seenIds.get(baseId) ?? 0;
    seenIds.set(baseId, duplicateCount + 1);
    const externalId = duplicateCount === 0 ? baseId : `${baseId}#${duplicateCount + 1}`;
    logins.push({
      externalId,
      title,
      username,
      password,
      urls,
      ...(notes ? { notes } : {}),
      ...(totp ? { totp } : {}),
      updatedAt: now,
    });
  }
  return { logins, skipped };
}

function escapeCsvCell(value: string, neutralizeFormula = false): string {
  const safe = neutralizeFormula && FORMULA_TRIGGER.test(value) ? `'${value}` : value;
  if (/[",\r\n]/.test(safe)) {
    return `"${safe.replace(/"/g, '""')}"`;
  }
  return safe;
}

export function formatApplePasswordsCsv(
  logins: readonly Pick<Login, "title" | "urls" | "username" | "password" | "notes" | "totp">[],
): string {
  const lines: string[] = [APPLE_CSV_HEADERS.join(",")];
  for (const login of logins) {
    const urlCell = login.urls.join(",");
    const row = [
      escapeCsvCell(login.title, true),
      escapeCsvCell(urlCell, false),
      escapeCsvCell(login.username, false),
      escapeCsvCell(login.password, false),
      escapeCsvCell(login.notes ?? "", true),
      escapeCsvCell(login.totp ?? "", false),
    ];
    lines.push(row.join(","));
  }
  return `${lines.join("\r\n")}\r\n`;
}

export async function openApplePasswordsApp(
  target: ExecFn | Pick<ProviderDeps, "exec" | "fs" | "homeDir">,
): Promise<void> {
  const args = ["-b", "com.apple.Passwords"];
  const denied = checkDeniedCommand("open", args);
  if (denied.denied) {
    throw new ProviderError("denied", `Refused ${denied.command}: ${denied.reason}`);
  }
  const result =
    typeof target === "function"
      ? await target("open", args, { timeoutMs: 15_000 })
      : await runGuarded(target, "open", args, { timeoutMs: 15_000 });
  if (result.code !== 0) {
    throw new ProviderError("failed", result.stderr.trim() || "Could not open Apple Passwords");
  }
}

function normalizeExchangeUrls(rawUrls: readonly unknown[]): string[] {
  const normalized: string[] = [];
  for (const raw of rawUrls) {
    if (typeof raw !== "string") continue;
    const trimmed = raw.trim();
    if (!trimmed) continue;
    if (parseOrigin(trimmed)) {
      normalized.push(trimmed);
    } else if (BARE_HOST_PATTERN.test(trimmed)) {
      const prefixed = `https://${trimmed}`;
      if (parseOrigin(prefixed)) normalized.push(prefixed);
    }
  }
  return sanitizeUrls(normalized, 16);
}

function buildExchangeTotpUri(
  cred: NativeCredentialTotp,
  fallbackTitle: string,
  fallbackUsername: string,
): string | undefined {
  if (typeof cred.uri === "string" && cred.uri.trim()) {
    const validated = validTotpValue(cred.uri);
    if (validated) return validated;
  }
  const secretRaw = typeof cred.secretBase32 === "string" ? cred.secretBase32.toUpperCase().replace(/[\s-]/g, "") : "";
  if (!secretRaw) return undefined;
  const issuer = sanitizeText(cred.issuer || fallbackTitle, 128);
  const account = sanitizeText(cred.username || fallbackUsername, 128);
  const label =
    issuer && account
      ? `${encodeURIComponent(issuer)}:${encodeURIComponent(account)}`
      : encodeURIComponent(issuer || account || "Account");
  const algorithm = cred.algorithm === "SHA256" || cred.algorithm === "SHA512" ? cred.algorithm : "SHA1";
  const digits = Number.isInteger(cred.digits) && cred.digits >= 6 && cred.digits <= 8 ? cred.digits : 6;
  const period = Number.isInteger(cred.period) && cred.period >= 5 && cred.period <= 300 ? cred.period : 30;
  const params = [
    `secret=${encodeURIComponent(secretRaw)}`,
    `algorithm=${algorithm}`,
    `digits=${digits}`,
    `period=${period}`,
  ];
  if (issuer) params.push(`issuer=${encodeURIComponent(issuer)}`);
  return validTotpValue(`otpauth://totp/${label}?${params.join("&")}`);
}

function formatCardExpiry(monthRaw: unknown, yearRaw: unknown): string | null {
  const monthDigits = typeof monthRaw === "string" ? monthRaw.replace(/\D/g, "") : "";
  const yearDigits = typeof yearRaw === "string" ? yearRaw.replace(/\D/g, "") : "";
  const monthNum = Number.parseInt(monthDigits, 10);
  if (!Number.isInteger(monthNum) || monthNum < 1 || monthNum > 12) return null;
  if (yearDigits.length !== 2 && yearDigits.length !== 4) return null;
  const mm = String(monthNum).padStart(2, "0");
  const yy = yearDigits.length === 4 ? yearDigits.slice(-2) : yearDigits;
  return `${mm}/${yy}`;
}

function sanitizeTags(rawTags: unknown): string[] {
  if (!Array.isArray(rawTags)) return [];
  const tags: string[] = [];
  for (const entry of rawTags) {
    const clean = sanitizeText(entry, 64);
    if (clean && !tags.includes(clean)) tags.push(clean);
    if (tags.length >= 32) break;
  }
  return tags;
}

function incrementCount(map: Record<string, number>, key: string, amount = 1): void {
  const cleanKey = sanitizeText(key, 64) || "unknown";
  map[cleanKey] = (map[cleanKey] ?? 0) + amount;
}

function formatCustomFieldLines(groups: readonly NativeCredentialCustomFields[]): string[] {
  const lines: string[] = [];
  for (const group of groups) {
    if (!Array.isArray(group.fields)) continue;
    for (const field of group.fields) {
      if (!field || typeof field !== "object") continue;
      const label = sanitizeText(field.label, 128);
      const value = field.concealed
        ? sanitizeSecret(field.value, CREDENTIAL_LIMITS.password)
        : sanitizeMultiline(field.value, CREDENTIAL_LIMITS.notes).trim();
      if (!label && !value) continue;
      lines.push(label ? `${label}: ${value}` : value);
    }
  }
  return lines;
}

function formatPasskeyNotes(passkeys: readonly NativeCredentialPasskey[]): string[] {
  const lines: string[] = [];
  for (const pk of passkeys) {
    const rpId = sanitizeText(pk.rpId, 253);
    const user = sanitizeText(pk.userName || pk.userDisplayName, 256);
    if (rpId || user) {
      const target = rpId && user ? `${rpId} (${user})` : rpId || user;
      lines.push(`Passkey: ${target} (WebAuthn passkeys cannot sign in from Cloud Vault yet)`);
    }
  }
  return lines;
}

function buildExchangeExternalId(
  accountId: string,
  itemId: string,
  urls: readonly string[],
  username: string,
  title: string,
  suffix: string,
  fallbackIndex: number,
  seen: Map<string, number>,
): string {
  const cleanItem = sanitizeText(itemId, 256);
  const cleanAccount = sanitizeText(accountId, 128);
  let base: string;
  if (cleanItem) {
    base = `cx:${cleanAccount ? `${cleanAccount}/` : ""}${cleanItem}${suffix}`;
  } else {
    const primaryOrigin = urls.map((url) => parseOrigin(url)?.origin).find((origin) => origin !== undefined) ?? "";
    const keyParts = [primaryOrigin, username.trim().toLowerCase(), primaryOrigin ? "" : title.trim().toLowerCase()].filter(Boolean);
    base = keyParts.length ? `cx:${keyParts.join("|")}${suffix}` : `cx:item-${fallbackIndex}${suffix}`;
  }
  const count = seen.get(base) ?? 0;
  seen.set(base, count + 1);
  return count === 0 ? base : `${base}#${count + 1}`;
}

export function parseCredentialExchangeBatch(
  batch: NativeCredentialExchangeBatch,
  limits?: { maxItems?: number },
  now = Date.now(),
): ParsedCredentialExchangeBatch {
  const maxItems =
    typeof limits?.maxItems === "number" && Number.isFinite(limits.maxItems) && limits.maxItems > 0
      ? Math.floor(limits.maxItems)
      : CREDENTIAL_EXCHANGE_MAX_ITEMS;
  const exporterName = sanitizeText(batch?.exporterName, 128) || "Apple Passwords";
  const unsupportedCounts: Record<string, number> = {};
  if (batch?.unsupportedCounts && typeof batch.unsupportedCounts === "object") {
    for (const [key, value] of Object.entries(batch.unsupportedCounts)) {
      if (typeof value === "number" && Number.isFinite(value) && value > 0) {
        incrementCount(unsupportedCounts, key, Math.floor(value));
      }
    }
  }

  const items: ExternalItem[] = [];
  const logins: ExternalLoginItem[] = [];
  const cards: ExternalCard[] = [];
  const addresses: ExternalAddress[] = [];
  const notes: ExternalNote[] = [];
  const seenIds = new Map<string, number>();

  let skipped = 0;
  let truncated = Boolean(batch?.truncated);
  let fallbackIndex = 0;

  const tryPush = (item: ExternalItem): boolean => {
    if (items.length >= maxItems) {
      truncated = true;
      skipped++;
      return false;
    }
    items.push(item);
    if (item.kind === "login") logins.push(item);
    else if (item.kind === "card") cards.push(item);
    else if (item.kind === "address") addresses.push(item);
    else notes.push(item);
    return true;
  };

  const accounts = Array.isArray(batch?.accounts) ? batch.accounts : [];
  for (const account of accounts) {
    const accountId = typeof account?.id === "string" ? account.id : "";
    const accountFullName = sanitizeText(account?.fullName || account?.userName || "", 200);
    const rawItems = Array.isArray(account?.items) ? account.items : [];

    for (const rawItem of rawItems) {
      fallbackIndex++;
      const credentials = Array.isArray(rawItem?.credentials) ? rawItem.credentials : [];
      const basicAuths: NativeCredentialBasicAuth[] = [];
      const totps: NativeCredentialTotp[] = [];
      const noteCreds: NativeCredentialNote[] = [];
      const cardCreds: NativeCredentialCreditCard[] = [];
      const addressCreds: NativeCredentialAddress[] = [];
      const passkeyCreds: NativeCredentialPasskey[] = [];
      const customFieldCreds: NativeCredentialCustomFields[] = [];

      for (const cred of credentials) {
        if (!cred || typeof cred !== "object" || typeof cred.type !== "string") continue;
        if (cred.type === "basic-auth") {
          basicAuths.push(cred as NativeCredentialBasicAuth);
        } else if (cred.type === "totp") {
          totps.push(cred as NativeCredentialTotp);
        } else if (cred.type === "note") {
          noteCreds.push(cred as NativeCredentialNote);
        } else if (cred.type === "credit-card") {
          cardCreds.push(cred as NativeCredentialCreditCard);
        } else if (cred.type === "address") {
          addressCreds.push(cred as NativeCredentialAddress);
        } else if (cred.type === "passkey") {
          passkeyCreds.push(cred as NativeCredentialPasskey);
          incrementCount(unsupportedCounts, "passkey");
        } else if (cred.type === "custom-fields") {
          customFieldCreds.push(cred as NativeCredentialCustomFields);
        } else {
          incrementCount(unsupportedCounts, cred.type);
        }
      }

      const rawTitle = sanitizeText(rawItem?.title, 200);
      const rawSubtitle = sanitizeText(rawItem?.subtitle, 200);
      const urls = normalizeExchangeUrls(Array.isArray(rawItem?.urls) ? rawItem.urls : []);
      const favorite = rawItem?.favorite === true;
      const tags = sanitizeTags(rawItem?.tags);
      const updatedAt =
        parseTimestampMs(rawItem?.updatedAt) ??
        parseTimestampMs(rawItem?.createdAt) ??
        parseTimestampMs(batch?.receivedAt) ??
        now;

      const noteTexts = noteCreds
        .map((entry) => sanitizeMultiline(entry.content, 32 * 1024).trim())
        .filter(Boolean);
      const customFieldLines = formatCustomFieldLines(customFieldCreds);
      const passkeyNoteLines = basicAuths.length > 0 || totps.length > 0 ? formatPasskeyNotes(passkeyCreds) : [];
      const mergedNoteText = [...noteTexts, ...customFieldLines, ...passkeyNoteLines].join("\n").trim();

      let emittedForItem = 0;
      let attemptedForItem = 0;
      let consumedExtraNotes = false;

      const firstTotp = totps
        .map((entry) => buildExchangeTotpUri(entry, rawTitle, rawSubtitle))
        .find((uri): uri is string => uri !== undefined);

      if (basicAuths.length > 0) {
        for (let idx = 0; idx < basicAuths.length; idx++) {
          attemptedForItem++;
          const auth = basicAuths[idx]!;
          const username = sanitizeText(auth.username, CREDENTIAL_LIMITS.username);
          const password = sanitizeSecret(auth.password, CREDENTIAL_LIMITS.password);
          const fallbackTitle = urls[0]
            ? (parseOrigin(urls[0])?.host ?? "Untitled Login")
            : username || rawSubtitle || "Untitled Login";
          const title = (rawTitle || fallbackTitle).slice(0, 200);
          const itemNotes = idx === 0 && mergedNoteText ? mergedNoteText.slice(0, CREDENTIAL_LIMITS.notes) : undefined;
          const totp = idx === 0 ? firstTotp : undefined;
          const externalId = buildExchangeExternalId(
            accountId,
            rawItem?.id ?? "",
            urls,
            username,
            title,
            idx === 0 ? "" : `:login-${idx + 1}`,
            fallbackIndex,
            seenIds,
          );
          if (itemNotes) consumedExtraNotes = true;
          const pushed = tryPush({
            kind: "login",
            externalId,
            title,
            username,
            password,
            urls,
            ...(itemNotes ? { notes: itemNotes } : {}),
            ...(totp ? { totp } : {}),
            ...(favorite ? { favorite: true } : {}),
            ...(tags.length > 0 ? { tags } : {}),
            updatedAt,
          });
          if (pushed) emittedForItem++;
        }
      } else if (firstTotp) {
        attemptedForItem++;
        const totpUser = sanitizeText(totps[0]?.username || rawSubtitle, CREDENTIAL_LIMITS.username);
        const fallbackTitle = urls[0]
          ? (parseOrigin(urls[0])?.host ?? "Verification Code")
          : sanitizeText(totps[0]?.issuer, 200) || totpUser || "Verification Code";
        const title = (rawTitle || fallbackTitle).slice(0, 200);
        const itemNotes = mergedNoteText ? mergedNoteText.slice(0, CREDENTIAL_LIMITS.notes) : undefined;
        const externalId = buildExchangeExternalId(
          accountId,
          rawItem?.id ?? "",
          urls,
          totpUser,
          title,
          ":totp",
          fallbackIndex,
          seenIds,
        );
        if (itemNotes) consumedExtraNotes = true;
        const pushed = tryPush({
          kind: "login",
          externalId,
          title,
          username: totpUser,
          password: "",
          urls,
          totp: firstTotp,
          ...(itemNotes ? { notes: itemNotes } : {}),
          ...(favorite ? { favorite: true } : {}),
          ...(tags.length > 0 ? { tags } : {}),
          updatedAt,
        });
        if (pushed) emittedForItem++;
      }

      for (let idx = 0; idx < cardCreds.length; idx++) {
        attemptedForItem++;
        const card = cardCreds[idx]!;
        const number = typeof card.number === "string" ? card.number.replace(/[\s-]/g, "") : "";
        const expiry = formatCardExpiry(card.expiryMonth, card.expiryYear);
        if (!/^\d{12,19}$/.test(number) || !expiry) {
          skipped++;
          continue;
        }
        const brand = sanitizeText(card.brand, 64);
        const holder = sanitizeText(card.holderName, 200);
        const codeRaw = typeof card.verificationNumber === "string" ? card.verificationNumber.replace(/\D/g, "") : "";
        const code = codeRaw.slice(0, 4);
        const title = (rawTitle || (brand ? `${brand} •••• ${number.slice(-4)}` : `Card •••• ${number.slice(-4)}`)).slice(0, 200);
        const notePieces: string[] = [];
        if (brand) notePieces.push(`Brand: ${brand}`);
        if (!consumedExtraNotes && mergedNoteText) {
          notePieces.push(mergedNoteText);
          consumedExtraNotes = true;
        }
        const cardNotes = notePieces.join("\n").trim().slice(0, CREDENTIAL_LIMITS.notes);
        const externalId = buildExchangeExternalId(
          accountId,
          rawItem?.id ?? "",
          [],
          number.slice(-4),
          title,
          cardCreds.length === 1 && emittedForItem === 0 ? ":card" : `:card-${idx + 1}`,
          fallbackIndex,
          seenIds,
        );
        const pushed = tryPush({
          kind: "card",
          externalId,
          title,
          holder,
          number,
          expiry,
          code,
          ...(brand ? { brand } : {}),
          ...(cardNotes ? { notes: cardNotes } : {}),
          ...(favorite ? { favorite: true } : {}),
          ...(tags.length > 0 ? { tags } : {}),
          updatedAt,
        });
        if (pushed) emittedForItem++;
      }

      for (let idx = 0; idx < addressCreds.length; idx++) {
        attemptedForItem++;
        const addr = addressCreds[idx]!;
        const streetLines = sanitizeMultiline(addr.street, 400)
          .split("\n")
          .map((line) => line.trim())
          .filter(Boolean);
        const line1 = (streetLines[0] ?? "").slice(0, 200);
        const line2 = streetLines.length > 1 ? streetLines.slice(1).join(", ").slice(0, 200) : undefined;
        const city = sanitizeText(addr.city, 200);
        const region = sanitizeText(addr.state, 200);
        const postcode = sanitizeText(addr.zip, 32);
        const country = sanitizeText(addr.country, 64);
        const email = sanitizeText(addr.email, 320) || undefined;
        const phone = sanitizeText(addr.phone, 64) || undefined;
        if (!line1 && !city && !region && !postcode && !country && !email && !phone) {
          skipped++;
          continue;
        }
        const title = (rawTitle || line1 || city || "Address").slice(0, 200);
        const name = sanitizeText(rawSubtitle || accountFullName, 200);
        const externalId = buildExchangeExternalId(
          accountId,
          rawItem?.id ?? "",
          [],
          `${line1}|${postcode}`,
          title,
          addressCreds.length === 1 && emittedForItem === 0 ? ":address" : `:address-${idx + 1}`,
          fallbackIndex,
          seenIds,
        );
        const pushed = tryPush({
          kind: "address",
          externalId,
          title,
          name,
          line1,
          ...(line2 ? { line2 } : {}),
          city,
          region,
          postcode,
          country,
          ...(email ? { email } : {}),
          ...(phone ? { phone } : {}),
          ...(favorite ? { favorite: true } : {}),
          ...(tags.length > 0 ? { tags } : {}),
          updatedAt,
        });
        if (pushed) emittedForItem++;
      }

      if (emittedForItem === 0 && !consumedExtraNotes && (noteTexts.length > 0 || customFieldLines.length > 0)) {
        const body = [...noteTexts, ...customFieldLines].join("\n").trim().slice(0, 32 * 1024);
        if (body || rawTitle) {
          attemptedForItem++;
          const title = (rawTitle || body.split("\n")[0] || "Secure Note").slice(0, 200);
          const externalId = buildExchangeExternalId(
            accountId,
            rawItem?.id ?? "",
            [],
            "",
            title,
            ":note",
            fallbackIndex,
            seenIds,
          );
          const pushed = tryPush({
            kind: "note",
            externalId,
            title,
            body,
            ...(favorite ? { favorite: true } : {}),
            ...(tags.length > 0 ? { tags } : {}),
            updatedAt,
          });
          if (pushed) emittedForItem++;
        }
      }

      if (attemptedForItem === 0) {
        skipped++;
      }
    }
  }

  const totalItemsInExport =
    typeof batch?.totalItemsInExport === "number" && Number.isFinite(batch.totalItemsInExport) && batch.totalItemsInExport > 0
      ? Math.floor(batch.totalItemsInExport)
      : fallbackIndex;

  return {
    exporterName,
    items,
    logins,
    cards,
    addresses,
    notes,
    skipped,
    truncated,
    totalItemsInExport,
    unsupportedCounts,
  };
}

export function formatCredentialExchangeSummary(result: {
  exporterName: string;
  added: number;
  updated: number;
  skipped: number;
  truncated: boolean;
  unsupportedCounts: Record<string, number>;
}): string {
  const source = result.exporterName || "Apple Passwords";
  const imported = result.added + result.updated;
  const details: string[] = [];
  if (result.added > 0 && result.updated > 0) {
    details.push(`${result.added} new, ${result.updated} updated`);
  } else if (result.updated > 0 && result.added === 0) {
    details.push(`${result.updated} updated`);
  }
  if (result.skipped > 0) {
    details.push(`${result.skipped} skipped`);
  }
  for (const [kind, count] of Object.entries(result.unsupportedCounts)) {
    if (!Number.isFinite(count) || count <= 0) continue;
    const label = kind === "passkey" ? (count === 1 ? "unsupported passkey" : "unsupported passkeys") : `unsupported ${kind}`;
    details.push(`${count} ${label}`);
  }
  const detailSuffix = details.length > 0 ? ` (${details.join(", ")})` : "";
  const limitSuffix = result.truncated ? ` — limit of ${CREDENTIAL_EXCHANGE_MAX_ITEMS.toLocaleString("en-US")} items reached` : "";
  if (imported === 0) {
    return `${source} export up to date${detailSuffix}${limitSuffix}`;
  }
  return `Imported ${imported} item${imported === 1 ? "" : "s"} from ${source}${detailSuffix}${limitSuffix}`;
}
