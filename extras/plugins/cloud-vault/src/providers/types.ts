import type { SecretStore } from "../auth.ts";
import type { Controller } from "../controller.ts";
import type { Storage } from "../vault.ts";

export type ProviderId = "1password" | "bitwarden" | "protonpass" | "apple-passwords";

export const PROVIDER_IDS: readonly ProviderId[] = ["1password", "bitwarden", "protonpass", "apple-passwords"];

export const PROVIDER_NAMES: Readonly<Record<ProviderId, string>> = {
  "1password": "1Password",
  bitwarden: "Bitwarden",
  protonpass: "Proton Pass",
  "apple-passwords": "Apple Passwords",
};

export type ExternalMatchMode = "exact" | "host" | "site";

export type ExternalLogin = {
  externalId: string;
  title: string;
  username: string;
  password: string;
  urls: string[];
  notes?: string;
  totp?: string;
  match?: ExternalMatchMode;
  vaultName?: string;
  updatedAt: number;
  remoteUpdatedAt?: string;
};

export type ProviderStatus = {
  id: ProviderId;
  name: string;
  installed: boolean;
  connected: boolean;
  account: string;
  server?: string;
  syncEnabled: boolean;
  autoPush: boolean;
  itemCount: number;
  lastSyncAt: number | null;
  lastError: string | null;
  warning: string | null;
  csvPath?: string;
  approvalExpiresAt?: number | null;
};

export type SyncSummary = {
  provider: ProviderId;
  added: number;
  updated: number;
  removed: number;
  skipped: number;
  pushed: number;
  warning: string | null;
};

export type ExecOptions = {
  env?: Record<string, string>;
  stdin?: string;
  timeoutMs?: number;
  maxBytes?: number;
};

export type ExecResult = {
  code: number;
  stdout: string;
  stderr: string;
};

export type ExecFn = (binary: string, args: string[], options?: ExecOptions) => Promise<ExecResult>;

export type FsLike = {
  exists(path: string): Promise<boolean>;
  readText(path: string): Promise<string>;
  remove?(path: string): Promise<void>;
  watch?(path: string, onChange: () => void): Promise<() => void>;
};

export type ProviderDeps = {
  controller: Controller;
  exec: ExecFn;
  fs: FsLike;
  secrets: SecretStore;
  storage: Storage;
  now: () => number;
  openUrl?: (url: string) => void | Promise<void>;
  sha256Hex?: (input: string) => Promise<string>;
  homeDir?: string;
};

export type ProviderErrorCode =
  | "locked"
  | "signedOut"
  | "appUnreachable"
  | "outdated"
  | "notFound"
  | "sessionLock"
  | "extraPassword"
  | "rejected"
  | "wrongCredentials"
  | "wrongPassword"
  | "wrongCode"
  | "codeRequired"
  | "noProvider"
  | "needsApiKey"
  | "organizationKey"
  | "badServer"
  | "signOutFirst"
  | "premiumNeeded"
  | "noVault"
  | "unknownVault"
  | "incomplete"
  | "savedNotReturned"
  | "unreadable"
  | "denied"
  | "notInstalled"
  | "failed";

export class ProviderError extends Error {
  code: ProviderErrorCode;
  detail?: string;

  constructor(code: ProviderErrorCode, message?: string, detail?: string) {
    super(message ?? code);
    this.name = "ProviderError";
    this.code = code;
    if (detail) this.detail = detail;
  }
}

export type ConnectInput = {
  account?: string;
  method?: "password" | "apiKey" | "unlock" | "token" | "browser";
  server?: string;
  email?: string;
  masterPassword?: string;
  twoStepMethod?: "0" | "1" | "3";
  code?: string;
  clientId?: string;
  clientSecret?: string;
  token?: string;
  extraPassword?: string;
  csvPath?: string;
  csvText?: string;
  deleteAfterImport?: boolean;
  syncEnabled?: boolean;
  autoPush?: boolean;
};

export type SyncOptions = {
  interactive?: boolean;
  force?: boolean;
  pushLocal?: boolean;
  allowRemove?: boolean;
};

export type ImportCsvOptions = {
  csvPath?: string;
  deleteAfterImport?: boolean;
  pruneMissing?: boolean;
};
