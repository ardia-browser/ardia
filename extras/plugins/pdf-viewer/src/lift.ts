import type { Rect, Size } from "./layout.ts";

export type Picture = { under: string; object: string; scale: number; area: Rect };
export type Lifted = { id: string; page: number; rect: Rect; index: number; image: boolean };
export type Cover = { id: string; page: number; rect: Rect; rev: number; holds: number; changed: number | null; picture: Picture | null; older: Picture | null };

type Known = { rev: number; scale: number; rect: Rect; page: number; up: boolean; picture: Picture | null };
type Host = {
  draw: (mark: Lifted, rev: number, scale: number) => Promise<Picture | null>;
  defer: (run: () => void, ms: number) => unknown;
  drop: (paths: string[]) => void;
  changed: () => void;
};

export const DECODE_MS = 40;
const DECODED_PER_MS = 40_000;
const MARKS_KEPT = 6;
const MOST_PIXELS = 16_000_000;
const EDGE = 8;

const same = (a: Rect, b: Rect) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;
const filesOf = (picture: Picture | null): string[] => (picture ? [picture.under, picture.object] : []);

export function liftArea(rect: Rect, page: Size, scale: number): { scale: number; area: Rect } {
  const box = (at: number): Rect => {
    const x = Math.floor(Math.max(0, rect.x - EDGE) * at);
    const y = Math.floor(Math.max(0, rect.y - EDGE) * at);
    return { x, y, w: Math.max(1, Math.ceil(Math.min(page.w, rect.x + rect.w + EDGE) * at) - x), h: Math.max(1, Math.ceil(Math.min(page.h, rect.y + rect.h + EDGE) * at) - y) };
  };
  const full = box(scale);
  const most = Math.sqrt(MOST_PIXELS / (full.w * full.h));
  const fit = most < 1 ? scale * most : scale;
  return { scale: fit, area: most < 1 ? box(fit) : full };
}

export function placeOf(picture: Picture): Rect {
  const { area, scale } = picture;
  return { x: area.x / scale, y: area.y / scale, w: area.w / scale, h: area.h / scale };
}

export function carriedArea(area: Rect, from: Rect, to: Rect): Rect {
  const [sx, sy] = [to.w / Math.max(0.01, from.w), to.h / Math.max(0.01, from.h)];
  return { x: to.x + (area.x - from.x) * sx, y: to.y + (area.y - from.y) * sy, w: area.w * sx, h: area.h * sy };
}

export class Lifts {
  covers: Cover[] = [];
  private readonly known = new Map<string, Known[]>();
  private readonly host: Host;
  private asking = 0;

  constructor(host: Host) {
    this.host = host;
  }

  get busy(): boolean {
    return this.asking > 0;
  }

  learn(mark: Lifted, rev: number, scale: number): void {
    for (const cover of this.covers) {
      if (cover.id !== mark.id || cover.picture || cover.changed !== null) continue;
      cover.rev = rev;
      cover.rect = { ...mark.rect };
    }
    const list = this.known.get(mark.id)?.filter((entry) => entry.rev === rev && same(entry.rect, mark.rect)) ?? [];
    if (list.some((entry) => entry.scale === scale)) return;
    const entry: Known = { rev, scale, rect: { ...mark.rect }, page: mark.page, up: false, picture: null };
    this.trimming(() => {
      this.known.delete(mark.id);
      this.known.set(mark.id, [...list.slice(-1), entry]);
      for (const id of [...this.known.keys()].slice(0, Math.max(0, this.known.size - MARKS_KEPT))) if (!this.of(id)) this.known.delete(id);
    });
    this.asking++;
    void this.host.draw(mark, rev, scale).then((picture) => {
      this.asking--;
      if (!picture) return;
      if (!this.known.get(mark.id)?.includes(entry)) {
        this.host.drop(filesOf(picture));
        return;
      }
      entry.picture = picture;
      this.host.changed();
      this.host.defer(() => this.raise(mark.id, entry), DECODE_MS + (picture.area.w * picture.area.h) / DECODED_PER_MS);
    });
  }

  private raise(id: string, entry: Known): void {
    entry.up = true;
    for (const cover of this.covers) {
      if (cover.id !== id || cover.rev !== entry.rev || cover.changed !== null) continue;
      this.trimming(() => {
        cover.older = cover.picture;
        cover.picture = entry.picture;
      });
    }
    this.host.changed();
  }

  pictureOf(id: string, rev: number): Picture | null {
    return this.known.get(id)?.filter((entry) => entry.up && entry.rev === rev).at(-1)?.picture ?? null;
  }

  grip(mark: Lifted, rev: number, scale: number): Cover {
    const held = this.of(mark.id);
    if (held) {
      held.holds++;
      return held;
    }
    this.learn(mark, rev, scale);
    const cover: Cover = { id: mark.id, page: mark.page, rect: { ...mark.rect }, rev, holds: 1, changed: null, picture: this.pictureOf(mark.id, rev), older: null };
    this.covers = [...this.covers, cover];
    return cover;
  }

  release(cover: Cover, changed: number | null): void {
    cover.holds = Math.max(0, cover.holds - 1);
    if (changed !== null) cover.changed = Math.max(cover.changed ?? changed, changed);
    if (!cover.holds && cover.changed === null) this.keep((entry) => entry !== cover);
  }

  settled(page: number, rev: number): void {
    this.keep((cover) => cover.page !== page || cover.holds > 0 || (cover.changed ?? 0) > rev);
  }

  waits(page: number, rev: number): boolean {
    return this.covers.some((cover) => cover.page === page && !cover.holds && (cover.changed ?? 0) <= rev);
  }

  holding(page: number, rev: number): boolean {
    return this.covers.some((cover) => cover.page === page && cover.holds > 0 && cover.rev < rev);
  }

  of(id: string): Cover | null {
    return this.covers.find((cover) => cover.id === id) ?? null;
  }

  on(page: number): Cover[] {
    return this.covers.filter((cover) => cover.page === page && cover.picture);
  }

  warm(page: number): Picture[] {
    return [...this.known.values()].flat().flatMap((entry) => (entry.page === page && entry.picture ? [entry.picture] : []));
  }

  rename(page: number, next: (id: string) => string | null): void {
    for (const cover of this.covers) if (cover.page === page) cover.id = next(cover.id) ?? `gone ${cover.id}`;
    this.forget(page);
  }

  forget(page: number | null = null): void {
    this.trimming(() => {
      for (const [id, list] of [...this.known]) if (page === null || list.some((entry) => entry.page === page)) this.known.delete(id);
    });
  }

  clear(page: number | null = null): void {
    this.keep((cover) => page !== null && cover.page !== page);
    this.forget(page);
  }

  private keep(stays: (cover: Cover) => boolean): void {
    if (this.covers.every(stays)) return;
    this.trimming(() => (this.covers = this.covers.filter(stays)));
  }

  private files(): Set<string> {
    return new Set([...[...this.known.values()].flat().flatMap((entry) => filesOf(entry.picture)), ...this.covers.flatMap((cover) => [...filesOf(cover.picture), ...filesOf(cover.older)])]);
  }

  private trimming(run: () => void): void {
    const before = this.files();
    run();
    const now = this.files();
    const gone = [...before].filter((path) => !now.has(path));
    if (gone.length) this.host.drop(gone);
  }
}
