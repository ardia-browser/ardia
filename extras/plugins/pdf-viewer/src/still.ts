export type StillPorts = {
  platform: "macos" | "linux" | "windows";
  run(command: string, args: string[]): Promise<string>;
  now(): number;
};

const LOOK_AGAIN_MS = 15_000;

const ASKS: Record<StillPorts["platform"], { command: string; args: string[]; still: (said: string) => boolean }> = {
  macos: { command: "/usr/bin/defaults", args: ["read", "com.apple.universalaccess", "reduceMotion"], still: (said) => said.trim() === "1" },
  linux: { command: "gsettings", args: ["get", "org.gnome.desktop.interface", "enable-animations"], still: (said) => said.trim() === "false" },
  windows: { command: "reg", args: ["query", "HKCU\\Control Panel\\Desktop\\WindowMetrics", "/v", "MinAnimate"], still: (said) => /MinAnimate\s+REG_SZ\s+0\b/.test(said) },
};

export class StillWatch {
  private readonly ports: StillPorts;
  private askedAt = Number.NEGATIVE_INFINITY;
  still = false;

  constructor(ports: StillPorts) {
    this.ports = ports;
  }

  look(): boolean {
    const now = this.ports.now();
    if (now - this.askedAt >= LOOK_AGAIN_MS) {
      this.askedAt = now;
      const { command, args, still } = ASKS[this.ports.platform];
      void this.ports.run(command, args).then(
        (said) => (this.still = still(said)),
        () => (this.still = false),
      );
    }
    return this.still;
  }
}
