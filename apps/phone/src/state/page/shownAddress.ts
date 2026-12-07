import { addressRuns, addressSite } from "@ardia/core/src/address.ts";
import { pageWords } from "../../lib/sharedWords.ts";
import { address } from "../search/omnibox.ts";
import type { BrowserTab } from "../tabs/tabModels.ts";

export type BarAddress = { tabId: string; label: string; trail: string; insecure: boolean; isPrivate: boolean; iconUrl: string | null; pageUrl: string | null };

type ShownTab = Pick<BrowserTab, "id" | "url" | "title" | "isPrivate" | "faviconUrl">;

export function barAddress(tab: ShownTab): BarAddress {
  const page = address(tab.url);
  const [label, ...trail] = addressRuns(page, "trail");
  return {
    tabId: tab.id,
    label: label?.text || tab.title || pageWords.untitledTab,
    trail: label ? trail.map((run) => run.text).join("") : "",
    insecure: page.kind === "site" && page.scheme === "http",
    isPrivate: tab.isPrivate,
    iconUrl: tab.faviconUrl,
    pageUrl: tab.url || null,
  };
}

export const spokenAddress = (shown: BarAddress | null): string => (shown ? [shown.isPrivate ? "Incognito" : null, shown.insecure ? "Not Secure" : null, shown.label].filter(Boolean).join(", ") : "");

export function siteHost(url: string): string | null {
  const page = address(url);
  return page.kind === "other" ? null : addressSite(page) || null;
}
