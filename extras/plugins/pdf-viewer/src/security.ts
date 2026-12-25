import { bytes } from "./look.ts";

export type SecurityTab = "compress" | "repair" | "ocr" | "protect" | "unlock";
export type CompressLevel = "low" | "recommended" | "extreme";
export type OcrScope = "all" | "current" | "range";
export type OcrDpi = 150 | 300;

export type CompressPreset = {
  level: CompressLevel;
  title: string;
  subtitle: string;
  detail: string;
  dpi: string;
};

export const COMPRESS_PRESETS: readonly CompressPreset[] = [
  {
    level: "low",
    title: "Less Compression",
    subtitle: "High quality, lossless",
    detail: "Rewrites object streams and Flate streams without re-encoding photos.",
    dpi: "Original DPI",
  },
  {
    level: "recommended",
    title: "Recommended",
    subtitle: "Good quality, balanced size",
    detail: "Downsamples images above 150 DPI and re-encodes at JPEG quality 75.",
    dpi: "150 DPI",
  },
  {
    level: "extreme",
    title: "Extreme",
    subtitle: "Smallest file size",
    detail: "Downsamples images above 72 DPI and re-encodes at JPEG quality 60.",
    dpi: "72 DPI",
  },
];

export type SizeUnit = "KB" | "MB";

const KB = 1024;
const MB = 1024 * KB;
const LEAST_TARGET = 10 * KB;
const MOST_TARGET = 2048 * MB;

export const TARGET_SIZES: ReadonlyArray<{ bytes: number; label: string }> = [
  { bytes: 500 * KB, label: "500 KB" },
  { bytes: MB, label: "1 MB" },
  { bytes: 2 * MB, label: "2 MB" },
  { bytes: 5 * MB, label: "5 MB" },
  { bytes: 10 * MB, label: "10 MB" },
  { bytes: 25 * MB, label: "25 MB" },
];

export function targetBytes(state: { targetPreset: number | null; targetText: string; targetUnit: SizeUnit }): number | null {
  if (state.targetPreset !== null) return state.targetPreset;
  const text = state.targetText.trim().replace(",", ".");
  if (!/^\d+(?:\.\d+)?$/.test(text)) return null;
  const size = Math.round(Number(text) * (state.targetUnit === "MB" ? MB : KB));
  return size >= LEAST_TARGET && size <= MOST_TARGET ? size : null;
}

export function sizeChange(before: number, after: number): string {
  if (after >= before) return "No smaller";
  const percent = ((before - after) / Math.max(1, before)) * 100;
  return `−${percent < 1 ? "<1" : Math.round(percent)}%`;
}

export type SavingsSummary = {
  before: number;
  after: number;
  savedBytes: number;
  savedPercent: number;
  smaller: boolean;
  beforeLabel: string;
  afterLabel: string;
  savedLabel: string;
  label: string;
};

export type ProtectForm = {
  userPassword: string;
  confirmPassword?: string;
  ownerPassword?: string;
  allowPrint: boolean;
  allowCopy: boolean;
  allowModify: boolean;
  allowAnnotate: boolean;
};

export type ProtectValidation = {
  valid: boolean;
  error: string | null;
  warnings: string[];
};

export type CompressResult = {
  path: string;
  originalBytes: number;
  compressedBytes: number;
  savedBytes: number;
  savedPercent: number;
  imagesRecompressed?: number;
  targetBytes?: number;
  met?: boolean;
};

export type RepairIssue = {
  kind: string;
  count?: number | null;
  description: string;
};

export type RepairResult = {
  path: string;
  bytes: number;
  pageCount: number;
  damaged?: boolean;
  summary: string;
  repairs?: RepairIssue[];
  objectsRecovered?: number | null;
  objectsLost?: number;
};

export type OcrDocumentResult = {
  pagesProcessed: number;
  totalWords: number;
  embedded: boolean;
  failedPages: number[];
};

export type ProtectResult = {
  path: string;
  bytes: number;
  encrypted: boolean;
};

export type UnlockResult = {
  path: string;
  bytes: number;
  encrypted: boolean;
};

export type SecurityModalState = {
  tab: SecurityTab;
  busy: string | null;
  error: string | null;
  compressLevel: CompressLevel;
  compressMode: "level" | "target";
  targetPreset: number | null;
  targetText: string;
  targetUnit: SizeUnit;
  compressResult: CompressResult | null;
  repairMode: "current" | "file";
  repairSourcePath: string;
  repairResult: RepairResult | null;
  ocrScope: OcrScope;
  ocrRange: string;
  ocrDpi: OcrDpi;
  ocrEmbed: boolean;
  ocrResult: OcrDocumentResult | null;
  protectUserPassword: string;
  protectConfirmPassword: string;
  protectOwnerPassword: string;
  allowPrint: boolean;
  allowCopy: boolean;
  allowModify: boolean;
  allowAnnotate: boolean;
  protectResult: ProtectResult | null;
  unlockMode: "current" | "file";
  unlockSourcePath: string;
  unlockPassword: string;
  unlockResult: UnlockResult | null;
};

export function initialSecurityState(tab: SecurityTab = "compress"): SecurityModalState {
  return {
    tab,
    busy: null,
    error: null,
    compressLevel: "recommended",
    compressMode: "level",
    targetPreset: 2 * MB,
    targetText: "",
    targetUnit: "MB",
    compressResult: null,
    repairMode: "current",
    repairSourcePath: "",
    repairResult: null,
    ocrScope: "all",
    ocrRange: "",
    ocrDpi: 300,
    ocrEmbed: true,
    ocrResult: null,
    protectUserPassword: "",
    protectConfirmPassword: "",
    protectOwnerPassword: "",
    allowPrint: true,
    allowCopy: true,
    allowModify: false,
    allowAnnotate: true,
    protectResult: null,
    unlockMode: "current",
    unlockSourcePath: "",
    unlockPassword: "",
    unlockResult: null,
  };
}

export function formatSavings(before: number, after: number): SavingsSummary {
  const safeBefore = Number.isFinite(before) && before > 0 ? Math.round(before) : 0;
  const safeAfter = Number.isFinite(after) && after > 0 ? Math.round(after) : 0;
  const savedBytes = safeBefore - safeAfter;
  const smaller = savedBytes > 0;
  const savedPercent =
    safeBefore === 0 ? 0 : Math.round((savedBytes / safeBefore) * 1000) / 10;
  const beforeLabel = bytes(safeBefore);
  const afterLabel = bytes(safeAfter);
  const savedLabel =
    savedBytes > 0
      ? `Saved ${bytes(savedBytes)} (${savedPercent}%)`
      : savedBytes === 0
        ? "Already optimal (0% change)"
        : `Larger by ${bytes(-savedBytes)} (+${Math.abs(savedPercent)}%)`;
  return {
    before: safeBefore,
    after: safeAfter,
    savedBytes,
    savedPercent,
    smaller,
    beforeLabel,
    afterLabel,
    savedLabel,
    label: `${beforeLabel} → ${afterLabel} · ${savedLabel}`,
  };
}

export function utf8ByteLength(value: string): number {
  let length = 0;
  for (const char of value) {
    const code = char.codePointAt(0) ?? 0;
    length += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return length;
}

export function validateProtectForm(form: ProtectForm): ProtectValidation {
  const user = form.userPassword ?? "";
  const owner = form.ownerPassword ?? "";
  if (!user && !owner) {
    return {
      valid: false,
      error: "Enter a user password or an owner password to protect this PDF.",
      warnings: [],
    };
  }
  if (form.confirmPassword !== undefined && user !== form.confirmPassword) {
    return {
      valid: false,
      error: "User passwords do not match.",
      warnings: [],
    };
  }
  if (utf8ByteLength(user) > 127 || utf8ByteLength(owner) > 127) {
    return {
      valid: false,
      error: "Passwords must be 127 bytes or fewer.",
      warnings: [],
    };
  }
  const warnings: string[] = [];
  if (user.length > 0 && user.length < 6) {
    warnings.push("Short passwords are easy to guess (use at least 6 characters).");
  }
  if (user.length > 0 && owner.length > 0 && user === owner) {
    warnings.push(
      "Using the same user and owner password grants full owner permissions on open.",
    );
  }
  if (!user && owner.length > 0) {
    warnings.push(
      "Anyone can open this PDF without a password; only editing restrictions are enforced.",
    );
  }
  return { valid: true, error: null, warnings };
}

export function parsePageRange(input: string, pageCount: number): number[] | null {
  const trimmed = input.trim();
  if (!trimmed || pageCount <= 0) return null;
  const pages = new Set<number>();
  for (const part of trimmed.split(",")) {
    const token = part.trim();
    if (!token) return null;
    const range = token.match(/^(\d+)\s*-\s*(\d+)$/);
    if (range) {
      const start = Number(range[1]);
      const end = Number(range[2]);
      if (start < 1 || end < 1 || start > end || end > pageCount) return null;
      for (let page = start; page <= end; page++) pages.add(page - 1);
      continue;
    }
    if (!/^\d+$/.test(token)) return null;
    const page = Number(token);
    if (page < 1 || page > pageCount) return null;
    pages.add(page - 1);
  }
  return [...pages].sort((a, b) => a - b);
}
