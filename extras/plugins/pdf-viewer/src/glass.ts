export type GlassPorts = {
  style(): Promise<unknown>;
  system(): Promise<unknown>;
  now(): number;
  changed(): void;
};

const LOOK_AGAIN_MS = 1200;
const FIRST_WITH_GLASS = 26;

let shown = false;

export function glassShown(): boolean {
  return shown;
}

export function drawsGlass(plist: unknown): boolean {
  const version = typeof plist === "string" ? /<key>ProductVersion<\/key>\s*<string>(\d+)/.exec(plist)?.[1] : undefined;
  return Number(version ?? 0) >= FIRST_WITH_GLASS;
}

export class GlassWatch {
  private readonly ports: GlassPorts;
  private able: Promise<boolean> | null = null;
  private askedAt = Number.NEGATIVE_INFINITY;

  constructor(ports: GlassPorts) {
    this.ports = ports;
  }

  async look(atOnce = false): Promise<void> {
    const now = this.ports.now();
    if (!atOnce && now - this.askedAt < LOOK_AGAIN_MS) return;
    this.askedAt = now;
    this.able ??= this.ports.system().then(drawsGlass, () => false);
    const wanted = (await this.able) && (await this.ports.style().catch(() => null)) === "glass";
    if (wanted === shown) return;
    shown = wanted;
    this.ports.changed();
  }
}
