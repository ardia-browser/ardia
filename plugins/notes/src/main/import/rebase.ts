import * as Y from "yjs";
import { hex } from "../../shared/bytes";
import { blocksOf } from "../../shared/model";
import { Sha256 } from "../sha256";

const BASE_KEY = "imported";
const QUIET_VALUES = new Set(["default", "left", "false", ""]);

export const printOf = (text: string): string => hex(new Sha256().update(new TextEncoder().encode(text)).digest().subarray(0, 8));

export function stableJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stableJson).join(",")}]`;
  if (value && typeof value === "object" && !(value instanceof Uint8Array))
    return `{${Object.keys(value as Record<string, unknown>)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${stableJson((value as Record<string, unknown>)[k])}`)
      .join(",")}}`;
  return JSON.stringify(value ?? null) ?? "null";
}

function canonical(node: unknown): string {
  if (node instanceof Y.XmlText) return stableJson(node.toDelta());
  if (!(node instanceof Y.XmlElement)) return "";
  const attrs = Object.entries(node.getAttributes() as Record<string, unknown>)
    .filter(([k, v]) => k !== "id" && v !== null && v !== undefined && !QUIET_VALUES.has(String(v)))
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([k, v]) => `${k}=${stableJson(v)}`)
    .join(" ");
  return `<${node.nodeName} ${attrs}>${node.toArray().map(canonical).join("")}</>`;
}

function emptyBlock(node: unknown): boolean {
  if (!(node instanceof Y.XmlElement) || node.nodeName !== "blockContainer" || node.length !== 1) return false;
  const content = node.get(0);
  return content instanceof Y.XmlElement && content.nodeName === "paragraph" && content.toArray().every((c) => c instanceof Y.XmlText && c.length === 0);
}

function topPart(top: unknown): string {
  if (top instanceof Y.XmlElement && top.nodeName === "blockGroup") {
    const kids = top.toArray();
    while (kids.length && emptyBlock(kids[kids.length - 1])) kids.pop();
    return kids.map(canonical).join("");
  }
  return canonical(top);
}

export function bodyPrint(fragment: Y.XmlFragment): string {
  return printOf(fragment.toArray().map(topPart).join(""));
}

export const EMPTY_BODY = printOf("");

export const IMPORT_SEEDS = "importSeeds";

type Seed = { print: string; client: number; clock: number; by?: string };

const itemKey = (node: unknown) => {
  const id = (node as { _item?: { id?: { client: number; clock: number } } })._item?.id;
  return id ? `${id.client}:${id.clock}` : "";
};

function randomSeedId(): string {
  const bytes = new Uint8Array(8);
  globalThis.crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export function writeFirstBody(doc: Y.Doc, print: string, fill: (fragment: Y.XmlFragment) => void, by = "") {
  const fragment = blocksOf(doc);
  doc.transact(() => {
    const before = fragment.length;
    fill(fragment);
    if (fragment.length !== before + 1) return;
    const group = fragment.get(0);
    const key = itemKey(group).split(":");
    if (key.length !== 2) return;
    const seed: Seed = { print, client: Number(key[0]), clock: Number(key[1]), ...(by ? { by } : {}) };
    doc.getMap<Seed>(IMPORT_SEEDS).set(randomSeedId(), seed);
  });
}

export function removesTopGroup(doc: Y.Doc, updates: Uint8Array[]): boolean {
  const fragment = blocksOf(doc);
  if (!fragment.length) return false;
  const tops = fragment.toArray().map((node) => (node as { _item?: { id?: { client: number; clock: number } } })._item?.id).filter((id): id is { client: number; clock: number } => !!id);
  if (!tops.length) return false;
  for (const update of updates) {
    let deletes: Map<number, { clock: number; len: number }[]>;
    try {
      deletes = Y.decodeUpdate(update).ds.clients as Map<number, { clock: number; len: number }[]>;
    } catch {
      continue;
    }
    for (const id of tops) for (const range of deletes.get(id.client) ?? []) if (id.clock >= range.clock && id.clock < range.clock + range.len) return true;
  }
  return false;
}

export function takeExtraCopies(doc: Y.Doc, by: string): Y.XmlElement[] {
  if (!by || !doc.share.has(IMPORT_SEEDS)) return [];
  const fragment = blocksOf(doc);
  if (fragment.length < 2) return [];
  const present = new Map(fragment.toArray().map((node) => [itemKey(node), node]));
  const seeds = doc.getMap<Seed>(IMPORT_SEEDS);
  const seeded: { id: string; seed: Seed; node: Y.XmlElement }[] = [];
  seeds.forEach((seed, id) => {
    const node = seed && typeof seed === "object" ? present.get(`${seed.client}:${seed.clock}`) : undefined;
    if (node instanceof Y.XmlElement && node.nodeName === "blockGroup") seeded.push({ id, seed, node });
  });
  if (seeded.length < 2) return [];
  seeded.sort((a, b) => (a.id < b.id ? -1 : 1));
  const moving = seeded.slice(1).filter((s) => s.seed.by === by && printOf(topPart(s.node)) === s.seed.print);
  if (!moving.length) return [];
  const copies = moving.map((s) => s.node.clone());
  doc.transact(() => {
    for (const s of moving) {
      const at = fragment.toArray().indexOf(s.node);
      if (at >= 0) fragment.delete(at, 1);
      seeds.delete(s.id);
    }
  });
  return copies;
}

export function importedCopies(doc: Y.Doc): number {
  if (!doc.share.has(IMPORT_SEEDS)) return 0;
  const present = new Set(blocksOf(doc).toArray().map(itemKey));
  let copies = 0;
  doc.getMap<Seed>(IMPORT_SEEDS).forEach((seed) => {
    if (seed && typeof seed === "object" && present.has(`${seed.client}:${seed.clock}`)) copies++;
  });
  return copies;
}
