import { toBase64 } from "../../shared/bytes";

const VIEWABLE = new Set([
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "image/heic",
  "image/avif",
  "application/pdf",
  "video/mp4",
  "video/quicktime",
  "video/webm",
  "audio/mpeg",
  "audio/mp4",
  "audio/wav",
  "text/plain",
]);

export const SVG_TYPE = "image/svg+xml";

export function inertType(type: string): string {
  const bare = type.split(";")[0]!.trim().toLowerCase();
  return VIEWABLE.has(bare) ? bare : "application/octet-stream";
}

export function fileObjectUrl(bytes: Uint8Array, type: string): string {
  if (type.split(";")[0]!.trim().toLowerCase() === SVG_TYPE) return `data:${SVG_TYPE};base64,${toBase64(bytes)}`;
  return URL.createObjectURL(new Blob([bytes as BlobPart], { type: inertType(type) }));
}

export function openStoredFile(url: string, name: string) {
  if (url.startsWith("data:")) {
    const link = document.createElement("a");
    link.href = url;
    link.download = name;
    link.rel = "noopener";
    document.body.appendChild(link);
    link.click();
    link.remove();
    return;
  }
  window.open(url, "_blank", "noopener");
}
