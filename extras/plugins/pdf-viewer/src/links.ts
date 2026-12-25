import { pageFragment, schemeOf, stripUrl } from "./detect.ts";

export type LinkTarget = { kind: "web"; url: string } | { kind: "copy"; text: string } | { kind: "page"; page: number };

const SITE = /^(?:[a-z0-9-]+\.)+[a-z]{2,}(?::\d+)?(?=[/?#]|$)/i;
const FILE = /\.(?:pdf|html?|php|aspx?|docx?|xlsx?|pptx?|txt|zip|png|jpe?g)$/i;
const MAIL = /^[^\s@/:?#]+@(?:[a-z0-9-]+\.)+[a-z]{2,}$/i;

function readable(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}

export function joinUrl(base: string, relative: string): string | null {
  const scheme = schemeOf(base);
  if (scheme !== "http:" && scheme !== "https:") return null;
  if (relative.startsWith("//")) return scheme + relative;
  const origin = /^[a-z]+:\/\/[^/?#]+/i.exec(base)?.[0];
  if (!origin) return null;
  const from = stripUrl(base).slice(origin.length) || "/";
  if (relative.startsWith("?")) return origin + from + relative;
  const cut = relative.search(/[?#]/);
  const path = cut < 0 ? relative : relative.slice(0, cut);
  const parts: string[] = [];
  for (const part of (path.startsWith("/") ? path : from.slice(0, from.lastIndexOf("/") + 1) + path).split("/").slice(1)) {
    if (part === "..") parts.pop();
    else if (part !== ".") parts.push(part);
  }
  return `${origin}/${parts.join("/")}${cut < 0 ? "" : relative.slice(cut)}`;
}

export function linkTarget(raw: string, base: string): LinkTarget | null {
  const text = [...raw].filter((char) => char >= " " && char !== "\u007f").join("").trim();
  if (!text) return null;
  if (text.startsWith("#")) {
    const page = pageFragment(text);
    return page === null ? null : { kind: "page", page };
  }
  if (MAIL.test(text)) return { kind: "copy", text };
  const site = SITE.exec(text)?.[0];
  if (site && !FILE.test(site)) return { kind: "web", url: `https://${text}` };
  const scheme = schemeOf(text);
  if (scheme === "http:" || scheme === "https:") return { kind: "web", url: text };
  if (scheme === "mailto:" || scheme === "tel:") {
    const address = readable(stripUrl(text).slice(scheme.length)).trim();
    return address ? { kind: "copy", text: address } : null;
  }
  if (scheme) return null;
  const url = joinUrl(base, text);
  return url ? { kind: "web", url } : null;
}
