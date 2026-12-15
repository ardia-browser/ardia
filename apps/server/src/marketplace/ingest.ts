import { createHash } from "node:crypto";
import { lookup } from "node:dns/promises";
import { isIP } from "node:net";
import { crc32 } from "node:zlib";
import type { PluginTier } from "../db/schema.ts";
import { isGitHubRepo, isPluginSlug, isSemver, isSha256, MAX_MANIFEST_VERSION } from "./semver.ts";

export const MAX_DOWNLOAD_BYTES = 512 * 1024 * 1024;
export const MAX_COMMUNITY_DOWNLOAD_BYTES = 50 * 1024 * 1024;
export const MAX_COMMUNITY_EXPANDED_BYTES = 200 * 1024 * 1024;
export const MAX_MANIFEST_BYTES = 256 * 1024;

export function maxDownloadBytesForTier(tier: PluginTier): number {
  return tier === "official" ? MAX_DOWNLOAD_BYTES : MAX_COMMUNITY_DOWNLOAD_BYTES;
}

export function maxExpandedBytesForTier(tier: PluginTier): number {
  return tier === "official" ? 1024 * 1024 * 1024 : MAX_COMMUNITY_EXPANDED_BYTES;
}
export const DEFAULT_DOWNLOAD_TIMEOUT_MS = 120_000;
export const PLUGIN_MANIFEST_ASSET = "plugin.json";
const MAX_REDIRECTS = 5;
const ARTIFACT_SUFFIXES = [".tar.gz"];

const BLOCKED_HOSTS = new Set([
  "localhost",
  "metadata",
  "metadata.google.internal",
  "metadata.goog",
  "instance-data",
]);

const BLOCKED_SUFFIXES = [
  ".localhost",
  ".local",
  ".internal",
  ".home.arpa",
  ".in-addr.arpa",
  ".ip6.arpa",
];

export type ResolvedAddress = { address: string; family: number };
export type HostResolver = (hostname: string) => Promise<ResolvedAddress[]>;

export const systemResolveHost: HostResolver = async (hostname) =>
  lookup(hostname, { all: true, verbatim: true });

function isPrivateIpv4(ip: string): boolean {
  const parts = ip.split(".").map((n) => Number.parseInt(n, 10));
  if (parts.length !== 4 || parts.some((n) => Number.isNaN(n) || n < 0 || n > 255)) return true;
  const [a, b, c] = parts;
  if (a === 0 || a === 10 || a === 127 || a >= 224) return true;
  if (a === 100 && b >= 64 && b <= 127) return true;
  if (a === 169 && b === 254) return true;
  if (a === 172 && b >= 16 && b <= 31) return true;
  if (a === 192 && b === 168) return true;
  if (a === 192 && b === 0 && (c === 0 || c === 2)) return true;
  if (a === 192 && b === 88 && c === 99) return true;
  if (a === 198 && (b === 18 || b === 19)) return true;
  if (a === 198 && b === 51 && c === 100) return true;
  if (a === 203 && b === 0 && c === 113) return true;
  return false;
}

function parseIpv6Groups(input: string): number[] | null {
  let text = input.toLowerCase();
  const zone = text.indexOf("%");
  if (zone !== -1) text = text.slice(0, zone);
  const lastColon = text.lastIndexOf(":");
  const tail = text.slice(lastColon + 1);
  if (tail.includes(".")) {
    if (isIP(tail) !== 4) return null;
    const o = tail.split(".").map((n) => Number.parseInt(n, 10));
    const hi = ((o[0] << 8) | o[1]).toString(16);
    const lo = ((o[2] << 8) | o[3]).toString(16);
    text = `${text.slice(0, lastColon + 1)}${hi}:${lo}`;
  }
  const halves = text.split("::");
  if (halves.length > 2) return null;
  const parseHalf = (half: string) =>
    half === "" ? [] : half.split(":").map((h) => (/^[0-9a-f]{1,4}$/.test(h) ? Number.parseInt(h, 16) : Number.NaN));
  const head = parseHalf(halves[0]);
  const rest = halves.length === 2 ? parseHalf(halves[1]) : [];
  if ([...head, ...rest].some((n) => Number.isNaN(n))) return null;
  if (halves.length === 1) return head.length === 8 ? head : null;
  const fill = 8 - head.length - rest.length;
  if (fill < 0) return null;
  return [...head, ...new Array<number>(fill).fill(0), ...rest];
}

function isNonPublicIpv6(ip: string): boolean {
  const g = parseIpv6Groups(ip);
  if (!g) return true;
  if ((g[0] & 0xe000) !== 0x2000) return true;
  if (g[0] === 0x2001 && g[1] < 0x0200) return true;
  if (g[0] === 0x2001 && g[1] === 0x0db8) return true;
  if (g[0] === 0x2002) return true;
  if (g[0] === 0x3fff && g[1] < 0x1000) return true;
  return false;
}

export function isNonPublicAddress(address: string): boolean {
  const stripped = address.startsWith("[") && address.endsWith("]") ? address.slice(1, -1) : address;
  const kind = isIP(stripped);
  if (kind === 4) return isPrivateIpv4(stripped);
  if (kind === 6) return isNonPublicIpv6(stripped);
  return true;
}

function isIpLiteral(host: string): boolean {
  const stripped = host.startsWith("[") && host.endsWith("]") ? host.slice(1, -1) : host;
  return isIP(stripped) !== 0;
}

export function validateDownloadUrl(rawUrl: string, allowInsecureTestUrls: boolean): URL {
  let parsed: URL;
  try {
    parsed = new URL(rawUrl);
  } catch {
    throw new Error("downloadUrl is not a valid URL");
  }
  if (parsed.username || parsed.password) {
    throw new Error("downloadUrl must not include credentials");
  }
  const host = parsed.hostname.toLowerCase().replace(/\.+$/, "");
  if (!host) throw new Error("downloadUrl must have a hostname");
  if (parsed.protocol !== "https:") {
    if (!(allowInsecureTestUrls && parsed.protocol === "http:" && (host === "127.0.0.1" || host === "localhost"))) {
      throw new Error("downloadUrl must use https");
    }
  }
  if (!allowInsecureTestUrls) {
    if (BLOCKED_HOSTS.has(host) || BLOCKED_SUFFIXES.some((s) => host.endsWith(s))) {
      throw new Error("downloadUrl cannot target a local or internal host");
    }
    if (isIpLiteral(host) && isNonPublicAddress(host)) {
      throw new Error("downloadUrl cannot target a private or loopback IP");
    }
  }
  return parsed;
}

export type UrlGuardOptions = {
  allowInsecureTestUrls: boolean;
  resolveHost?: HostResolver;
};

export async function assertPublicHost(
  url: URL,
  resolveHost: HostResolver = systemResolveHost,
): Promise<ResolvedAddress[]> {
  const host = url.hostname.toLowerCase().replace(/\.+$/, "");
  if (isIpLiteral(host)) {
    if (isNonPublicAddress(host)) throw new Error("downloadUrl cannot target a private or loopback IP");
    return [];
  }
  let addresses: ResolvedAddress[];
  try {
    addresses = await resolveHost(host);
  } catch {
    throw new Error("downloadUrl host could not be resolved");
  }
  if (addresses.length === 0) throw new Error("downloadUrl host could not be resolved");
  if (addresses.some((entry) => isNonPublicAddress(entry.address))) {
    throw new Error("downloadUrl resolves to a private or loopback address");
  }
  const isV4 = (entry: ResolvedAddress) => entry.family === 4 || isIP(entry.address) === 4;
  const seen = new Set<string>();
  return [...addresses.filter(isV4), ...addresses.filter((entry) => !isV4(entry))].filter((entry) => {
    if (seen.has(entry.address)) return false;
    seen.add(entry.address);
    return true;
  });
}

export type PinnedTarget = { url: URL; address: ResolvedAddress | null };
export type ResolvedTarget = { url: URL; addresses: ResolvedAddress[] };

export async function resolvePublicTarget(rawUrl: string, opts: UrlGuardOptions): Promise<ResolvedTarget> {
  const url = validateDownloadUrl(rawUrl, opts.allowInsecureTestUrls);
  if (opts.allowInsecureTestUrls) return { url, addresses: [] };
  return { url, addresses: await assertPublicHost(url, opts.resolveHost) };
}

export async function validatePublicDownloadUrl(rawUrl: string, opts: UrlGuardOptions): Promise<URL> {
  return (await resolvePublicTarget(rawUrl, opts)).url;
}

export type PinnedRequest = {
  url: string;
  headers: Record<string, string>;
  tls: { serverName: string } | null;
};

export function pinnedRequest(target: PinnedTarget): PinnedRequest {
  const { url, address } = target;
  if (!address) return { url: url.toString(), headers: {}, tls: null };
  const pinned = new URL(url.toString());
  pinned.hostname = address.family === 6 || address.address.includes(":") ? `[${address.address}]` : address.address;
  return {
    url: pinned.toString(),
    headers: { host: url.host },
    tls: url.protocol === "https:" ? { serverName: url.hostname.replace(/\.+$/, "") } : null,
  };
}

export type PinnedFetcher = (target: PinnedTarget, init: RequestInit) => Promise<Response>;

export const systemPinnedFetch: PinnedFetcher = (target, init) => {
  const request = pinnedRequest(target);
  const headers = { ...(init.headers as Record<string, string> | undefined), ...request.headers };
  const pinnedInit = request.tls
    ? { ...init, headers, decompress: false, tls: request.tls }
    : { ...init, headers, decompress: false };
  return fetch(request.url, pinnedInit as RequestInit);
};

export type VerifiedArtifactDownload = {
  sha256: string;
  sizeBytes: number;
  finalUrl: string;
};

export type DownloadOptions = UrlGuardOptions & {
  fetcher?: typeof fetch;
  pinnedFetcher?: PinnedFetcher;
  timeoutMs?: number;
  maxBytes?: number;
};

function abortError(signal: AbortSignal): Error {
  const reason = signal.reason;
  if (reason instanceof Error && reason.name === "TimeoutError") return new Error("artifact download timed out");
  return new Error("artifact download was aborted");
}

async function readChunk(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  signal: AbortSignal,
): Promise<{ done: boolean; value?: Uint8Array }> {
  if (signal.aborted) throw abortError(signal);
  let onAbort: (() => void) | null = null;
  const aborted = new Promise<never>((_, reject) => {
    onAbort = () => reject(abortError(signal));
    signal.addEventListener("abort", onAbort, { once: true });
  });
  try {
    return await Promise.race([reader.read(), aborted]);
  } finally {
    if (onAbort) signal.removeEventListener("abort", onAbort);
  }
}

async function fetchHop(target: ResolvedTarget, opts: DownloadOptions, init: RequestInit): Promise<Response> {
  if (!opts.pinnedFetcher && opts.fetcher) return opts.fetcher(target.url.toString(), init);
  const pinned = opts.pinnedFetcher ?? systemPinnedFetch;
  const pins: PinnedTarget[] =
    target.addresses.length === 0
      ? [{ url: target.url, address: null }]
      : target.addresses.map((address) => ({ url: target.url, address }));
  let lastError: unknown = null;
  for (const pin of pins) {
    try {
      return await pinned(pin, init);
    } catch (error) {
      if (init.signal?.aborted) throw error;
      lastError = error;
    }
  }
  throw lastError instanceof Error ? lastError : new Error("artifact download failed");
}

function contentEncodingOf(response: Response): string | null {
  const encoding = response.headers.get("content-encoding")?.trim().toLowerCase() ?? "";
  return encoding === "" || encoding === "identity" ? null : encoding;
}

async function streamDownload(
  rawUrl: string,
  opts: DownloadOptions,
  maxBytes: number,
  onChunk: (chunk: Uint8Array) => void | Promise<void>,
): Promise<{ sizeBytes: number; finalUrl: string }> {
  const signal = AbortSignal.timeout(opts.timeoutMs ?? DEFAULT_DOWNLOAD_TIMEOUT_MS);
  let current = await resolvePublicTarget(rawUrl, opts);
  let response: Response | null = null;

  for (let hop = 0; hop <= MAX_REDIRECTS; hop += 1) {
    let res: Response;
    try {
      res = await fetchHop(current, opts, {
        method: "GET",
        redirect: "manual",
        headers: { "user-agent": "Ardia-Marketplace/1", "accept-encoding": "identity" },
        decompress: false,
        signal,
      } as RequestInit);
    } catch (error) {
      if (signal.aborted) throw abortError(signal);
      throw error instanceof Error ? error : new Error("artifact download failed");
    }
    if (res.status >= 300 && res.status < 400) {
      await res.body?.cancel().catch(() => {});
      const location = res.headers.get("location");
      if (!location) throw new Error("artifact URL redirected without a location header");
      if (hop === MAX_REDIRECTS) throw new Error("artifact URL exceeded redirect limit");
      current = await resolvePublicTarget(new URL(location, current.url).toString(), opts);
      continue;
    }
    response = res;
    break;
  }

  if (!response || !response.ok) {
    await response?.body?.cancel().catch(() => {});
    throw new Error(`artifact download failed with HTTP ${response?.status ?? 0}`);
  }
  const contentLength = Number.parseInt(response.headers.get("content-length") ?? "", 10);
  if (Number.isFinite(contentLength) && contentLength > maxBytes) {
    await response.body?.cancel().catch(() => {});
    throw new Error(`download exceeds ${maxBytes} byte limit`);
  }
  const encoding = contentEncodingOf(response);
  if (encoding) {
    await response.body?.cancel().catch(() => {});
    throw new Error(`artifact download used content-encoding ${encoding}; only identity is accepted`);
  }
  if (!response.body) throw new Error("artifact download was empty");

  const reader = response.body.getReader();
  let sizeBytes = 0;
  try {
    for (;;) {
      const { done, value } = await readChunk(reader, signal);
      if (done) break;
      if (!value || value.byteLength === 0) continue;
      sizeBytes += value.byteLength;
      if (sizeBytes > maxBytes) throw new Error(`download exceeds ${maxBytes} byte limit`);
      await onChunk(value);
    }
  } catch (error) {
    await reader.cancel().catch(() => {});
    throw error;
  }
  if (sizeBytes === 0) throw new Error("artifact download was empty");
  return { sizeBytes, finalUrl: current.url.toString() };
}

export async function downloadAndHashArtifact(
  rawUrl: string,
  opts: DownloadOptions & { expectedSha256?: string },
): Promise<VerifiedArtifactDownload> {
  const hash = createHash("sha256");
  const maxBytes = Math.min(opts.maxBytes ?? MAX_DOWNLOAD_BYTES, MAX_DOWNLOAD_BYTES);
  const { sizeBytes, finalUrl } = await streamDownload(rawUrl, opts, maxBytes, (chunk) => {
    hash.update(chunk);
  });
  const sha256 = hash.digest("hex");
  if (opts.expectedSha256 && sha256 !== opts.expectedSha256) {
    throw new Error("artifact SHA-256 does not match the pinned sha256");
  }
  return { sha256, sizeBytes, finalUrl };
}

export type InspectedArtifactDownload = VerifiedArtifactDownload & {
  manifest: Record<string, unknown>;
};

export async function downloadAndInspectArtifact(
  rawUrl: string,
  opts: DownloadOptions & { expectedSha256?: string; pluginSlug: string; maxExpandedBytes?: number },
): Promise<InspectedArtifactDownload> {
  const hash = createHash("sha256");
  const maxBytes = Math.min(opts.maxBytes ?? MAX_DOWNLOAD_BYTES, MAX_DOWNLOAD_BYTES);
  const scanner = new GzipTarManifestScanner(opts.pluginSlug, opts.maxExpandedBytes);
  let downloaded: { sizeBytes: number; finalUrl: string };
  try {
    downloaded = await streamDownload(rawUrl, opts, maxBytes, async (chunk) => {
      hash.update(chunk);
      await scanner.write(chunk);
    });
  } catch (error) {
    await scanner.abort();
    throw error;
  }
  const sha256 = hash.digest("hex");
  if (opts.expectedSha256 && sha256 !== opts.expectedSha256) {
    await scanner.abort();
    throw new Error("artifact SHA-256 does not match the pinned sha256");
  }
  const manifestBytes = await scanner.finish();
  return { sha256, ...downloaded, manifest: parseManifestBytes(manifestBytes) };
}

function parseManifestBytes(bytes: Uint8Array): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    throw new Error("plugin.json is not valid JSON");
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("plugin.json must be a JSON object");
  }
  return parsed as Record<string, unknown>;
}

const TAR_BLOCK = 512;
const MAX_PAX_HEADER_BYTES = 64 * 1024;
const MAX_GZIP_HEADER_BYTES = 64 * 1024;
const GZIP_TRAILER_BYTES = 8;
export const MAX_ARCHIVE_ENTRIES = 20_000;
export const MAX_ARCHIVE_EXPANDED_BYTES = 1024 * 1024 * 1024;
export const MAX_ARCHIVE_DEPTH = 32;
export const MAX_ARCHIVE_RATIO = 100;
export const ARCHIVE_RATIO_FLOOR_BYTES = 4 * 1024 * 1024;
const CACHE_FOLDER = "__pycache__";
const RESERVED_TOP_NAMES = new Set([".leases", ".after-update", ".after-update-claim"]);
const WINDOWS_DEVICES = new Set(["con", "prn", "aux", "nul"]);
const strictUtf8 = new TextDecoder("utf-8", { fatal: true });

function strictText(bytes: Uint8Array): string | null {
  try {
    return strictUtf8.decode(bytes);
  } catch {
    return null;
  }
}

function tarText(bytes: Uint8Array): string | null {
  const end = bytes.indexOf(0);
  return strictText(end === -1 ? bytes : bytes.subarray(0, end));
}

function tarOctal(bytes: Uint8Array): number {
  let value = 0;
  let seen = false;
  for (const byte of bytes) {
    if (byte === 0 || byte === 0x20) {
      if (seen) break;
      continue;
    }
    if (byte < 0x30 || byte > 0x37) throw new Error("the archive is damaged");
    seen = true;
    value = value * 8 + (byte - 0x30);
    if (value >= 2 ** 40) throw new Error("the archive is damaged");
  }
  return value;
}

function isWindowsDevice(piece: string): boolean {
  const stem = (piece.split(".")[0] ?? "").trimEnd().toLowerCase();
  if (WINDOWS_DEVICES.has(stem)) return true;
  for (const prefix of ["com", "lpt"]) {
    if (!stem.startsWith(prefix)) continue;
    const rest = [...stem.slice(prefix.length)];
    if (rest.length === 1 && /^[0-9¹²³]$/.test(rest[0]!)) return true;
  }
  return false;
}

export function isPortablePiece(piece: string): boolean {
  if (piece === "" || piece === "." || piece === "..") return false;
  if (Buffer.byteLength(piece, "utf8") > 255) return false;
  for (const char of piece) {
    const code = char.codePointAt(0)!;
    if (code < 0x20 || code === 0x7f || char === "\\" || char === ":" || char === "/") return false;
  }
  if (piece.endsWith(".") || piece.endsWith(" ")) return false;
  return !isWindowsDevice(piece);
}

function archiveParts(path: string, top: string): string[] | null {
  const pieces = path.replace(/\/+$/, "").split("/");
  if (pieces[0] !== top || pieces.length > MAX_ARCHIVE_DEPTH) return null;
  if (!pieces.every(isPortablePiece)) return null;
  return pieces.slice(1);
}

function paxPath(bytes: Uint8Array): string | null {
  const refuse = () => new Error("the archive has an extended header Ardia doesn't accept");
  let path: string | null = null;
  let at = 0;
  while (at < bytes.length) {
    const space = bytes.indexOf(0x20, at);
    if (space === -1) throw refuse();
    const lengthText = strictText(bytes.subarray(at, space));
    if (lengthText === null || !/^\+?[0-9]+$/.test(lengthText)) throw refuse();
    const length = Number(lengthText);
    if (length <= space - at + 1 || length > bytes.length - at || bytes[at + length - 1] !== 0x0a) throw refuse();
    const record = bytes.subarray(space + 1, at + length - 1);
    const equals = record.indexOf(0x3d);
    if (equals === -1) throw refuse();
    const key = strictText(record.subarray(0, equals));
    if (key === null || key === "size" || key === "linkpath") throw refuse();
    if (key === "path") {
      const value = strictText(record.subarray(equals + 1));
      if (value === null) throw refuse();
      path = value;
    }
    at += length;
  }
  return path;
}

export class TarManifestReader {
  private readonly header = new Uint8Array(TAR_BLOCK);
  private headerFill = 0;
  private dataLeft = 0;
  private padLeft = 0;
  private sink: Uint8Array[] | null = null;
  private sinkKind: "pax" | "manifest" | null = null;
  private nextPath: string | null = null;
  private entries = 0;
  private total = 0;
  private ended = false;
  private manifest: Uint8Array | null = null;
  private readonly seen = new Set<string>();
  private readonly folders = new Set<string>([""]);
  private readonly files = new Set<string>();

  constructor(
    private readonly top: string,
    private readonly maxExpandedBytes = MAX_ARCHIVE_EXPANDED_BYTES,
  ) {}

  push(chunk: Uint8Array): void {
    let at = 0;
    while (at < chunk.length && !this.ended) {
      if (this.dataLeft > 0) {
        const take = Math.min(this.dataLeft, chunk.length - at);
        if (this.sink) this.sink.push(chunk.slice(at, at + take));
        this.dataLeft -= take;
        at += take;
        if (this.dataLeft === 0) this.closeEntry();
        continue;
      }
      if (this.padLeft > 0) {
        const take = Math.min(this.padLeft, chunk.length - at);
        this.padLeft -= take;
        at += take;
        continue;
      }
      const take = Math.min(TAR_BLOCK - this.headerFill, chunk.length - at);
      this.header.set(chunk.subarray(at, at + take), this.headerFill);
      this.headerFill += take;
      at += take;
      if (this.headerFill === TAR_BLOCK) {
        this.headerFill = 0;
        this.readHeader();
      }
    }
  }

  finish(): Uint8Array {
    if (!this.ended) throw new Error("the archive ends too soon");
    if (!this.files.has(PLUGIN_MANIFEST_ASSET) || !this.manifest) {
      throw new Error(`the archive has no ${this.top}/${PLUGIN_MANIFEST_ASSET}`);
    }
    return this.manifest;
  }

  private tooMany(): Error {
    return new Error(`the archive has more than ${MAX_ARCHIVE_ENTRIES} entries`);
  }

  private makeFolders(parts: string[]): void {
    let current = "";
    for (const part of parts) {
      current = current ? `${current}/${part}` : part;
      if (this.folders.has(current)) continue;
      if (this.files.has(current)) throw new Error(`${current} is both a file and a folder`);
      if (this.folders.size + this.files.size > MAX_ARCHIVE_ENTRIES) throw this.tooMany();
      this.folders.add(current);
    }
  }

  private readHeader(): void {
    const raw = this.header;
    if (raw.every((b) => b === 0)) {
      this.ended = true;
      return;
    }
    const stored = tarOctal(raw.subarray(148, 156));
    let computed = 0;
    for (let i = 0; i < TAR_BLOCK; i += 1) computed += i >= 148 && i < 156 ? 0x20 : raw[i]!;
    if (computed !== stored) throw new Error("the archive is damaged");
    const name = tarText(raw.subarray(0, 100));
    if (name === null) throw new Error("the archive is damaged");
    tarOctal(raw.subarray(100, 108));
    const size = tarOctal(raw.subarray(124, 136));
    let headerPath = name;
    if (raw.subarray(257, 262).every((byte, i) => byte === "ustar".charCodeAt(i))) {
      const prefix = tarText(raw.subarray(345, 500));
      if (prefix === null) throw new Error("the archive is damaged");
      if (prefix) headerPath = `${prefix}/${headerPath}`;
    }
    this.entries += 1;
    if (this.entries > MAX_ARCHIVE_ENTRIES) throw this.tooMany();
    const kind = raw[156]!;
    this.sink = null;
    this.sinkKind = null;
    if (kind === 0x78) {
      if (this.nextPath !== null || size > MAX_PAX_HEADER_BYTES) throw new Error("the archive is damaged");
      this.sink = [];
      this.sinkKind = "pax";
      this.expectData(size);
      return;
    }
    const path = this.nextPath || headerPath;
    this.nextPath = null;
    const relative = archiveParts(path, this.top);
    if (!relative) {
      throw new Error(`${path} isn't inside ${this.top}/ or is more than ${MAX_ARCHIVE_DEPTH} folders deep`);
    }
    if (
      relative.some((piece) => piece.toLowerCase() === CACHE_FOLDER) ||
      (relative.length > 0 && RESERVED_TOP_NAMES.has(relative[0]!.toLowerCase()))
    ) {
      throw new Error(`${path} is a name Ardia keeps for itself`);
    }
    const joined = relative.join("/");
    if (this.seen.has(joined)) throw new Error(`${path} is in the archive twice`);
    this.seen.add(joined);
    if (kind === 0x35) {
      if (size !== 0) throw new Error("the archive is damaged");
      if (relative.length > 0) this.makeFolders(relative);
      return;
    }
    if (kind !== 0x30 && kind !== 0) {
      throw new Error(`${path} is a link or a special file; a plugin has only files and folders`);
    }
    if (relative.length === 0) throw new Error(`${path} isn't inside ${this.top}/`);
    this.total += size;
    if (this.total > this.maxExpandedBytes) {
      throw new Error(`the archive unpacks to more than ${this.maxExpandedBytes >> 20} MB`);
    }
    if (relative.length > 1) this.makeFolders(relative.slice(0, -1));
    if (this.folders.has(joined)) throw new Error(`${path} is both a file and a folder`);
    if (this.folders.size + this.files.size > MAX_ARCHIVE_ENTRIES) throw this.tooMany();
    this.files.add(joined);
    if (joined === PLUGIN_MANIFEST_ASSET) {
      if (size > MAX_MANIFEST_BYTES) throw new Error(`its ${PLUGIN_MANIFEST_ASSET} is too big`);
      this.sink = [];
      this.sinkKind = "manifest";
    }
    this.expectData(size);
  }

  private expectData(size: number): void {
    this.dataLeft = size;
    this.padLeft = (TAR_BLOCK - (size % TAR_BLOCK)) % TAR_BLOCK;
    if (size === 0) this.closeEntry();
  }

  private closeEntry(): void {
    const parts = this.sink;
    const kind = this.sinkKind;
    this.sink = null;
    this.sinkKind = null;
    if (!parts || !kind) return;
    const bytes = Buffer.concat(parts);
    if (kind === "pax") {
      this.nextPath = paxPath(bytes) ?? "";
      return;
    }
    this.manifest = new Uint8Array(bytes);
  }
}

function gzipHeaderLength(bytes: Uint8Array): number | null {
  if (bytes.length < 10) return null;
  if (bytes[0] !== 0x1f || bytes[1] !== 0x8b || bytes[2] !== 8) throw new Error("the download isn't a gzip file");
  const flags = bytes[3]!;
  if ((flags & 0xe0) !== 0) throw new Error("the download is damaged");
  let at = 10;
  if (flags & 0x04) {
    if (bytes.length < at + 2) return null;
    at += 2 + (bytes[at]! | (bytes[at + 1]! << 8));
    if (bytes.length < at) return null;
  }
  for (const flag of [0x08, 0x10]) {
    if (!(flags & flag)) continue;
    const end = bytes.indexOf(0, at);
    if (end === -1) return null;
    at = end + 1;
  }
  if (flags & 0x02) {
    at += 2;
    if (bytes.length < at) return null;
  }
  return at;
}

function inflateFailure(error: unknown): Error {
  if (error instanceof Error && !(error instanceof TypeError)) return error;
  const code = (error as { code?: unknown } | null)?.code;
  const message = error instanceof Error ? error.message : "";
  if (code === "ERR_TRAILING_JUNK_AFTER_STREAM_END" || /trailing/i.test(message)) {
    return new Error("the download has data after its archive");
  }
  if (/end of file/i.test(message)) return new Error("the download ends too soon");
  return new Error("the download is damaged");
}

export function allowedExpandedBytes(compressedBytes: number): number {
  return Math.min(MAX_ARCHIVE_EXPANDED_BYTES, Math.max(ARCHIVE_RATIO_FLOOR_BYTES, compressedBytes * MAX_ARCHIVE_RATIO));
}

export class GzipTarManifestScanner {
  private readonly writer: WritableStreamDefaultWriter<BufferSource>;
  private readonly pump: Promise<void>;
  private failure: Error | null = null;
  private readonly tar: TarManifestReader;
  private headerBuffer: Uint8Array | null = new Uint8Array(0);
  private tail = new Uint8Array(0);
  private compressed = 0;
  private expanded = 0;
  private crc = 0;

  constructor(top: string, maxExpandedBytes = MAX_ARCHIVE_EXPANDED_BYTES) {
    const expandedLimit = Math.min(maxExpandedBytes, MAX_ARCHIVE_EXPANDED_BYTES);
    const tar = new TarManifestReader(top, expandedLimit);
    this.tar = tar;
    const stream = new DecompressionStream("deflate-raw");
    this.writer = stream.writable.getWriter();
    const reader = stream.readable.getReader();
    this.pump = (async () => {
      try {
        for (;;) {
          const { done, value } = await reader.read();
          if (done) return;
          this.expanded += value.byteLength;
          if (this.expanded > expandedLimit) {
            throw new Error(`the download unpacks to more than ${expandedLimit >> 20} MB`);
          }
          this.crc = crc32(value, this.crc);
          tar.push(value);
        }
      } catch (error) {
        this.failure ??= inflateFailure(error);
        await reader.cancel().catch(() => {});
      }
    })();
  }

  async write(chunk: Uint8Array): Promise<void> {
    if (this.failure) throw this.failure;
    this.compressed += chunk.byteLength;
    let body = chunk;
    if (this.headerBuffer) {
      const joined = new Uint8Array(Buffer.concat([this.headerBuffer, chunk]));
      let length: number | null;
      try {
        length = gzipHeaderLength(joined);
      } catch (error) {
        this.failure = error as Error;
        throw this.failure;
      }
      if (length === null) {
        if (joined.length > MAX_GZIP_HEADER_BYTES) {
          this.failure = new Error("the download is damaged");
          throw this.failure;
        }
        this.headerBuffer = joined;
        return;
      }
      this.headerBuffer = null;
      body = joined.subarray(length);
    }
    const pending = new Uint8Array(Buffer.concat([this.tail, body]));
    const keep = Math.min(GZIP_TRAILER_BYTES, pending.length);
    this.tail = pending.slice(pending.length - keep);
    const ready = pending.subarray(0, pending.length - keep);
    if (ready.length === 0) return;
    try {
      await this.writer.write(ready as Uint8Array<ArrayBuffer>);
    } catch {
      await this.pump;
      throw this.failure ?? new Error("the download is damaged");
    }
  }

  async finish(): Promise<Uint8Array> {
    if (!this.failure && (this.headerBuffer || this.tail.length < GZIP_TRAILER_BYTES)) {
      this.failure = new Error("the download ends too soon");
    }
    if (!this.failure) {
      try {
        await this.writer.close();
      } catch (error) {
        this.failure ??= inflateFailure(error);
      }
    } else {
      await this.writer.abort().catch(() => {});
    }
    await this.pump;
    if (this.failure) throw this.failure;
    const trailer = Buffer.from(this.tail);
    if (trailer.readUInt32LE(0) !== this.crc >>> 0 || trailer.readUInt32LE(4) !== this.expanded % 2 ** 32) {
      throw new Error("the download is damaged");
    }
    if (this.expanded > allowedExpandedBytes(this.compressed)) {
      throw new Error(`the download unpacks to more than ${MAX_ARCHIVE_RATIO} times its size`);
    }
    return this.tar.finish();
  }

  async abort(): Promise<void> {
    await this.writer.abort().catch(() => {});
    await this.pump;
  }
}

export async function fetchManifestJson(
  rawUrl: string,
  opts: DownloadOptions,
): Promise<Record<string, unknown>> {
  const chunks: Uint8Array[] = [];
  await streamDownload(rawUrl, opts, MAX_MANIFEST_BYTES, (chunk) => {
    chunks.push(chunk);
  });
  const text = Buffer.concat(chunks).toString("utf8");
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error("plugin.json is not valid JSON");
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("plugin.json must be a JSON object");
  }
  return parsed as Record<string, unknown>;
}

export function manifestVersionOf(manifest: Record<string, unknown>): number {
  return Number(manifest.manifest ?? 0);
}

export function validateTierManifestRules(
  manifest: Record<string, unknown>,
  expectedSlug: string,
  expectedVersion: string,
  tier: PluginTier,
  reservedPrograms: string[],
): string[] {
  const problems: string[] = [];
  const manifestVersion = manifestVersionOf(manifest);
  if (!Number.isInteger(manifestVersion) || manifestVersion < 0 || manifestVersion > MAX_MANIFEST_VERSION) {
    problems.push(`manifest version must be between 0 and ${MAX_MANIFEST_VERSION}`);
  }
  const identityField = manifest.manifest === 3 ? "id" : "name";
  const identity = manifest[identityField];
  if (typeof identity !== "string" || !isPluginSlug(identity) || identity !== expectedSlug) {
    problems.push(`manifest ${identityField} must match plugin slug ${expectedSlug}`);
  }
  if (typeof manifest.version !== "string" || !isSemver(manifest.version) || manifest.version !== expectedVersion) {
    problems.push(`manifest version must match release version ${expectedVersion}`);
  }
  if (tier === "community") {
    if (manifestVersion !== 3) problems.push("community plugins must be manifest 3 plugins");
    if (manifest.official === true) problems.push("community plugins cannot set official: true");
    if (manifest.alwaysOn === true) problems.push("community plugins cannot set alwaysOn: true");
    if (manifest.autoInstall === true) problems.push("community plugins cannot set autoInstall: true");
    if (manifest.claim === true) problems.push("community plugins cannot claim reserved programs");
    if (Array.isArray(manifest.reservedPrograms) && manifest.reservedPrograms.length > 0) {
      problems.push("community plugins cannot declare reservedPrograms");
    }
    if (Array.isArray(manifest.afterUpdate) && manifest.afterUpdate.length > 0) {
      problems.push("community plugins cannot declare afterUpdate hooks");
    }
    const contributes = (
      manifest.contributes && typeof manifest.contributes === "object" ? manifest.contributes : {}
    ) as Record<string, unknown>;
    const programs = [
      ...(Array.isArray(contributes.programs) ? contributes.programs : []),
      ...(Array.isArray(manifest.programs) ? manifest.programs : []),
    ];
    for (const rawProgram of programs) {
      if (!rawProgram || typeof rawProgram !== "object") continue;
      const program = rawProgram as Record<string, unknown>;
      if (program.claim === true) problems.push("community plugins cannot claim reserved programs");
      if (Array.isArray(program.afterUpdate) && program.afterUpdate.length > 0) {
        problems.push("community plugins cannot declare afterUpdate hooks");
      }
      if (typeof program.name === "string" && reservedPrograms.includes(program.name)) {
        problems.push(`program ${program.name} is reserved for an official plugin`);
      }
    }
  }
  return [...new Set(problems)];
}

export type GitHubReleaseAsset = {
  name: string;
  browser_download_url: string;
  size?: number;
  digest?: string | null;
};

export type GitHubReleasePayload = {
  tag_name: string;
  html_url?: string;
  body?: string;
  published_at?: string;
  assets: GitHubReleaseAsset[];
};

export function inferPlatformFromAssetName(assetName: string): string | null {
  const lower = assetName.toLowerCase();
  if (lower === "install.sh") return "installer";
  if (!ARTIFACT_SUFFIXES.some((suffix) => lower.endsWith(suffix))) return null;
  if (lower.includes("macos-arm64") || lower.includes("darwin-arm64")) return "macos-arm64";
  if (lower.includes("macos-x64") || lower.includes("darwin-x64")) return "macos-x64";
  if (lower.includes("linux-x64") && lower.startsWith("ardia-cli-")) return "linux-x64-standalone";
  if (lower.includes("linux-x64") || lower.includes("linux-amd64")) return "linux-x64";
  if (lower.includes("linux-arm64") || lower.includes("linux-aarch64")) return "linux-arm64";
  if (lower.includes("windows-x64") || lower.includes("win32-x64")) return "windows-x64";
  if (lower.includes("windows-arm64") || lower.includes("win32-arm64")) return "windows-arm64";
  return null;
}

export function selectPlatformAssets<T extends { name: string }>(assets: T[]): { platform: string; asset: T }[] {
  const byPlatform = new Map<string, T>();
  for (const asset of assets) {
    const platform = inferPlatformFromAssetName(asset.name);
    if (!platform || byPlatform.has(platform)) continue;
    byPlatform.set(platform, asset);
  }
  return [...byPlatform.entries()].map(([platform, asset]) => ({ platform, asset }));
}

export function extractVersionFromTag(
  tag: string,
  slug: string,
  opts: { requireSlugPrefix?: boolean } = {},
): string | null {
  const prefixed = [
    tag.startsWith(`${slug}-v`) ? tag.slice(slug.length + 2) : "",
    tag.startsWith(`${slug}-`) ? tag.slice(slug.length + 1) : "",
  ];
  const candidates = opts.requireSlugPrefix
    ? prefixed
    : [tag, ...prefixed, tag.startsWith("v") ? tag.slice(1) : ""];
  for (const candidate of candidates) {
    if (candidate && isSemver(candidate)) return candidate;
  }
  return null;
}

function githubHeaders(token: string | null): Record<string, string> {
  const headers: Record<string, string> = {
    accept: "application/vnd.github+json",
    "user-agent": "Ardia-Marketplace/1",
    "x-github-api-version": "2022-11-28",
  };
  if (token) headers.authorization = `Bearer ${token}`;
  return headers;
}

export async function fetchGitHubReleaseByTag(
  repo: string,
  tag: string,
  token: string | null,
  fetcher: typeof fetch = fetch,
): Promise<GitHubReleasePayload> {
  if (!isGitHubRepo(repo)) throw new Error("sourceRepo must be in owner/repo format");
  const res = await fetcher(
    `https://api.github.com/repos/${repo}/releases/tags/${encodeURIComponent(tag)}`,
    { headers: githubHeaders(token), signal: AbortSignal.timeout(30_000) },
  );
  if (!res.ok) {
    throw new Error(`GitHub release lookup for ${repo}@${tag} failed with HTTP ${res.status}`);
  }
  const data = (await res.json()) as GitHubReleasePayload;
  if (!data || !Array.isArray(data.assets)) {
    throw new Error("GitHub release payload missing assets array");
  }
  return data;
}

export type RepoOwnershipResult =
  | { ok: true; canonicalRepo: string }
  | { ok: false; reason: string };

export async function verifyGitHubRepoOwnership(opts: {
  repo: string;
  githubUserId: string;
  userAccessToken: string | null;
  appToken: string | null;
  fetcher?: typeof fetch;
}): Promise<RepoOwnershipResult> {
  if (!isGitHubRepo(opts.repo)) return { ok: false, reason: "sourceRepo must be in owner/repo format" };
  const doFetch = opts.fetcher ?? fetch;
  const token = opts.userAccessToken ?? opts.appToken;
  let res: Response;
  try {
    res = await doFetch(`https://api.github.com/repos/${opts.repo}`, {
      headers: githubHeaders(token),
      signal: AbortSignal.timeout(15_000),
    });
  } catch {
    return { ok: false, reason: "Could not reach GitHub to verify repository ownership" };
  }
  if (!res.ok) return { ok: false, reason: `GitHub repository ${opts.repo} could not be verified` };
  const data = (await res.json().catch(() => null)) as {
    full_name?: string;
    owner?: { id?: number | string };
    permissions?: { admin?: boolean };
  } | null;
  if (!data) return { ok: false, reason: "GitHub returned an invalid repository payload" };
  const canonicalRepo = typeof data.full_name === "string" && isGitHubRepo(data.full_name) ? data.full_name : opts.repo;
  const ownerMatches = data.owner?.id !== undefined && String(data.owner.id) === String(opts.githubUserId);
  const isAdmin = Boolean(opts.userAccessToken) && data.permissions?.admin === true;
  if (ownerMatches || isAdmin) return { ok: true, canonicalRepo };
  return { ok: false, reason: `Your linked GitHub account does not own or administer ${opts.repo}` };
}

export function extractDigestSha256(digest: string | null | undefined): string | null {
  if (!digest) return null;
  const cleaned = digest.startsWith("sha256:") ? digest.slice(7) : digest;
  return isSha256(cleaned) ? cleaned : null;
}
