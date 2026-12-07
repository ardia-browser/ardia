import { appUrlOrigin } from "./appUrls.ts";
import { displayHost } from "./idn.ts";
import { urlForDisplay } from "./omnibox.ts";
import { searchTerms } from "./searchTerms.ts";

export type PageAddress =
  | { kind: "site"; scheme: string; secure: boolean; host: string; port: string; rest: string; searchTerms: string | null }
  | { kind: "app"; origin: string; rest: string }
  | { kind: "other"; text: string };

export type AddressView = "full" | "trail" | "site";

export type AddressRun = { text: string; strong: boolean };

const AUTHORITY = /^([a-z][a-z0-9+.-]*):\/\/(?:[^/?#@]*@)?(\[[^\]]*\]|[^/?#:]*)(?::0*(\d*))?([\s\S]*)$/i;

const DEFAULT_PORTS: Record<string, string> = { http: "80", https: "443", ws: "80", wss: "443", ftp: "21" };

export function pageAddress(url: string, engineTemplates: readonly string[] = []): PageAddress {
  const origin = appUrlOrigin(url);
  if (origin) return { kind: "app", origin, rest: urlForDisplay(url).slice(origin.length) };
  const match = AUTHORITY.exec(url.trim());
  if (!match || !match[2]) return { kind: "other", text: match ? "" : urlForDisplay(url) };
  const scheme = match[1]!.toLowerCase();
  const port = match[3] && match[3] !== DEFAULT_PORTS[scheme] ? match[3] : "";
  return {
    kind: "site",
    scheme,
    secure: scheme === "https",
    host: displayHost(match[2].toLowerCase()),
    port,
    rest: match[4] === "/" ? "" : match[4]!,
    searchTerms: searchTerms(url, engineTemplates),
  };
}

export function addressSite(address: PageAddress): string {
  if (address.kind === "site") return address.host.replace(/^www\./, "");
  return address.kind === "app" ? address.origin : address.text;
}

function siteRuns(address: Extract<PageAddress, { kind: "site" }>, view: AddressView): AddressRun[] {
  const after = `${address.port ? `:${address.port}` : ""}${address.rest}`;
  if (view === "full") return [{ text: `${address.scheme}://`, strong: false }, { text: address.host, strong: true }, { text: after, strong: false }];
  if (address.searchTerms) return [{ text: address.searchTerms, strong: true }];
  return [{ text: addressSite(address), strong: true }, { text: view === "trail" ? after : "", strong: false }];
}

export function addressRuns(address: PageAddress, view: AddressView): AddressRun[] {
  const runs =
    address.kind === "site"
      ? siteRuns(address, view)
      : address.kind === "app"
        ? [{ text: address.origin, strong: true }, { text: view === "site" ? "" : address.rest, strong: false }]
        : [{ text: address.text, strong: true }];
  return runs.filter((run) => run.text.length > 0);
}

export function addressEditText(url: string, address: PageAddress): string {
  return (address.kind === "site" && address.searchTerms) || url;
}
