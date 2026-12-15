import { createHash, createHmac, createPrivateKey, createPublicKey, sign, timingSafeEqual, verify } from "node:crypto";

export const CATALOG_DOMAIN_SEPARATOR = "ardia-marketplace-v1\0";
export const CATALOG_SIGNATURE_HEADER = "x-ardia-catalog-signature";

export function sha256Hex(input: Uint8Array | string): string {
  return createHash("sha256").update(input).digest("hex");
}

export function signCatalogPayload(payloadJson: string, privateKeyPem: string): string {
  const key = createPrivateKey(privateKeyPem);
  const message = Buffer.concat([
    Buffer.from(CATALOG_DOMAIN_SEPARATOR, "utf8"),
    Buffer.from(payloadJson, "utf8"),
  ]);
  return sign(null, message, key).toString("base64");
}

export function verifyCatalogSignature(
  payloadJson: string,
  signatureBase64: string,
  publicKeyPem: string,
): boolean {
  try {
    const key = createPublicKey(publicKeyPem);
    const message = Buffer.concat([
      Buffer.from(CATALOG_DOMAIN_SEPARATOR, "utf8"),
      Buffer.from(payloadJson, "utf8"),
    ]);
    const signature = Buffer.from(signatureBase64, "base64");
    return verify(null, message, key, signature);
  } catch {
    return false;
  }
}

export function rawPublicKeyHex(publicKeyPem: string): string {
  const spkiDer = createPublicKey(publicKeyPem).export({ type: "spki", format: "der" });
  return spkiDer.subarray(spkiDer.length - 32).toString("hex");
}

export function verifyGitHubWebhookSignature(
  rawBody: string,
  signatureHeader: string | null,
  secret: string,
): boolean {
  if (!signatureHeader || !signatureHeader.startsWith("sha256=")) return false;
  const expected = `sha256=${createHmac("sha256", secret).update(rawBody).digest("hex")}`;
  const a = Buffer.from(signatureHeader, "utf8");
  const b = Buffer.from(expected, "utf8");
  if (a.length !== b.length) return false;
  return timingSafeEqual(a, b);
}
