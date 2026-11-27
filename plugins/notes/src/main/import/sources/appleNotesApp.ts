import { fromBase64 } from "../../../shared/bytes";
import { parseHtml } from "../html";
import { para, textOf, type Block, type ImportNode } from "../ir";
import { IMPORT_LIMITS, ImportError } from "../limits";
import type { Plan } from "../write";

export type AppleNotesFolder = { id: string; name: string; account: string; parent: string; count: number };
export type AppleNotesNote = { id: string; name: string; created: number; modified: number; locked: boolean; body: string; tooLarge?: boolean } | { id: string; unread: true };

type ReadNote = Exclude<AppleNotesNote, { unread: true }>;

export type AppleNotesApi = {
  folders(): Promise<AppleNotesFolder[]>;
  notes(folder: string, options: { offset: number; limit: number }): Promise<{ total: number; notes: AppleNotesNote[]; next?: number | null }>;
};

const WINDOW = 50;
const KEPT_BODY_BYTES = 24 * 1024 * 1024;
const DATA_IMAGE = /^data:image\/(png|jpe?g|gif|webp|heic|tiff|bmp);base64,/i;

const RECENTLY_DELETED = new Set(["recently deleted", "zuletzt gelöscht", "supprimés récemment", "eliminados recientemente", "eliminati di recente"]);

const isUnread = (note: AppleNotesNote): note is { id: string; unread: true } => (note as { unread?: unknown }).unread === true;

type Listed = { id: string; index: number; name: string; created: number };

export async function appleNotesPlan(api: AppleNotesApi): Promise<Plan & { total: number }> {
  const folders = (await api.folders()).filter((f) => !RECENTLY_DELETED.has(f.name.trim().toLowerCase()));
  const accounts = [...new Set(folders.map((f) => f.account))];
  const nodes: ImportNode[] = [];
  const known = new Set(folders.map((f) => f.id));
  if (accounts.length > 1) for (const account of accounts) nodes.push({ key: `account:${account}`, parent: null, title: account || "Notes", icon: "🗂️", kind: "page", blocks: [] });
  const kept = new Map<string, ReadNote>();
  let keptBytes = 0;
  let total = 0;
  let warnings = 0;
  const keep = (note: ReadNote) => {
    const size = note.body.length * 2;
    if (keptBytes + size > KEPT_BODY_BYTES) return;
    kept.set(note.id, note);
    keptBytes += size;
  };
  const list = async (folder: string, count: number): Promise<Listed[]> => {
    const out: Listed[] = [];
    for (let offset = 0; offset < count; ) {
      const page = await api.notes(folder, { offset, limit: WINDOW });
      if (!page.notes.length) break;
      page.notes.forEach((note, i) => {
        if (offset + i >= count) return;
        if (isUnread(note)) {
          warnings++;
          return;
        }
        out.push({ id: note.id, index: offset + i, name: note.name, created: note.created });
        keep(note);
      });
      const next = typeof page.next === "number" && page.next > offset ? page.next : offset + page.notes.length;
      if (next >= Math.min(count, page.total)) break;
      offset = next;
    }
    return out;
  };
  const fetchNote = async (folder: string, wanted: Listed): Promise<ReadNote | null> => {
    const hit = kept.get(wanted.id);
    if (hit) {
      kept.delete(wanted.id);
      keptBytes -= hit.body.length * 2;
      return hit;
    }
    const page = await api.notes(folder, { offset: wanted.index, limit: WINDOW });
    let found: ReadNote | null = null;
    for (const note of page.notes) {
      if (isUnread(note)) continue;
      if (note.id === wanted.id) found = note;
      else keep(note);
    }
    return found;
  };
  for (const folder of folders) {
    const folderKey = `folder:${folder.id}`;
    const parent = folder.parent && known.has(folder.parent) ? `folder:${folder.parent}` : accounts.length > 1 ? `account:${folder.account}` : null;
    nodes.push({ key: folderKey, parent, title: folder.name || "Notes", icon: "📁", kind: "page", blocks: [] });
    const count = Math.min(folder.count, IMPORT_LIMITS.pages);
    if (count === 0) continue;
    for (const listed of await list(folder.id, count)) {
      if (total >= IMPORT_LIMITS.pages) throw new ImportError(`Notes holds more than ${IMPORT_LIMITS.pages.toLocaleString("en-US")} notes; import a folder at a time.`);
      total++;
      const node: ImportNode = { key: `note:${folder.id}:${listed.id}`, parent: folderKey, title: listed.name || "Untitled", kind: "page", path: `${folder.name}/${listed.name}`, createdAt: listed.created || undefined };
      node.load = async (): Promise<Block[]> => {
        const note = await fetchNote(folder.id, listed);
        if (!note) throw new ImportError(`${listed.name || "A note"} moved or changed in Apple Notes while it was being imported.`);
        if (note.name) node.title = note.name;
        if (note.created) node.createdAt = note.created;
        if (note.locked) {
          warnings++;
          return [{ type: "callout", props: { icon: "🔒" }, content: [{ t: "text", text: "This note is locked in Apple Notes, so its text wasn't imported." }] }];
        }
        if (note.tooLarge) {
          warnings++;
          return [{ type: "callout", props: { icon: "📦" }, content: [{ t: "text", text: "This note is too large to import from Apple Notes, so its text wasn't imported." }] }];
        }
        const blocks = parseHtml(note.body);
        const first = blocks[0];
        if (first && (first.type === "heading" || first.type === "paragraph") && textOf(first.content).trim() === note.name.trim()) blocks.shift();
        return blocks.length ? blocks : [para("")];
      };
      nodes.push(node);
    }
  }
  return {
    total,
    nodes: nodes.length ? nodes : [{ key: "empty", parent: null, title: "Nothing to import", kind: "page", blocks: [para("Notes has no notes to import.")] }],
    link: () => null,
    asset: (src) => (DATA_IMAGE.test(src) && src.length <= (IMPORT_LIMITS.attachmentBytes * 4) / 3 + 64 ? src : null),
    assetName: (path) => `image.${(DATA_IMAGE.exec(path)?.[1] ?? "png").toLowerCase().replace("jpeg", "jpg")}`,
    assetSize: (path) => Math.floor(((path.length - path.indexOf(",") - 1) * 3) / 4),
    readAsset: async (path) => fromBase64(path.slice(path.indexOf(",") + 1)),
    get warnings() {
      return warnings;
    },
  };
}
