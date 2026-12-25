import type { Tile } from "./types.ts";

const BYTES_PER_PIXEL = 4;

export function tileBytes(tile: Pick<Tile, "path" | "w" | "h">): number {
  return tile.path ? tile.w * tile.h * BYTES_PER_PIXEL : 0;
}

export class TileMap extends Map<string, Tile> {
  private readonly pages = new Map<number, Map<string, Tile>>();
  private readonly files = new Map<string, number>();
  private readonly loose = new Set<string>();
  private held = 0;

  get bytes(): number {
    return this.held;
  }

  on(page: number): ReadonlyMap<string, Tile> {
    return this.pages.get(page) ?? NONE;
  }

  override set(key: string, tile: Tile): this {
    this.delete(key);
    super.set(key, tile);
    this.held += tileBytes(tile);
    if (tile.path) {
      this.files.set(tile.path, (this.files.get(tile.path) ?? 0) + 1);
      this.loose.delete(tile.path);
    }
    const known = this.pages.get(tile.page);
    if (known) known.set(key, tile);
    else this.pages.set(tile.page, new Map([[key, tile]]));
    return this;
  }

  override delete(key: string): boolean {
    const tile = this.get(key);
    if (!tile) return false;
    this.held -= tileBytes(tile);
    this.release(tile.path);
    const known = this.pages.get(tile.page);
    known?.delete(key);
    if (known?.size === 0) this.pages.delete(tile.page);
    return super.delete(key);
  }

  private release(path: string | null): void {
    if (!path) return;
    const uses = (this.files.get(path) ?? 1) - 1;
    if (uses > 0) {
      this.files.set(path, uses);
      return;
    }
    this.files.delete(path);
    this.loose.add(path);
  }

  takeLoose(least: number): string[] {
    if (this.loose.size < least) return [];
    const paths = [...this.loose];
    this.loose.clear();
    return paths;
  }

  override clear(): void {
    for (const path of this.files.keys()) this.loose.add(path);
    this.files.clear();
    super.clear();
    this.pages.clear();
    this.held = 0;
  }

  touch(keys: Iterable<string>): void {
    for (const key of keys) {
      const tile = this.get(key);
      if (!tile) continue;
      super.delete(key);
      super.set(key, tile);
    }
  }

  trim(limits: { count: number; bytes: number }, keep: (tile: Tile) => boolean): void {
    for (const [key, tile] of this) {
      if (this.size <= limits.count && this.held <= limits.bytes) break;
      if (!keep(tile)) this.delete(key);
    }
  }
}

const NONE: ReadonlyMap<string, Tile> = new Map();

export function trimOldest<K, V>(map: Map<K, V>, most: number, keep: (key: K) => boolean = () => false): V[] {
  const dropped: V[] = [];
  if (map.size <= most) return dropped;
  for (const [key, value] of map) {
    if (map.size <= most) break;
    if (keep(key)) continue;
    map.delete(key);
    dropped.push(value);
  }
  return dropped;
}

export function groupByPage<T extends { page: number }>(items: readonly T[]): Map<number, T[]> {
  const pages = new Map<number, T[]>();
  for (const item of items) {
    const known = pages.get(item.page);
    if (known) known.push(item);
    else pages.set(item.page, [item]);
  }
  return pages;
}
