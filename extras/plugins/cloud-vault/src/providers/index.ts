export {
  PROVIDER_IDS,
  PROVIDER_NAMES,
  ProviderError,
} from "./types.ts";
export type {
  ConnectInput,
  ExecFn,
  ExecOptions,
  ExecResult,
  ExternalLogin,
  ExternalMatchMode,
  FsLike,
  ImportCsvOptions,
  ProviderDeps,
  ProviderErrorCode,
  ProviderId,
  ProviderStatus,
  SyncOptions,
  SyncSummary,
} from "./types.ts";

export {
  ALLOWED_BINARIES,
  CREDENTIAL_LIMITS,
  ProviderLane,
  UNKNOWN_LEADING_OPTION,
  VETTED_DIRS,
  checkDeniedCommand,
  isAllowedBinary,
  resolveBinary,
  runGuarded,
  sanitizeMultiline,
  sanitizeSecret,
  sanitizeText,
  sanitizeUrls,
} from "./runner.ts";
export type { AllowedBinary, DeniedCheck } from "./runner.ts";

export * as onepassword from "./onepassword.ts";
export * as bitwarden from "./bitwarden.ts";
export * as protonpass from "./protonpass.ts";

export {
  APPLE_CSV_HEADERS,
  CREDENTIAL_EXCHANGE_MAX_BYTES,
  CREDENTIAL_EXCHANGE_MAX_ITEMS,
  formatApplePasswordsCsv,
  formatCredentialExchangeSummary,
  openApplePasswordsApp,
  parseCredentialExchangeBatch,
  parseCsvRows,
  parsePasswordsCsv,
} from "./applePasswords.ts";
export type {
  CredentialExchangeHost,
  CredentialExchangeImportResult,
  CredentialExchangeSnapshot,
  CredentialExchangeStatus,
  ExternalAddress,
  ExternalCard,
  ExternalItem,
  ExternalLoginItem,
  ExternalNote,
  NativeCredential,
  NativeCredentialAddress,
  NativeCredentialBasicAuth,
  NativeCredentialCreditCard,
  NativeCredentialCustomFields,
  NativeCredentialExchangeAccount,
  NativeCredentialExchangeBatch,
  NativeCredentialExchangeItem,
  NativeCredentialNote,
  NativeCredentialPasskey,
  NativeCredentialTotp,
  NativeCredentialUnknown,
  ParsedCredentialExchangeBatch,
  PendingCredentialImportSummary,
} from "./applePasswords.ts";

export {
  CredentialExchangeCoordinator,
  IntegrationManager,
  PROVIDERS_STATE_KEY,
  PROVIDER_SYNC_EVERY_MS,
  looksWiped,
} from "./syncEngine.ts";
export type { CredentialExchangeCoordinatorDeps } from "./syncEngine.ts";
