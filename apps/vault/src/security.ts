import { isIP } from "node:net";
import type { ServerRequest } from "srvx";

export const MAX_BODY_BYTES = 2 * 1024 * 1024;
export const MAX_INFLIGHT_BODY_BYTES = 16 * 1024 * 1024;
export const MAX_INFLIGHT_BODIES = 64;
export const MAX_RATE_KEYS = 50_000;

export class BodyBudget {
  readonly maxBytes: number;
  readonly maxActive: number;
  used = 0;
  active = 0;

  constructor(maxBytes = MAX_INFLIGHT_BODY_BYTES, maxActive = MAX_INFLIGHT_BODIES) {
    this.maxBytes = maxBytes;
    this.maxActive = maxActive;
  }

  enter(): boolean {
    if (this.active >= this.maxActive) return false;
    this.active += 1;
    return true;
  }

  reserve(bytes: number): boolean {
    if (bytes < 0 || this.used + bytes > this.maxBytes) return false;
    this.used += bytes;
    return true;
  }

  leave(bytes: number): void {
    this.active = Math.max(0, this.active - 1);
    this.used = Math.max(0, this.used - bytes);
  }
}

export const SECURITY_HEADERS: Record<string, string> = {
  "cache-control": "no-store",
  pragma: "no-cache",
  "x-content-type-options": "nosniff",
  "x-frame-options": "DENY",
  "referrer-policy": "no-referrer",
  "content-security-policy": "default-src 'none'; frame-ancestors 'none'",
  "cross-origin-resource-policy": "same-origin",
  "permissions-policy": "interest-cohort=()",
};

export class RateLimiter {
  limit: number;
  windowMs: number;
  now: () => number;
  maxKeys: number;
  hits = new Map<string, { start: number; count: number }>();

  constructor(limit: number, windowMs: number, now: () => number = Date.now, maxKeys = MAX_RATE_KEYS) {
    this.limit = limit;
    this.windowMs = windowMs;
    this.now = now;
    this.maxKeys = maxKeys;
  }

  private makeRoom(now: number): void {
    for (const [known, entry] of this.hits) if (now - entry.start >= this.windowMs) this.hits.delete(known);
    for (const known of this.hits.keys()) {
      if (this.hits.size < this.maxKeys) return;
      this.hits.delete(known);
    }
  }

  take(key: string): { ok: boolean; retryAfter: number } {
    const now = this.now();
    const entry = this.hits.get(key);
    if (!entry || now - entry.start >= this.windowMs) {
      this.hits.delete(key);
      if (this.hits.size >= this.maxKeys) this.makeRoom(now);
      this.hits.set(key, { start: now, count: 1 });
      return { ok: true, retryAfter: 0 };
    }
    entry.count += 1;
    if (entry.count <= this.limit) return { ok: true, retryAfter: 0 };
    return { ok: false, retryAfter: Math.ceil((entry.start + this.windowMs - now) / 1000) };
  }
}

export function clientIp(request: ServerRequest, trustedHeader?: string): string | null {
  const socket = request.ip && isIP(request.ip) ? request.ip : null;
  if (!trustedHeader) return socket;
  const hops = (request.headers.get(trustedHeader) ?? "").split(",").map((hop) => hop.trim()).filter(Boolean);
  const nearest = hops[hops.length - 1];
  return nearest && isIP(nearest) ? nearest : socket;
}

export function forwardedHeaders(headers: Headers, ip: string | null): Headers {
  const out = new Headers(headers);
  out.delete("x-forwarded-for");
  if (ip) out.set("x-forwarded-for", ip);
  return out;
}

export function json(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json", ...headers } });
}

export function corsHeaders(origin: string | null, allowed: Set<string>): Record<string, string> | null {
  if (!origin || !allowed.has(origin)) return null;
  return {
    "access-control-allow-origin": origin,
    "access-control-allow-credentials": "true",
    "access-control-allow-headers": "authorization, content-type",
    "access-control-allow-methods": "GET, POST, PUT, DELETE, OPTIONS",
    "access-control-expose-headers": "set-auth-token",
    "access-control-max-age": "600",
    vary: "Origin",
  };
}

export function secured(response: Response, extra: Record<string, string> | null, https: boolean): Response {
  const headers = new Headers(response.headers);
  for (const [name, value] of Object.entries(SECURITY_HEADERS)) headers.set(name, value);
  if (https) headers.set("strict-transport-security", "max-age=63072000; includeSubDomains");
  headers.delete("access-control-allow-origin");
  headers.delete("access-control-allow-credentials");
  if (extra) for (const [name, value] of Object.entries(extra)) headers.set(name, value);
  headers.delete("x-powered-by");
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

export type BoundedResult =
  | { ok: true; request: Request; release: () => void }
  | { ok: false; status: 413 | 503 };

const NOOP = () => {};

export async function bounded(
  request: Request,
  headers: Headers = request.headers,
  max = MAX_BODY_BYTES,
  budget?: BodyBudget,
): Promise<BoundedResult> {
  if (request.method === "GET" || request.method === "HEAD" || !request.body) {
    return { ok: true, request: new Request(request.url, { method: request.method, headers }), release: NOOP };
  }
  const declared = Number(request.headers.get("content-length") ?? "NaN");
  if (Number.isFinite(declared) && declared > max) {
    await request.body.cancel().catch(() => {});
    return { ok: false, status: 413 };
  }
  if (budget && ((Number.isFinite(declared) && declared > 0 && budget.used + declared > budget.maxBytes) || !budget.enter())) {
    await request.body.cancel().catch(() => {});
    return { ok: false, status: 503 };
  }
  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  let reserved = 0;
  let released = false;
  const release = () => {
    if (released) return;
    released = true;
    if (budget) budget.leave(reserved);
  };
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > max) {
        await reader.cancel().catch(() => {});
        release();
        return { ok: false, status: 413 };
      }
      if (budget && !budget.reserve(value.byteLength)) {
        await reader.cancel().catch(() => {});
        release();
        return { ok: false, status: 503 };
      }
      reserved += value.byteLength;
      chunks.push(value);
    }
    const body = new Uint8Array(size);
    let at = 0;
    for (const chunk of chunks) {
      body.set(chunk, at);
      at += chunk.byteLength;
    }
    return { ok: true, request: new Request(request.url, { method: request.method, headers, body }), release };
  } catch (error) {
    await reader.cancel().catch(() => {});
    release();
    throw error;
  }
}
