import { joinPath } from "./client.ts";

export type PageSize = "letter" | "a4";
export type BlankPorts = {
  storageDir: () => string;
  exists: (path: string) => Promise<boolean>;
  mkdir: (path: string) => Promise<unknown>;
  create: (path: string, pageSize: PageSize) => Promise<unknown>;
  westOfGreenwich: (month: number) => number;
};

const NAME = "Untitled.pdf";
const slashed = (path: string) => path.replace(/\\/g, "/").toLowerCase();

export function paperFor(minutesWest: number): PageSize {
  return minutesWest > 180 && minutesWest <= 600 ? "letter" : "a4";
}

export class BlankPdfs {
  private readonly ports: BlankPorts;
  private readonly making = new Map<string, Promise<void>>();

  constructor(ports: BlankPorts) {
    this.ports = ports;
  }

  private folder(): string {
    return joinPath(this.ports.storageDir(), "documents");
  }

  owns(path: string): boolean {
    const inside = `${slashed(this.folder())}/new-`;
    return slashed(path).startsWith(inside) && /^[a-z0-9-]+\/untitled\.pdf$/.test(slashed(path).slice(inside.length));
  }

  prepare(path: string): Promise<void> {
    const known = this.making.get(path);
    if (known) return known;
    const made = this.make(path).finally(() => this.making.delete(path));
    this.making.set(path, made);
    return made;
  }

  private async make(path: string): Promise<void> {
    if (await this.ports.exists(path)) return;
    await this.ports.mkdir(path.slice(0, -NAME.length - 1));
    await this.ports.create(path, paperFor(Math.max(this.ports.westOfGreenwich(0), this.ports.westOfGreenwich(6))));
  }

  async start(id: string): Promise<string> {
    const path = joinPath(joinPath(this.folder(), `new-${id}`), NAME);
    await this.prepare(path);
    return path;
  }
}
