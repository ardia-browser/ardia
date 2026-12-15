import { utf8 } from "../bytes.ts";
import type { Controller } from "../controller.ts";
import type { Address, Card, Login, Note, VaultItem } from "../items.ts";
import { parseOrigin } from "../matching.ts";
import { parseTotp } from "../totp.ts";
import { LockedError, StorageError } from "../vault.ts";
import {
  CREDENTIAL_EXCHANGE_MAX_BYTES,
  CREDENTIAL_EXCHANGE_MAX_ITEMS,
  formatApplePasswordsCsv,
  formatCredentialExchangeSummary,
  openApplePasswordsApp as openApplePasswords,
  parseCredentialExchangeBatch,
  parsePasswordsCsv,
} from "./applePasswords.ts";
import type {
  CredentialExchangeHost,
  CredentialExchangeImportResult,
  CredentialExchangeSnapshot,
  ExternalAddress,
  ExternalCard,
  ExternalNote,
  NativeCredentialExchangeBatch,
  PendingCredentialImportSummary,
} from "./applePasswords.ts";
import * as bitwarden from "./bitwarden.ts";
import * as onepassword from "./onepassword.ts";
import * as protonpass from "./protonpass.ts";
import { ProviderLane, asRecord, asString, resolveBinary } from "./runner.ts";
import { PROVIDER_IDS, PROVIDER_NAMES, ProviderError } from "./types.ts";
import type {
  ConnectInput,
  ExternalLogin,
  ImportCsvOptions,
  ProviderDeps,
  ProviderId,
  ProviderStatus,
  SyncOptions,
  SyncSummary,
} from "./types.ts";

export const PROVIDERS_STATE_KEY = "providers.state";
export const PROVIDER_SYNC_EVERY_MS = 5 * 60_000;

const MAX_VAULT_TITLE = 200;
const MAX_VAULT_URLS = 16;
const MAX_VAULT_TEXT = 4096;
const BARE_HOST = /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?)+(?::\d{1,5})?(?:\/[^\s]*)?$/i;

type LedgerEntry = {
  externalId: string;
  itemId: string;
  fingerprint: string;
  remoteUpdatedAt?: string;
  lastSyncedAt: number;
};

type ProviderPersisted = {
  connected: boolean;
  account: string;
  accountRef?: string;
  accountUuid?: string;
  signInAddress?: string;
  server?: string;
  syncEnabled: boolean;
  autoPush: boolean;
  lastSyncAt: number | null;
  lastBwSyncAt?: number | null;
  lastError: string | null;
  warning: string | null;
  csvPath?: string;
  deleteAfterImport?: boolean;
  approvalExpiresAt?: number | null;
  entries: Record<string, LedgerEntry>;
};

type PersistedState = {
  version: 1;
  providers: Record<ProviderId, ProviderPersisted>;
};

const WRITABLE_PROVIDERS = new Set<ProviderId>(["1password", "bitwarden", "protonpass"]);

const BINARY_FOR_PROVIDER: Readonly<Record<ProviderId, "op" | "bw" | "pass-cli" | "open">> = {
  "1password": "op",
  bitwarden: "bw",
  protonpass: "pass-cli",
  "apple-passwords": "open",
};

export function looksWiped(knownCount: number, missingCount: number): boolean {
  return missingCount > 3 && missingCount * 2 > knownCount;
}

function emptyProviderState(): ProviderPersisted {
  return {
    connected: false,
    account: "",
    syncEnabled: false,
    autoPush: false,
    lastSyncAt: null,
    lastError: null,
    warning: null,
    approvalExpiresAt: null,
    entries: {},
  };
}

function emptyPersistedState(): PersistedState {
  return {
    version: 1,
    providers: {
      "1password": emptyProviderState(),
      bitwarden: emptyProviderState(),
      protonpass: emptyProviderState(),
      "apple-passwords": emptyProviderState(),
    },
  };
}

function parseLedgerEntries(raw: unknown): Record<string, LedgerEntry> {
  const out: Record<string, LedgerEntry> = {};
  const record = asRecord(raw);
  if (!record) return out;
  for (const [key, value] of Object.entries(record)) {
    const entry = asRecord(value);
    const externalId = asString(entry?.externalId);
    const itemId = asString(entry?.itemId);
    const fingerprint = asString(entry?.fingerprint);
    const lastSyncedAt = typeof entry?.lastSyncedAt === "number" ? entry.lastSyncedAt : 0;
    if (!externalId || !itemId || !fingerprint || externalId !== key) continue;
    const remoteUpdatedAt = asString(entry?.remoteUpdatedAt);
    out[key] = {
      externalId,
      itemId,
      fingerprint,
      ...(remoteUpdatedAt ? { remoteUpdatedAt } : {}),
      lastSyncedAt,
    };
  }
  return out;
}

function parsePersistedProvider(raw: unknown): ProviderPersisted {
  const base = emptyProviderState();
  const rec = asRecord(raw);
  if (!rec) return base;
  const accountRef = asString(rec.accountRef);
  const accountUuid = asString(rec.accountUuid);
  const signInAddress = asString(rec.signInAddress);
  const server = asString(rec.server);
  const csvPath = asString(rec.csvPath);
  return {
    connected: rec.connected === true,
    account: typeof rec.account === "string" ? rec.account : "",
    ...(accountRef ? { accountRef } : {}),
    ...(accountUuid ? { accountUuid } : {}),
    ...(signInAddress ? { signInAddress } : {}),
    ...(server ? { server } : {}),
    syncEnabled: rec.syncEnabled === true,
    autoPush: rec.autoPush === true,
    lastSyncAt: typeof rec.lastSyncAt === "number" ? rec.lastSyncAt : null,
    lastBwSyncAt: typeof rec.lastBwSyncAt === "number" ? rec.lastBwSyncAt : null,
    lastError: typeof rec.lastError === "string" ? rec.lastError : null,
    warning: typeof rec.warning === "string" ? rec.warning : null,
    ...(csvPath ? { csvPath } : {}),
    ...(rec.deleteAfterImport === true ? { deleteAfterImport: true } : {}),
    approvalExpiresAt: typeof rec.approvalExpiresAt === "number" ? rec.approvalExpiresAt : null,
    entries: parseLedgerEntries(rec.entries),
  };
}

function parsePersistedState(raw: unknown): PersistedState {
  const state = emptyPersistedState();
  const root = asRecord(raw);
  const providers = asRecord(root?.providers);
  if (!providers) return state;
  for (const id of PROVIDER_IDS) {
    state.providers[id] = parsePersistedProvider(providers[id]);
  }
  return state;
}

function normalizeVaultUrls(rawUrls: readonly string[]): string[] {
  const out: string[] = [];
  for (const raw of rawUrls) {
    const trimmed = raw.trim();
    if (!trimmed) continue;
    let candidate = trimmed;
    if (!parseOrigin(candidate) && BARE_HOST.test(candidate)) {
      candidate = `https://${candidate}`;
    }
    if (!parseOrigin(candidate)) continue;
    if (!out.includes(candidate)) out.push(candidate);
    if (out.length >= MAX_VAULT_URLS) break;
  }
  return out;
}

function validVaultTotp(raw: string | undefined): string | undefined {
  if (!raw) return undefined;
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 2048) return undefined;
  try {
    parseTotp(trimmed, true);
    return trimmed;
  } catch {
    return undefined;
  }
}

function toCloudLogin(ext: ExternalLogin, now: number, lastUsedAt?: number): Login {
  const urls = normalizeVaultUrls(ext.urls);
  const fallbackTitle = urls[0] ? (parseOrigin(urls[0])?.host ?? "Untitled Login") : ext.username || "Untitled Login";
  const title = (ext.title.trim() || fallbackTitle).slice(0, MAX_VAULT_TITLE);
  const username = ext.username.slice(0, MAX_VAULT_TEXT);
  const password = ext.password.slice(0, MAX_VAULT_TEXT);
  const notes = ext.notes ? ext.notes.slice(0, MAX_VAULT_TEXT) : undefined;
  const totp = validVaultTotp(ext.totp);
  const match = ext.match === "site" ? "site" : undefined;
  const updatedAt = Number.isFinite(ext.updatedAt) && ext.updatedAt > 0 ? ext.updatedAt : now;
  return {
    title,
    username,
    password,
    urls,
    updatedAt,
    ...(match ? { match } : {}),
    ...(totp ? { totp } : {}),
    ...(notes ? { notes } : {}),
    ...(lastUsedAt !== undefined ? { lastUsedAt } : {}),
  };
}

function canonicalOrigins(urls: readonly string[]): string[] {
  const out: string[] = [];
  for (const url of urls) {
    const parsed = parseOrigin(url);
    if (parsed && !out.includes(parsed.origin)) out.push(parsed.origin);
  }
  return out;
}

function matchesCanonicalLogin(a: Pick<Login, "title" | "username" | "urls">, b: Pick<Login, "title" | "username" | "urls">): boolean {
  const userA = a.username.trim().toLowerCase();
  const userB = b.username.trim().toLowerCase();
  if (userA !== userB) return false;
  const originsA = canonicalOrigins(a.urls);
  const originsB = canonicalOrigins(b.urls);
  if (originsA.length > 0 && originsB.length > 0) {
    return originsA.some((origin) => originsB.includes(origin));
  }
  return originsA.length === 0 && originsB.length === 0 && userA.length > 0 && a.title.trim().toLowerCase() === b.title.trim().toLowerCase();
}

function hexOf(bytes: Uint8Array): string {
  let out = "";
  for (const byte of bytes) out += byte.toString(16).padStart(2, "0");
  return out;
}

const FINGERPRINT_KEY = utf8("ardia-cloud-vault-provider-fingerprint-v1");

export class IntegrationManager {
  private deps: ProviderDeps;
  private state: PersistedState = emptyPersistedState();
  private installed: Record<ProviderId, boolean> = {
    "1password": false,
    bitwarden: false,
    protonpass: false,
    "apple-passwords": false,
  };
  private lane = new ProviderLane();
  private listeners = new Set<() => void>();
  private stopAppleWatch: (() => void) | null = null;
  private started = false;

  constructor(deps: ProviderDeps) {
    this.deps = deps;
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private emit(): void {
    for (const listener of this.listeners) {
      try {
        listener();
      } catch {}
    }
  }

  private async persist(): Promise<void> {
    await this.deps.storage.set(PROVIDERS_STATE_KEY, this.state);
  }

  private assertUnlocked(expectedEpoch: number): void {
    if (!this.deps.controller.unlockedNow() || this.deps.controller.epoch !== expectedEpoch || !this.deps.controller.vault) {
      throw new LockedError("Cloud Vault locked or switched accounts before provider sync finished");
    }
  }

  private async sha256Hex(input: string): Promise<string> {
    if (this.deps.sha256Hex) return this.deps.sha256Hex(input);
    const bytes = utf8(input);
    if (globalThis.crypto?.subtle) {
      const digest = await globalThis.crypto.subtle.digest("SHA-256", bytes.buffer as ArrayBuffer);
      return hexOf(new Uint8Array(digest));
    }
    const mac = await this.deps.controller.deps.backend.hmac("SHA-256", FINGERPRINT_KEY, bytes);
    return hexOf(mac);
  }

  private async fingerprintOf(login: Pick<Login, "title" | "username" | "password" | "urls" | "notes" | "totp" | "match">): Promise<string> {
    const normalized = {
      title: login.title,
      username: login.username,
      password: login.password,
      urls: [...login.urls].sort(),
      notes: login.notes ?? "",
      totp: login.totp ?? "",
      match: login.match ?? "",
    };
    return this.sha256Hex(JSON.stringify(normalized));
  }

  async start(): Promise<void> {
    this.state = parsePersistedState(await this.deps.storage.get(PROVIDERS_STATE_KEY));
    await this.detect();
    const apple = this.state.providers["apple-passwords"];
    if (apple.connected && apple.syncEnabled && apple.csvPath && !apple.deleteAfterImport) {
      await this.startAppleWatcher(apple.csvPath);
    }
    this.started = true;
    this.emit();
  }

  dispose(): void {
    this.stopAppleWatcher();
  }

  private stopAppleWatcher(): void {
    if (this.stopAppleWatch) {
      try {
        this.stopAppleWatch();
      } catch {}
      this.stopAppleWatch = null;
    }
  }

  private async startAppleWatcher(csvPath: string): Promise<void> {
    this.stopAppleWatcher();
    if (!this.deps.fs.watch) return;
    if (!(await this.deps.fs.exists(csvPath))) return;
    this.stopAppleWatch = await this.deps.fs.watch(csvPath, () => {
      void this.syncProvider("apple-passwords", { interactive: false }).catch(() => {});
    });
  }

  status(id: ProviderId): ProviderStatus {
    const persisted = this.state.providers[id];
    return {
      id,
      name: PROVIDER_NAMES[id],
      installed: this.installed[id],
      connected: persisted.connected,
      account: persisted.account,
      ...(persisted.server ? { server: persisted.server } : {}),
      syncEnabled: persisted.syncEnabled,
      autoPush: persisted.autoPush,
      itemCount: Object.keys(persisted.entries).length,
      lastSyncAt: persisted.lastSyncAt,
      lastError: persisted.lastError,
      warning: persisted.warning,
      ...(persisted.csvPath ? { csvPath: persisted.csvPath } : {}),
      ...(id === "1password" ? { approvalExpiresAt: persisted.approvalExpiresAt ?? null } : {}),
    };
  }

  statuses(): ProviderStatus[] {
    return PROVIDER_IDS.map((id) => this.status(id));
  }

  async detect(): Promise<Record<ProviderId, boolean>> {
    const checks = await Promise.all(
      PROVIDER_IDS.map(async (id): Promise<[ProviderId, boolean]> => {
        const binary = BINARY_FOR_PROVIDER[id];
        const found = (await resolveBinary(binary, this.deps.fs, this.deps.homeDir)) !== null;
        return [id, found];
      }),
    );
    let changed = false;
    for (const [id, found] of checks) {
      if (this.installed[id] !== found) {
        this.installed[id] = found;
        changed = true;
      }
    }
    if (changed && this.started) this.emit();
    return { ...this.installed };
  }

  async configure(
    id: ProviderId,
    options: { syncEnabled?: boolean; autoPush?: boolean; server?: string; csvPath?: string; deleteAfterImport?: boolean },
  ): Promise<ProviderStatus> {
    return this.lane.enqueue(id, async () => {
      const persisted = this.state.providers[id];
      if (id === "bitwarden" && options.server !== undefined) {
        const configured = await bitwarden.configureServer(this.deps, options.server);
        persisted.server = configured;
      }
      if (options.syncEnabled !== undefined) persisted.syncEnabled = options.syncEnabled;
      if (options.autoPush !== undefined && WRITABLE_PROVIDERS.has(id)) persisted.autoPush = options.autoPush;
      if (id === "apple-passwords") {
        if (options.csvPath !== undefined) persisted.csvPath = options.csvPath || undefined;
        if (options.deleteAfterImport !== undefined) persisted.deleteAfterImport = options.deleteAfterImport;
        if (persisted.connected && persisted.syncEnabled && persisted.csvPath && !persisted.deleteAfterImport) {
          await this.startAppleWatcher(persisted.csvPath);
        } else {
          this.stopAppleWatcher();
        }
      }
      await this.persist();
      this.emit();
      return this.status(id);
    });
  }

  async connect(id: ProviderId, input: ConnectInput = {}): Promise<ProviderStatus> {
    return this.lane.enqueue(id, async () => {
      const persisted = this.state.providers[id];
      persisted.lastError = null;
      try {
        if (id === "1password") {
          const result = await onepassword.connect(this.deps, input.account);
          this.installed["1password"] = true;
          persisted.connected = true;
          persisted.account = result.account;
          persisted.accountRef = result.accountRef;
          if (result.accountUuid) persisted.accountUuid = result.accountUuid;
          if (result.signInAddress) persisted.signInAddress = result.signInAddress;
          persisted.approvalExpiresAt = result.approvalExpiresAt;
          if (input.syncEnabled !== undefined) persisted.syncEnabled = input.syncEnabled;
          if (input.autoPush !== undefined) persisted.autoPush = input.autoPush;
        } else if (id === "bitwarden") {
          if (input.method === "unlock") {
            await bitwarden.unlock(this.deps, input.masterPassword ?? "");
          } else if (input.method === "apiKey") {
            await bitwarden.login(this.deps, {
              method: "apiKey",
              clientId: input.clientId ?? "",
              clientSecret: input.clientSecret ?? "",
              masterPassword: input.masterPassword ?? "",
              server: input.server,
            });
          } else {
            await bitwarden.login(this.deps, {
              method: "password",
              email: input.email ?? "",
              masterPassword: input.masterPassword ?? "",
              twoStepMethod: input.twoStepMethod,
              code: input.code,
              server: input.server,
            });
          }
          const st = await bitwarden.status(this.deps);
          this.installed.bitwarden = true;
          persisted.connected = st.state === "unlocked";
          persisted.account = st.account || input.email || "";
          persisted.server = st.server;
          if (input.syncEnabled !== undefined) persisted.syncEnabled = input.syncEnabled;
          if (input.autoPush !== undefined) persisted.autoPush = input.autoPush;
        } else if (id === "protonpass") {
          if (input.method === "browser") {
            await protonpass.loginBrowser(this.deps, input.extraPassword);
          } else if (input.token) {
            await protonpass.loginToken(this.deps, input.token, input.extraPassword);
          }
          const info = await protonpass.info(this.deps);
          if (!info.connected) {
            throw new ProviderError(info.problem ?? "signedOut", "Proton Pass is not signed in");
          }
          this.installed.protonpass = true;
          persisted.connected = true;
          persisted.account = info.account;
          if (input.syncEnabled !== undefined) persisted.syncEnabled = input.syncEnabled;
          if (input.autoPush !== undefined) persisted.autoPush = input.autoPush;
        } else {
          if (input.csvPath) {
            const exists = await this.deps.fs.exists(input.csvPath);
            if (!exists) throw new ProviderError("notFound", `CSV file not found: ${input.csvPath}`);
            persisted.csvPath = input.csvPath;
          }
          if (input.deleteAfterImport !== undefined) persisted.deleteAfterImport = input.deleteAfterImport;
          if (input.syncEnabled !== undefined) persisted.syncEnabled = input.syncEnabled;
          persisted.connected = true;
          persisted.account = persisted.csvPath ?? "CSV Import";
          const csvText = input.csvText ?? (persisted.csvPath ? await this.deps.fs.readText(persisted.csvPath) : null);
          if (csvText !== null && this.deps.controller.unlockedNow()) {
            await this.reconcileAppleCsvUnlocked(csvText, {
              csvPath: persisted.csvPath,
              deleteAfterImport: persisted.deleteAfterImport,
            });
          }
          if (persisted.syncEnabled && persisted.csvPath && !persisted.deleteAfterImport) {
            await this.startAppleWatcher(persisted.csvPath);
          } else {
            this.stopAppleWatcher();
          }
        }
        await this.persist();
        this.emit();
        return this.status(id);
      } catch (error) {
        persisted.lastError = error instanceof Error ? error.message : String(error);
        await this.persist();
        this.emit();
        throw error;
      }
    });
  }

  async disconnect(id: ProviderId): Promise<ProviderStatus> {
    return this.lane.enqueue(id, async () => {
      const persisted = this.state.providers[id];
      try {
        if (id === "1password" && persisted.connected) {
          await onepassword.signOut(this.deps, persisted.accountRef).catch(() => {});
        } else if (id === "bitwarden") {
          await bitwarden.logout(this.deps).catch(async () => {
            await this.deps.secrets.remove(bitwarden.BW_SESSION_SECRET_KEY);
          });
        } else if (id === "protonpass" && persisted.connected) {
          await protonpass.logout(this.deps).catch(() => {});
        } else if (id === "apple-passwords") {
          this.stopAppleWatcher();
        }
      } finally {
        persisted.connected = false;
        persisted.syncEnabled = false;
        persisted.autoPush = false;
        persisted.account = "";
        persisted.accountRef = undefined;
        persisted.accountUuid = undefined;
        persisted.signInAddress = undefined;
        persisted.approvalExpiresAt = null;
        persisted.csvPath = undefined;
        persisted.deleteAfterImport = undefined;
        persisted.lastError = null;
        persisted.warning = null;
      }
      await this.persist();
      this.emit();
      return this.status(id);
    });
  }

  private async reconcileLogins(
    id: ProviderId,
    incoming: readonly ExternalLogin[],
    options: {
      epoch: number;
      unchangedIds?: ReadonlySet<string>;
      allowRemove: boolean;
      pushLocal: boolean;
      preSkipped?: number;
    },
  ): Promise<SyncSummary> {
    this.assertUnlocked(options.epoch);
    const vault = this.deps.controller.vault!;
    const persisted = this.state.providers[id];
    const now = this.deps.now();
    const unchangedIds = options.unchangedIds ?? new Set<string>();
    const seenExternal = new Set<string>(unchangedIds);
    const claimedItemIds = new Set<string>();
    for (const unchangedId of unchangedIds) {
      const existingEntry = persisted.entries[unchangedId];
      if (existingEntry) claimedItemIds.add(existingEntry.itemId);
    }

    let added = 0;
    let updated = 0;
    let removed = 0;
    let skipped = (options.preSkipped ?? 0) + unchangedIds.size;
    let pushed = 0;
    let warning: string | null = null;
    let mutatedVault = false;

    const currentLogins = (): VaultItem[] => vault.list().filter((item) => item.kind === "login");

    for (const ext of incoming) {
      this.assertUnlocked(options.epoch);
      seenExternal.add(ext.externalId);
      const adapted = toCloudLogin(ext, now);
      const remoteFp = await this.fingerprintOf(adapted);
      const existingEntry = persisted.entries[ext.externalId];
      const mappedItem = existingEntry ? vault.items.get(existingEntry.itemId) : undefined;

      if (existingEntry && mappedItem && mappedItem.kind === "login") {
        claimedItemIds.add(mappedItem.id);
        const localLogin = mappedItem.data as Login;
        const localFp = await this.fingerprintOf(localLogin);
        if (remoteFp === localFp) {
          persisted.entries[ext.externalId] = {
            ...existingEntry,
            fingerprint: remoteFp,
            ...(ext.remoteUpdatedAt ? { remoteUpdatedAt: ext.remoteUpdatedAt } : {}),
            lastSyncedAt: now,
          };
          skipped++;
          continue;
        }
        const remoteChanged = remoteFp !== existingEntry.fingerprint;
        const localChanged = localFp !== existingEntry.fingerprint;
        if (remoteChanged && !localChanged) {
          this.assertUnlocked(options.epoch);
          await vault.save("login", toCloudLogin(ext, now, localLogin.lastUsedAt), mappedItem.id, false);
          mutatedVault = true;
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: mappedItem.id,
            fingerprint: remoteFp,
            ...(ext.remoteUpdatedAt ? { remoteUpdatedAt: ext.remoteUpdatedAt } : {}),
            lastSyncedAt: now,
          };
          updated++;
        } else if (!remoteChanged && localChanged) {
          if (options.pushLocal && id === "bitwarden") {
            this.assertUnlocked(options.epoch);
            const edited = await bitwarden.editLogin(this.deps, ext.externalId, {
              title: localLogin.title,
              username: localLogin.username,
              password: localLogin.password,
              urls: localLogin.urls,
              notes: localLogin.notes,
              totp: localLogin.totp ?? null,
            });
            this.assertUnlocked(options.epoch);
            persisted.entries[ext.externalId] = {
              externalId: ext.externalId,
              itemId: mappedItem.id,
              fingerprint: localFp,
              ...(edited.remoteUpdatedAt ? { remoteUpdatedAt: edited.remoteUpdatedAt } : {}),
              lastSyncedAt: now,
            };
            pushed++;
          } else {
            skipped++;
          }
        } else if (adapted.updatedAt > localLogin.updatedAt) {
          this.assertUnlocked(options.epoch);
          await vault.save("login", toCloudLogin(ext, now, localLogin.lastUsedAt), mappedItem.id, false);
          mutatedVault = true;
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: mappedItem.id,
            fingerprint: remoteFp,
            ...(ext.remoteUpdatedAt ? { remoteUpdatedAt: ext.remoteUpdatedAt } : {}),
            lastSyncedAt: now,
          };
          updated++;
        } else {
          skipped++;
        }
        continue;
      }

      const dedupMatch = currentLogins().find(
        (candidate) => !claimedItemIds.has(candidate.id) && matchesCanonicalLogin(candidate.data as Login, adapted),
      );
      if (dedupMatch) {
        claimedItemIds.add(dedupMatch.id);
        const localLogin = dedupMatch.data as Login;
        const localFp = await this.fingerprintOf(localLogin);
        if (localFp === remoteFp) {
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: dedupMatch.id,
            fingerprint: remoteFp,
            ...(ext.remoteUpdatedAt ? { remoteUpdatedAt: ext.remoteUpdatedAt } : {}),
            lastSyncedAt: now,
          };
          skipped++;
        } else {
          this.assertUnlocked(options.epoch);
          await vault.save("login", toCloudLogin(ext, now, localLogin.lastUsedAt), dedupMatch.id, false);
          mutatedVault = true;
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: dedupMatch.id,
            fingerprint: remoteFp,
            ...(ext.remoteUpdatedAt ? { remoteUpdatedAt: ext.remoteUpdatedAt } : {}),
            lastSyncedAt: now,
          };
          updated++;
        }
        continue;
      }

      this.assertUnlocked(options.epoch);
      const saved = await vault.save("login", adapted, undefined, false);
      mutatedVault = true;
      claimedItemIds.add(saved.id);
      persisted.entries[ext.externalId] = {
        externalId: ext.externalId,
        itemId: saved.id,
        fingerprint: remoteFp,
        ...(ext.remoteUpdatedAt ? { remoteUpdatedAt: ext.remoteUpdatedAt } : {}),
        lastSyncedAt: now,
      };
      added++;
    }

    const knownEntries = Object.values(persisted.entries);
    const missingEntries = knownEntries.filter((entry) => !seenExternal.has(entry.externalId));
    if (options.allowRemove && missingEntries.length > 0) {
      if (looksWiped(knownEntries.length, missingEntries.length)) {
        warning = `Refused to delete ${missingEntries.length} of ${knownEntries.length} logins from ${PROVIDER_NAMES[id]} because more than half disappeared at once.`;
      } else {
        for (const missing of missingEntries) {
          this.assertUnlocked(options.epoch);
          if (vault.items.has(missing.itemId)) {
            await vault.remove(missing.itemId);
            mutatedVault = true;
            removed++;
          }
          delete persisted.entries[missing.externalId];
        }
      }
    }

    if (options.pushLocal && WRITABLE_PROVIDERS.has(id)) {
      const mappedItemIds = new Set(Object.values(persisted.entries).map((entry) => entry.itemId));
      for (const item of currentLogins()) {
        if (mappedItemIds.has(item.id)) continue;
        const login = item.data as Login;
        if (!login.urls.length) continue;
        this.assertUnlocked(options.epoch);
        const created = await this.pushLoginToProvider(id, login, persisted);
        this.assertUnlocked(options.epoch);
        const fp = await this.fingerprintOf(login);
        persisted.entries[created.externalId] = {
          externalId: created.externalId,
          itemId: item.id,
          fingerprint: fp,
          ...(created.remoteUpdatedAt ? { remoteUpdatedAt: created.remoteUpdatedAt } : {}),
          lastSyncedAt: now,
        };
        mappedItemIds.add(item.id);
        pushed++;
      }
    }

    this.assertUnlocked(options.epoch);
    persisted.lastSyncAt = now;
    persisted.lastError = null;
    persisted.warning = warning;
    await this.persist();
    if (mutatedVault) {
      await this.deps.controller.syncQuietly();
      this.deps.controller.changed();
    }
    this.emit();
    return { provider: id, added, updated, removed, skipped, pushed, warning };
  }

  private async pushLoginToProvider(id: ProviderId, login: Login, persisted: ProviderPersisted): Promise<ExternalLogin> {
    const payload = {
      title: login.title,
      username: login.username,
      password: login.password,
      urls: login.urls,
      notes: login.notes,
      totp: login.totp,
    };
    if (id === "1password") {
      return onepassword.createLogin(this.deps, payload, { account: persisted.accountRef });
    }
    if (id === "bitwarden") {
      return bitwarden.createLogin(this.deps, payload);
    }
    if (id === "protonpass") {
      return protonpass.createLogin(this.deps, payload);
    }
    throw new ProviderError("failed", `${PROVIDER_NAMES[id]} does not support auto-push`);
  }

  private async reconcileAppleCsvUnlocked(csvText: string, options: ImportCsvOptions = {}): Promise<SyncSummary> {
    const epoch = this.deps.controller.epoch;
    this.assertUnlocked(epoch);
    const persisted = this.state.providers["apple-passwords"];
    const parsed = parsePasswordsCsv(csvText, this.deps.now());
    const summary = await this.reconcileLogins("apple-passwords", parsed.logins, {
      epoch,
      allowRemove: options.pruneMissing === true,
      pushLocal: false,
      preSkipped: parsed.skipped,
    });
    if (options.csvPath) persisted.csvPath = options.csvPath;
    if (options.deleteAfterImport !== undefined) persisted.deleteAfterImport = options.deleteAfterImport;
    persisted.connected = true;
    persisted.account = persisted.csvPath ?? persisted.account ?? "CSV Import";
    await this.persist();
    if (options.deleteAfterImport && options.csvPath && this.deps.fs.remove) {
      this.stopAppleWatcher();
      await this.deps.fs.remove(options.csvPath);
    }
    this.emit();
    return summary;
  }

  async importAppleCsv(csvText: string, options: ImportCsvOptions = {}): Promise<SyncSummary> {
    return this.lane.enqueue("apple-passwords", async () => this.reconcileAppleCsvUnlocked(csvText, options));
  }

  private async fingerprintCard(card: Pick<Card, "title" | "holder" | "number" | "expiry" | "code" | "notes">): Promise<string> {
    return this.sha256Hex(
      JSON.stringify({
        kind: "card",
        title: card.title,
        holder: card.holder,
        number: card.number,
        expiry: card.expiry,
        code: card.code,
        notes: card.notes ?? "",
      }),
    );
  }

  private async fingerprintAddress(
    address: Pick<Address, "title" | "name" | "line1" | "line2" | "city" | "region" | "postcode" | "country" | "email" | "phone">,
  ): Promise<string> {
    return this.sha256Hex(
      JSON.stringify({
        kind: "address",
        title: address.title,
        name: address.name,
        line1: address.line1,
        line2: address.line2 ?? "",
        city: address.city,
        region: address.region,
        postcode: address.postcode,
        country: address.country,
        email: address.email ?? "",
        phone: address.phone ?? "",
      }),
    );
  }

  private async fingerprintNote(note: Pick<Note, "title" | "body">): Promise<string> {
    return this.sha256Hex(
      JSON.stringify({
        kind: "note",
        title: note.title,
        body: note.body,
      }),
    );
  }

  async importCredentialExchangeBatch(
    batch: NativeCredentialExchangeBatch,
    options: { maxItems?: number } = {},
  ): Promise<CredentialExchangeImportResult> {
    return this.lane.enqueue("apple-passwords", async () => {
      const epoch = this.deps.controller.epoch;
      this.assertUnlocked(epoch);
      const vault = this.deps.controller.vault!;
      const persisted = this.state.providers["apple-passwords"];
      const now = this.deps.now();
      const maxItems =
        typeof options.maxItems === "number" && Number.isFinite(options.maxItems) && options.maxItems > 0
          ? Math.floor(options.maxItems)
          : CREDENTIAL_EXCHANGE_MAX_ITEMS;

      const parsed = parseCredentialExchangeBatch(batch, { maxItems }, now);
      let added = 0;
      let updated = 0;
      let skipped = parsed.skipped;
      let truncated = parsed.truncated;
      let mutatedVault = false;
      const claimedItemIds = new Set<string>();

      const canAddAnother = (): boolean => vault.list().length < maxItems;

      const saveSafely = async (
        kind: "login" | "card" | "address" | "note",
        payload: Login | Card | Address | Note,
        existingId?: string,
      ): Promise<VaultItem | null> => {
        this.assertUnlocked(epoch);
        if (!existingId && !canAddAnother()) {
          truncated = true;
          skipped++;
          return null;
        }
        try {
          const saved = await vault.save(kind, payload, existingId, false);
          mutatedVault = true;
          return saved;
        } catch (error) {
          if (error instanceof StorageError) {
            truncated = true;
            skipped++;
            return null;
          }
          throw error;
        }
      };

      const currentByKind = (kind: "login" | "card" | "address" | "note"): VaultItem[] =>
        vault.list().filter((item) => item.kind === kind);

      for (const ext of parsed.logins) {
        this.assertUnlocked(epoch);
        const adapted = toCloudLogin(ext, now);
        const remoteFp = await this.fingerprintOf(adapted);
        const existingEntry = persisted.entries[ext.externalId];
        const mappedItem = existingEntry ? vault.items.get(existingEntry.itemId) : undefined;
        const match =
          existingEntry && mappedItem && mappedItem.kind === "login"
            ? mappedItem
            : currentByKind("login").find(
                (candidate) => !claimedItemIds.has(candidate.id) && matchesCanonicalLogin(candidate.data as Login, adapted),
              );

        if (match) {
          claimedItemIds.add(match.id);
          const localLogin = match.data as Login;
          const localFp = await this.fingerprintOf(localLogin);
          if (localFp === remoteFp) {
            persisted.entries[ext.externalId] = {
              externalId: ext.externalId,
              itemId: match.id,
              fingerprint: remoteFp,
              lastSyncedAt: now,
            };
            skipped++;
          } else {
            const saved = await saveSafely("login", toCloudLogin(ext, now, localLogin.lastUsedAt), match.id);
            if (saved) {
              persisted.entries[ext.externalId] = {
                externalId: ext.externalId,
                itemId: saved.id,
                fingerprint: remoteFp,
                lastSyncedAt: now,
              };
              updated++;
            }
          }
          continue;
        }

        const saved = await saveSafely("login", adapted);
        if (saved) {
          claimedItemIds.add(saved.id);
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: saved.id,
            fingerprint: remoteFp,
            lastSyncedAt: now,
          };
          added++;
        }
      }

      const toCloudCard = (ext: ExternalCard): Card => ({
        title: ext.title.slice(0, MAX_VAULT_TITLE),
        holder: ext.holder.slice(0, MAX_VAULT_TITLE),
        number: ext.number,
        expiry: ext.expiry,
        code: ext.code.slice(0, 4),
        ...(ext.notes ? { notes: ext.notes.slice(0, MAX_VAULT_TEXT) } : {}),
        updatedAt: ext.updatedAt,
      });

      for (const ext of parsed.cards) {
        this.assertUnlocked(epoch);
        const adapted = toCloudCard(ext);
        const remoteFp = await this.fingerprintCard(adapted);
        const existingEntry = persisted.entries[ext.externalId];
        const mappedItem = existingEntry ? vault.items.get(existingEntry.itemId) : undefined;
        const match =
          existingEntry && mappedItem && mappedItem.kind === "card"
            ? mappedItem
            : currentByKind("card").find((candidate) => {
                if (claimedItemIds.has(candidate.id)) return false;
                const local = candidate.data as Card;
                return local.number === adapted.number && local.expiry === adapted.expiry;
              });

        if (match) {
          claimedItemIds.add(match.id);
          const localFp = await this.fingerprintCard(match.data as Card);
          if (localFp === remoteFp) {
            persisted.entries[ext.externalId] = {
              externalId: ext.externalId,
              itemId: match.id,
              fingerprint: remoteFp,
              lastSyncedAt: now,
            };
            skipped++;
          } else {
            const saved = await saveSafely("card", adapted, match.id);
            if (saved) {
              persisted.entries[ext.externalId] = {
                externalId: ext.externalId,
                itemId: saved.id,
                fingerprint: remoteFp,
                lastSyncedAt: now,
              };
              updated++;
            }
          }
          continue;
        }

        const saved = await saveSafely("card", adapted);
        if (saved) {
          claimedItemIds.add(saved.id);
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: saved.id,
            fingerprint: remoteFp,
            lastSyncedAt: now,
          };
          added++;
        }
      }

      const toCloudAddress = (ext: ExternalAddress): Address => ({
        title: ext.title.slice(0, MAX_VAULT_TITLE),
        name: ext.name.slice(0, MAX_VAULT_TITLE),
        line1: ext.line1.slice(0, MAX_VAULT_TITLE),
        ...(ext.line2 ? { line2: ext.line2.slice(0, MAX_VAULT_TITLE) } : {}),
        city: ext.city.slice(0, MAX_VAULT_TITLE),
        region: ext.region.slice(0, MAX_VAULT_TITLE),
        postcode: ext.postcode.slice(0, 32),
        country: ext.country.slice(0, 64),
        ...(ext.email ? { email: ext.email.slice(0, 320) } : {}),
        ...(ext.phone ? { phone: ext.phone.slice(0, 64) } : {}),
        updatedAt: ext.updatedAt,
      });

      for (const ext of parsed.addresses) {
        this.assertUnlocked(epoch);
        const adapted = toCloudAddress(ext);
        const remoteFp = await this.fingerprintAddress(adapted);
        const existingEntry = persisted.entries[ext.externalId];
        const mappedItem = existingEntry ? vault.items.get(existingEntry.itemId) : undefined;
        const match =
          existingEntry && mappedItem && mappedItem.kind === "address"
            ? mappedItem
            : currentByKind("address").find((candidate) => {
                if (claimedItemIds.has(candidate.id)) return false;
                const local = candidate.data as Address;
                return (
                  local.title.trim().toLowerCase() === adapted.title.trim().toLowerCase() &&
                  local.line1.trim().toLowerCase() === adapted.line1.trim().toLowerCase() &&
                  local.postcode.trim().toLowerCase() === adapted.postcode.trim().toLowerCase()
                );
              });

        if (match) {
          claimedItemIds.add(match.id);
          const localFp = await this.fingerprintAddress(match.data as Address);
          if (localFp === remoteFp) {
            persisted.entries[ext.externalId] = {
              externalId: ext.externalId,
              itemId: match.id,
              fingerprint: remoteFp,
              lastSyncedAt: now,
            };
            skipped++;
          } else {
            const saved = await saveSafely("address", adapted, match.id);
            if (saved) {
              persisted.entries[ext.externalId] = {
                externalId: ext.externalId,
                itemId: saved.id,
                fingerprint: remoteFp,
                lastSyncedAt: now,
              };
              updated++;
            }
          }
          continue;
        }

        const saved = await saveSafely("address", adapted);
        if (saved) {
          claimedItemIds.add(saved.id);
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: saved.id,
            fingerprint: remoteFp,
            lastSyncedAt: now,
          };
          added++;
        }
      }

      const toCloudNote = (ext: ExternalNote): Note => ({
        title: ext.title.slice(0, MAX_VAULT_TITLE),
        body: ext.body.slice(0, 32 * 1024),
        updatedAt: ext.updatedAt,
      });

      for (const ext of parsed.notes) {
        this.assertUnlocked(epoch);
        const adapted = toCloudNote(ext);
        const remoteFp = await this.fingerprintNote(adapted);
        const existingEntry = persisted.entries[ext.externalId];
        const mappedItem = existingEntry ? vault.items.get(existingEntry.itemId) : undefined;
        const match =
          existingEntry && mappedItem && mappedItem.kind === "note"
            ? mappedItem
            : currentByKind("note").find((candidate) => {
                if (claimedItemIds.has(candidate.id)) return false;
                const local = candidate.data as Note;
                return local.title.trim().toLowerCase() === adapted.title.trim().toLowerCase();
              });

        if (match) {
          claimedItemIds.add(match.id);
          const localFp = await this.fingerprintNote(match.data as Note);
          if (localFp === remoteFp) {
            persisted.entries[ext.externalId] = {
              externalId: ext.externalId,
              itemId: match.id,
              fingerprint: remoteFp,
              lastSyncedAt: now,
            };
            skipped++;
          } else {
            const saved = await saveSafely("note", adapted, match.id);
            if (saved) {
              persisted.entries[ext.externalId] = {
                externalId: ext.externalId,
                itemId: saved.id,
                fingerprint: remoteFp,
                lastSyncedAt: now,
              };
              updated++;
            }
          }
          continue;
        }

        const saved = await saveSafely("note", adapted);
        if (saved) {
          claimedItemIds.add(saved.id);
          persisted.entries[ext.externalId] = {
            externalId: ext.externalId,
            itemId: saved.id,
            fingerprint: remoteFp,
            lastSyncedAt: now,
          };
          added++;
        }
      }

      this.assertUnlocked(epoch);
      persisted.lastSyncAt = now;
      persisted.lastError = null;
      persisted.connected = true;
      if (!persisted.account || persisted.account === "CSV Import") {
        persisted.account = parsed.exporterName;
      }
      await this.persist();
      if (mutatedVault) {
        await this.deps.controller.syncQuietly();
        this.deps.controller.changed();
      }
      this.emit();

      const summaryText = formatCredentialExchangeSummary({
        exporterName: parsed.exporterName,
        added,
        updated,
        skipped,
        truncated,
        unsupportedCounts: parsed.unsupportedCounts,
      });

      return {
        batchId: batch.id,
        exporterName: parsed.exporterName,
        imported: added + updated,
        added,
        updated,
        skipped,
        truncated,
        totalItemsInExport: parsed.totalItemsInExport,
        unsupportedCounts: parsed.unsupportedCounts,
        completedAt: now,
        summaryText,
        error: null,
      };
    });
  }

  exportAppleCsv(): string {
    if (!this.deps.controller.unlockedNow() || !this.deps.controller.vault) {
      throw new LockedError("Unlock Cloud Vault before exporting logins");
    }
    const logins = this.deps.controller.vault
      .list()
      .filter((item) => item.kind === "login")
      .map((item) => item.data as Login);
    return formatApplePasswordsCsv(logins);
  }

  async openApplePasswordsApp(): Promise<void> {
    await openApplePasswords(this.deps);
  }

  async syncProvider(id: ProviderId, options: SyncOptions = {}): Promise<SyncSummary> {
    return this.lane.enqueue(id, async () => {
      const epoch = this.deps.controller.epoch;
      this.assertUnlocked(epoch);
      const persisted = this.state.providers[id];
      const pushLocal = options.pushLocal ?? persisted.autoPush;
      try {
        if (id === "1password") {
          const vault = this.deps.controller.vault!;
          const knownUpdatedAt = new Map<string, string>();
          for (const entry of Object.values(persisted.entries)) {
            if (entry.remoteUpdatedAt && vault.items.has(entry.itemId)) {
              knownUpdatedAt.set(entry.externalId, entry.remoteUpdatedAt);
            }
          }
          const listed = await onepassword.listLogins(this.deps, {
            account: persisted.accountRef,
            knownUpdatedAt,
            interactive: options.interactive ?? true,
            approvalExpiresAt: persisted.approvalExpiresAt,
          });
          this.assertUnlocked(epoch);
          if (options.interactive !== false) {
            persisted.approvalExpiresAt = this.deps.now() + onepassword.APPROVAL_MS;
          }
          return await this.reconcileLogins(id, listed.items, {
            epoch,
            unchangedIds: new Set(listed.unchangedIds),
            allowRemove: options.allowRemove ?? true,
            pushLocal,
          });
        }
        if (id === "bitwarden") {
          const listed = await bitwarden.listLogins(this.deps, {
            lastBwSyncAt: persisted.lastBwSyncAt ?? null,
            forceSync: options.force ?? false,
          });
          this.assertUnlocked(epoch);
          persisted.lastBwSyncAt = listed.syncedAt;
          return await this.reconcileLogins(id, listed.items, {
            epoch,
            allowRemove: options.allowRemove ?? true,
            pushLocal,
          });
        }
        if (id === "protonpass") {
          const items = await protonpass.listLogins(this.deps);
          this.assertUnlocked(epoch);
          return await this.reconcileLogins(id, items, {
            epoch,
            allowRemove: options.allowRemove ?? true,
            pushLocal,
          });
        }
        const csvPath = persisted.csvPath;
        if (!csvPath) {
          throw new ProviderError("notFound", "No Apple Passwords CSV file is configured");
        }
        if (!(await this.deps.fs.exists(csvPath))) {
          throw new ProviderError("notFound", `Apple Passwords CSV file was not found: ${csvPath}`);
        }
        const csvText = await this.deps.fs.readText(csvPath);
        this.assertUnlocked(epoch);
        return await this.reconcileAppleCsvUnlocked(csvText, {
          csvPath,
          deleteAfterImport: persisted.deleteAfterImport,
          pruneMissing: options.allowRemove ?? false,
        });
      } catch (error) {
        if (error instanceof LockedError) throw error;
        persisted.lastError = error instanceof Error ? error.message : String(error);
        await this.persist();
        this.emit();
        throw error;
      }
    });
  }

  async syncAll(options: SyncOptions = {}): Promise<SyncSummary[]> {
    if (!this.deps.controller.unlockedNow()) return [];
    const summaries: SyncSummary[] = [];
    for (const id of PROVIDER_IDS) {
      const persisted = this.state.providers[id];
      if (!persisted.connected) continue;
      if (!options.force && !persisted.syncEnabled) continue;
      if (id === "1password" && options.interactive === false && !onepassword.isApprovalActive(persisted.approvalExpiresAt, this.deps.now())) {
        continue;
      }
      try {
        summaries.push(await this.syncProvider(id, options));
      } catch (error) {
        if (error instanceof LockedError) break;
      }
    }
    return summaries;
  }

  async tick(): Promise<void> {
    if (!this.deps.controller.unlockedNow()) return;
    const now = this.deps.now();
    for (const id of PROVIDER_IDS) {
      const persisted = this.state.providers[id];
      if (!persisted.connected || !persisted.syncEnabled) continue;
      if (persisted.lastSyncAt !== null && now - persisted.lastSyncAt < PROVIDER_SYNC_EVERY_MS) continue;
      if (id === "1password" && !onepassword.isApprovalActive(persisted.approvalExpiresAt, now)) continue;
      try {
        await this.syncProvider(id, { interactive: false });
      } catch (error) {
        if (error instanceof LockedError) return;
      }
    }
  }
}

export type CredentialExchangeCoordinatorDeps = {
  controller: Controller;
  integrations: IntegrationManager;
  notify?: (title: string, body: string) => void;
  now?: () => number;
};

export class CredentialExchangeCoordinator {
  private controller: Controller;
  private integrations: IntegrationManager;
  private notify?: (title: string, body: string) => void;
  private now: () => number;
  private host: CredentialExchangeHost | null = null;
  private supported = false;
  private platform = "";
  private maxItems = CREDENTIAL_EXCHANGE_MAX_ITEMS;
  private maxBytes = CREDENTIAL_EXCHANGE_MAX_BYTES;
  private pending: PendingCredentialImportSummary[] = [];
  private lastResult: CredentialExchangeImportResult | null = null;
  private lastError: string | null = null;
  private listeners = new Set<() => void>();
  private unsubs: Array<() => void> = [];
  private draining: Promise<void> | null = null;
  private drainAgain = false;

  constructor(deps: CredentialExchangeCoordinatorDeps) {
    this.controller = deps.controller;
    this.integrations = deps.integrations;
    this.notify = deps.notify;
    this.now = deps.now ?? (() => Date.now());
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private emit(): void {
    for (const listener of this.listeners) {
      try {
        listener();
      } catch {}
    }
  }

  snapshot(): CredentialExchangeSnapshot {
    return {
      supported: this.supported,
      platform: this.platform,
      maxItems: this.maxItems,
      maxBytes: this.maxBytes,
      pending: this.pending.map((entry) => ({
        ...entry,
        unsupportedCounts: { ...(entry.unsupportedCounts ?? {}) },
      })),
      lastResult: this.lastResult
        ? {
            ...this.lastResult,
            unsupportedCounts: { ...this.lastResult.unsupportedCounts },
          }
        : null,
      lastError: this.lastError,
    };
  }

  async attachHost(host: CredentialExchangeHost): Promise<void> {
    this.dispose();
    this.host = host;
    try {
      const info = await host.status();
      this.supported = Boolean(info?.supported);
      this.platform = typeof info?.platform === "string" ? info.platform : "";
      if (typeof info?.maxItems === "number" && Number.isFinite(info.maxItems) && info.maxItems > 0) {
        this.maxItems = Math.floor(info.maxItems);
      }
      if (typeof info?.maxBytes === "number" && Number.isFinite(info.maxBytes) && info.maxBytes > 0) {
        this.maxBytes = Math.floor(info.maxBytes);
      }
    } catch {
      this.supported = false;
    }

    const unsubReceived = host.onReceived?.((summary) => {
      if (summary && typeof summary.id === "string" && !this.pending.some((item) => item.id === summary.id)) {
        this.pending = [...this.pending, summary];
        this.lastError = null;
        this.emit();
      }
      if (!this.controller.unlockedNow() && summary) {
        const count = typeof summary.itemCount === "number" ? summary.itemCount : 0;
        const source = summary.exporterName || "Apple Passwords";
        this.notify?.(
          `${source} import ready`,
          `Unlock Cloud Vault to import ${count} item${count === 1 ? "" : "s"}.`,
        );
      }
      void this.refresh().catch(() => {});
    });
    if (typeof unsubReceived === "function") this.unsubs.push(unsubReceived);

    const unsubFailed = host.onFailed?.((event) => {
      const reason =
        typeof event?.error === "string" && event.error
          ? event.error
          : typeof event?.reason === "string" && event.reason
            ? event.reason
            : typeof event?.message === "string" && event.message
              ? event.message
              : "Apple Passwords export could not be imported.";
      this.lastError = reason;
      this.notify?.("Apple Passwords import failed", reason);
      this.emit();
    });
    if (typeof unsubFailed === "function") this.unsubs.push(unsubFailed);

    const unsubController = this.controller.subscribe(() => {
      if (this.controller.unlockedNow() && this.pending.length > 0) {
        void this.drainPending().catch(() => {});
      }
    });
    this.unsubs.push(unsubController);

    this.emit();
    await this.refresh();
  }

  async refresh(): Promise<void> {
    if (!this.host) return;
    try {
      const list = await this.host.pending();
      this.pending = Array.isArray(list) ? list : [];
    } catch {
      return;
    }
    this.emit();
    if (this.controller.unlockedNow() && this.pending.length > 0) {
      await this.drainPending();
    }
  }

  drainPending(): Promise<void> {
    if (this.draining) {
      this.drainAgain = true;
      return this.draining;
    }
    const work = (async () => {
      try {
        do {
          this.drainAgain = false;
          const ids = this.pending.map((entry) => entry.id);
          for (const id of ids) {
            if (!this.controller.unlockedNow()) return;
            await this.importBatch(id);
          }
        } while (this.drainAgain && this.controller.unlockedNow() && this.pending.length > 0);
      } finally {
        this.draining = null;
      }
    })();
    this.draining = work;
    return work;
  }

  async importBatch(id?: string): Promise<CredentialExchangeImportResult | null> {
    if (!this.host) return null;
    if (!this.controller.unlockedNow()) {
      throw new LockedError("Unlock Cloud Vault to import from Apple Passwords");
    }
    const targets = id ? [id] : this.pending.map((entry) => entry.id);
    if (targets.length === 0) return null;
    let last: CredentialExchangeImportResult | null = null;
    for (const targetId of targets) {
      if (!this.controller.unlockedNow()) {
        throw new LockedError("Unlock Cloud Vault to import from Apple Passwords");
      }
      const batch = await this.host.take(targetId);
      if (!batch) {
        this.pending = this.pending.filter((entry) => entry.id !== targetId);
        this.emit();
        continue;
      }
      try {
        const result = await this.integrations.importCredentialExchangeBatch(batch, { maxItems: this.maxItems });
        this.lastResult = result;
        this.lastError = null;
        this.pending = this.pending.filter((entry) => entry.id !== targetId);
        this.controller.notice = result.summaryText;
        this.controller.changed();
        this.notify?.(`${result.exporterName} imported`, result.summaryText);
        last = result;
      } catch (error) {
        if (error instanceof LockedError) {
          this.emit();
          throw error;
        }
        const message = error instanceof Error ? error.message : String(error);
        this.lastError = message;
        this.lastResult = {
          batchId: batch.id,
          exporterName: batch.exporterName || "Apple Passwords",
          imported: 0,
          added: 0,
          updated: 0,
          skipped: 0,
          truncated: false,
          totalItemsInExport: batch.totalItemsInExport ?? 0,
          unsupportedCounts: { ...(batch.unsupportedCounts ?? {}) },
          completedAt: this.now(),
          summaryText: message,
          error: message,
        };
        this.notify?.("Apple Passwords import failed", message);
        this.emit();
        throw error;
      }
    }
    try {
      const remaining = await this.host.pending();
      if (Array.isArray(remaining)) this.pending = remaining;
    } catch {}
    this.emit();
    return last;
  }

  async dismissBatch(id?: string): Promise<boolean> {
    if (!this.host) return false;
    const targets = id ? [id] : this.pending.map((entry) => entry.id);
    if (targets.length === 0) return false;
    let dismissedAny = false;
    for (const targetId of targets) {
      const ok = await this.host.dismiss(targetId);
      if (ok) dismissedAny = true;
      this.pending = this.pending.filter((entry) => entry.id !== targetId);
    }
    try {
      const remaining = await this.host.pending();
      if (Array.isArray(remaining)) this.pending = remaining;
    } catch {}
    this.emit();
    return dismissedAny;
  }

  dispose(): void {
    for (const unsub of this.unsubs) {
      try {
        unsub();
      } catch {}
    }
    this.unsubs = [];
    this.host = null;
  }
}
