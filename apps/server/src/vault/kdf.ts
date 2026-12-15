import { createHmac } from "node:crypto";

export const KDF_ALGORITHM = "pbkdf2-sha256";
export const MIN_KDF_ITERATIONS = 600_000;
export const MAX_KDF_ITERATIONS = 10_000_000;
export const DEFAULT_KDF_ITERATIONS = 600_000;
export const VERIFICATION_HOURS = 24;
export const UNVERIFIED_RECLAIM_MS = VERIFICATION_HOURS * 60 * 60 * 1000;

export type Kdf = { algorithm: typeof KDF_ALGORITHM; iterations: number; salt: string };

export type VerificationMessage = { email: string; url: string };

export type VerificationSender = (message: VerificationMessage) => Promise<void>;

export function parseKdf(raw: unknown): Kdf | null {
  if (typeof raw !== "string" || raw.length > 512) return null;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return null;
  }
  const kdf = (value ?? {}) as Record<string, unknown>;
  if (kdf.algorithm !== KDF_ALGORITHM || !Number.isInteger(kdf.iterations)) return null;
  const iterations = kdf.iterations as number;
  if (iterations < MIN_KDF_ITERATIONS || iterations > MAX_KDF_ITERATIONS) return null;
  if (typeof kdf.salt !== "string" || !/^[A-Za-z0-9_-]{22,86}$/.test(kdf.salt)) return null;
  return { algorithm: KDF_ALGORITHM, iterations, salt: kdf.salt };
}

export function decoyKdf(secret: string, email: string): Kdf {
  const salt = createHmac("sha256", secret).update(`prelogin|${email}`).digest().subarray(0, 16).toString("base64url");
  return { algorithm: KDF_ALGORITHM, iterations: DEFAULT_KDF_ITERATIONS, salt };
}

export async function validVaultSignUpEmail(request: Request): Promise<string | null> {
  try {
    const body = (await request.clone().json()) as Record<string, unknown>;
    if (typeof body.email !== "string") return null;
    const email = body.email.trim().toLowerCase();
    if (email.length < 3 || email.length > 320 || !email.includes("@")) return null;
    if (typeof body.name !== "string" || !body.name.trim()) return null;
    if (typeof body.password !== "string" || body.password.length !== 43) return null;
    if (!parseKdf(body.kdf)) return null;
    return email;
  } catch {
    return null;
  }
}
