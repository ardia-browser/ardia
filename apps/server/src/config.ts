import { createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";

export type KeyMaterial = {
  keyId: string;
  privateKeyPem: string;
  publicKeyPem: string;
};

export type ServerConfig = {
  port: number;
  host: string;
  publicUrl: string;
  trustedOrigins: string[];
  databaseUrl: string | null;
  pgliteDir: string | null;
  betterAuthSecret: string;
  internalAuthSecret: string;
  ownerEmails: string[];
  googleClientId: string | null;
  googleClientSecret: string | null;
  githubClientId: string | null;
  githubClientSecret: string | null;
  githubApiToken: string | null;
  githubWebhookSecret: string | null;
  officialKey: KeyMaterial;
  communityKey: KeyMaterial;
  dashboardPublicUrl: string | null;
  authCookieDomain: string | null;
  discordBotEnabled: boolean;
  allowInsecureTestUrls: boolean;
  vaultClientIpHeader: string | null;
  vaultRequireEmailVerification: boolean;
  vaultVerificationWebhook: string | null;
  vaultVerificationWebhookToken: string;
};

function ephemeralEd25519(keyId: string): KeyMaterial {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  return {
    keyId,
    privateKeyPem: privateKey.export({ type: "pkcs8", format: "pem" }).toString(),
    publicKeyPem: publicKey.export({ type: "spki", format: "pem" }).toString(),
  };
}

function assertKeyPair(prefix: string, material: KeyMaterial): void {
  const probe = Buffer.from(`ardia-key-pair-probe:${material.keyId}`, "utf8");
  let matches = false;
  try {
    const signature = sign(null, probe, createPrivateKey(material.privateKeyPem));
    matches = verify(null, probe, createPublicKey(material.publicKeyPem), signature);
  } catch {
    matches = false;
  }
  if (!matches) {
    throw new Error(`${prefix}_PRIVATE_KEY and ${prefix}_PUBLIC_KEY are not a matching Ed25519 key pair`);
  }
}

function keyMaterialFromEnv(
  env: Record<string, string | undefined>,
  prefix: string,
  defaultKeyId: string,
  production: boolean,
): KeyMaterial {
  const keyId = env[`${prefix}_KEY_ID`]?.trim() || defaultKeyId;
  const privateKeyPem = env[`${prefix}_PRIVATE_KEY`]?.replace(/\\n/g, "\n").trim();
  const publicKeyPem = env[`${prefix}_PUBLIC_KEY`]?.replace(/\\n/g, "\n").trim();
  if (privateKeyPem && publicKeyPem) {
    const material = { keyId, privateKeyPem, publicKeyPem };
    assertKeyPair(prefix, material);
    return material;
  }
  if (production) {
    throw new Error(`${prefix}_PRIVATE_KEY and ${prefix}_PUBLIC_KEY are required in production`);
  }
  return ephemeralEd25519(keyId);
}

function requiredInProduction(
  env: Record<string, string | undefined>,
  name: string,
  production: boolean,
  developmentFallback: string,
): string {
  const value = env[name]?.trim();
  if (value) return value;
  if (production) throw new Error(`${name} is required in production`);
  return developmentFallback;
}

function pgUrlFromEnv(env: Record<string, string | undefined>): string | null {
  if (env.DATABASE_URL?.trim()) return env.DATABASE_URL.trim();
  const host = env.PGHOST?.trim();
  if (!host) return null;
  const port = env.PGPORT?.trim() || "5432";
  const user = encodeURIComponent(env.PGUSER?.trim() || "ardia");
  const password = encodeURIComponent(env.PGPASSWORD ?? "");
  const db = encodeURIComponent(env.PGDATABASE?.trim() || "ardia");
  return `postgres://${user}:${password}@${host}:${port}/${db}`;
}

export function loadConfig(env: Record<string, string | undefined> = process.env): ServerConfig {
  const port = Number.parseInt(env.PORT || "3000", 10);
  const host = env.HOST?.trim() || "0.0.0.0";
  const publicUrl = (env.PUBLIC_URL || env.BETTER_AUTH_URL || `http://localhost:${port}`).replace(/\/+$/, "");
  const trustedRaw = env.TRUSTED_ORIGINS?.split(",").map((s) => s.trim()).filter(Boolean) ?? [];
  const trustedOrigins = Array.from(new Set([publicUrl, ...trustedRaw]));
  const production = env.NODE_ENV === "production";
  const betterAuthSecret = requiredInProduction(
    env,
    "BETTER_AUTH_SECRET",
    production,
    "ardia-dev-better-auth-secret-local-only-32chars",
  );
  const internalAuthSecret = requiredInProduction(
    env,
    "INTERNAL_AUTH_SECRET",
    production,
    "ardia-dev-internal-auth-secret-local-only-32chars",
  );
  if (production && internalAuthSecret === betterAuthSecret) {
    throw new Error("INTERNAL_AUTH_SECRET must differ from BETTER_AUTH_SECRET");
  }
  if (production && env.MARKETPLACE_ALLOW_INSECURE_TEST_URLS === "1") {
    throw new Error("MARKETPLACE_ALLOW_INSECURE_TEST_URLS must not be set in production");
  }
  const databaseUrl = pgUrlFromEnv(env);
  if (production && !databaseUrl) {
    throw new Error("DATABASE_URL or PGHOST is required in production");
  }
  const ownerEmails = (env.OWNER_EMAILS ?? "")
    .split(",")
    .map((e) => e.trim().toLowerCase())
    .filter(Boolean);
  const vaultClientIpHeader = env.VAULT_CLIENT_IP_HEADER?.trim().toLowerCase() || null;
  if (vaultClientIpHeader !== null && !/^[a-z0-9-]{1,64}$/.test(vaultClientIpHeader)) {
    throw new Error("VAULT_CLIENT_IP_HEADER must be a header name like fly-client-ip");
  }
  const vaultRequireEmailVerification = ["1", "true"].includes(
    (env.VAULT_REQUIRE_EMAIL_VERIFICATION ?? "").trim().toLowerCase(),
  );
  const vaultVerificationWebhook = env.VAULT_VERIFICATION_WEBHOOK?.trim() || null;
  if (vaultVerificationWebhook && !/^https:\/\/[^\s]+$/.test(vaultVerificationWebhook)) {
    throw new Error("VAULT_VERIFICATION_WEBHOOK must be an https URL");
  }
  const vaultVerificationWebhookToken = env.VAULT_VERIFICATION_WEBHOOK_TOKEN?.trim() ?? "";
  if (vaultVerificationWebhook && vaultVerificationWebhookToken.length < 32) {
    throw new Error("VAULT_VERIFICATION_WEBHOOK_TOKEN must be at least 32 characters");
  }
  if (vaultRequireEmailVerification && !vaultVerificationWebhook) {
    throw new Error("VAULT_REQUIRE_EMAIL_VERIFICATION needs VAULT_VERIFICATION_WEBHOOK to send the links");
  }

  return {
    port: Number.isFinite(port) && port >= 0 ? port : 3000,
    host,
    publicUrl,
    trustedOrigins,
    databaseUrl,
    pgliteDir: env.PGLITE_DIR?.trim() || null,
    betterAuthSecret,
    internalAuthSecret,
    ownerEmails,
    googleClientId: env.GOOGLE_CLIENT_ID?.trim() || null,
    googleClientSecret: env.GOOGLE_CLIENT_SECRET?.trim() || null,
    githubClientId: env.GITHUB_CLIENT_ID?.trim() || null,
    githubClientSecret: env.GITHUB_CLIENT_SECRET?.trim() || null,
    githubApiToken: env.GITHUB_API_TOKEN?.trim() || env.GITHUB_TOKEN?.trim() || null,
    githubWebhookSecret: env.MARKETPLACE_GITHUB_WEBHOOK_SECRET?.trim() || null,
    officialKey: keyMaterialFromEnv(env, "MARKETPLACE_OFFICIAL", "official-2026-01", production),
    communityKey: keyMaterialFromEnv(env, "MARKETPLACE_COMMUNITY", "community-2026-01", production),
    dashboardPublicUrl: env.DASHBOARD_PUBLIC_URL?.trim().replace(/\/+$/, "") || null,
    authCookieDomain: env.AUTH_COOKIE_DOMAIN?.trim() || null,
    discordBotEnabled: Boolean(env.DISCORD_BOT_TOKEN?.trim()) && env.DISCORD_BOT_DISABLED !== "1",
    allowInsecureTestUrls: env.MARKETPLACE_ALLOW_INSECURE_TEST_URLS === "1",
    vaultClientIpHeader,
    vaultRequireEmailVerification,
    vaultVerificationWebhook,
    vaultVerificationWebhookToken,
  };
}
