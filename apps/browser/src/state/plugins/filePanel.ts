import { isFields } from "../../lib/decode";
import type { PluginFolderIdentity } from "../../platform/plugins";
import { folderIdentityOf } from "./folderGrants";

const FILE_URL = /^file:\/\/(?:localhost)?(\/[^?#]*)$/i;

export const fileUrlPath = (url: string): string | null => {
  if (url.startsWith("/")) return url;
  const m = FILE_URL.exec(url);
  if (!m) return null;
  try {
    const path = decodeURIComponent(m[1]!);
    return path.includes("\u0000") ? null : path;
  } catch {
    return null;
  }
};

export type PanelIdentity = { file: PluginFolderIdentity; parent: PluginFolderIdentity } | null;

export const sameIdentity = (a: PluginFolderIdentity | null, b: PluginFolderIdentity | null) => !!a && !!b && a.device === b.device && a.inode === b.inode;

export function panelAnswers(raw: unknown): { url: string; panel: PanelIdentity | "unknown" }[] {
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((entry) => {
    if (!isFields(entry) || typeof entry.url !== "string") return [];
    const file = folderIdentityOf(entry);
    const parent = folderIdentityOf({ device: entry.parentDevice, inode: entry.parentInode });
    return [{ url: entry.url, panel: file && parent ? { file, parent } : ("unknown" as const) }];
  });
}
