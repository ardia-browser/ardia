import type { Answer, Choice } from "./command.ts";

export type Machine = { id: string; label: string; origin: string; kind: "local" | "tailnet" | "network" };
export type Runner = (choices: Choice[], timeoutMs?: number) => Promise<Answer>;
export type Http = (url: string, init: { timeoutMs: number }) => Promise<{ status: number; body?: string }>;

const PORT = 3773;
const LOCAL = [3773, 3774, 3775, 3776].map((port) => `http://127.0.0.1:${port}`);
const PAIR_MS = 20000;
const MAX_HOSTS = 64;
const AT_ONCE = 12;
const FIRST_PORT = 37730;
const PORTS = 2000;

export function helperPort(id: string): number {
  let hash = 0;
  for (let at = 0; at < id.length; at++) hash = (hash * 31 + id.charCodeAt(at)) >>> 0;
  return FIRST_PORT + (hash % PORTS);
}

export function privateAddress(ip: string): boolean {
  const parts = ip.split(".").map(Number);
  if (parts.length !== 4 || parts.some((part) => !(part >= 0 && part <= 255))) return false;
  const [a, b, , d] = parts;
  return d !== 0 && d !== 255 && (a === 10 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31));
}

export function tailnetOrigins(status: string | null): string[] {
  try {
    const raw = JSON.parse(status ?? "");
    if (raw.BackendState !== "Running") return [];
    return (Object.values(raw.Peer ?? {}) as any[])
      .filter((peer) => peer?.Online === true)
      .slice(0, MAX_HOSTS)
      .flatMap((peer) => {
        const ip = (Array.isArray(peer.TailscaleIPs) ? peer.TailscaleIPs : []).find((value: unknown) => typeof value === "string" && /^100(\.\d{1,3}){3}$/.test(value));
        const name = typeof peer.DNSName === "string" ? peer.DNSName.replace(/\.$/, "").toLowerCase() : "";
        return [...(ip ? [`http://${ip}:${PORT}`] : []), ...(/^[a-z0-9.-]+\.ts\.net$/.test(name) ? [`https://${name}`] : [])];
      });
  } catch {
    return [];
  }
}

export function networkOrigins(table: string | null): string[] {
  const found = new Set<string>();
  for (const row of (table ?? "").split("\n")) {
    if (/incomplete|failed|permanent/i.test(row)) continue;
    const ip = /\b\d{1,3}(?:\.\d{1,3}){3}\b/.exec(row)?.[0];
    if (ip && privateAddress(ip) && found.size < MAX_HOSTS) found.add(`http://${ip}:${PORT}`);
  }
  return [...found];
}

export function readDescriptor(body: string | undefined): { id: string; label: string } | null {
  if (!body || body.length > 65536) return null;
  try {
    const raw = JSON.parse(body);
    if (typeof raw.environmentId !== "string" || !/^[\w:.-]{1,128}$/.test(raw.environmentId)) return null;
    const label = typeof raw.label === "string" ? raw.label.replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g, "").trim().slice(0, 80) : "";
    return { id: raw.environmentId, label: label || "T3 Code" };
  } catch {
    return null;
  }
}

export async function identify(http: Http, origin: string, timeoutMs = 2000): Promise<{ id: string; label: string } | null> {
  const answer = await http(`${origin}/.well-known/t3/environment`, { timeoutMs }).catch(() => null);
  return answer?.status === 200 ? readDescriptor(answer.body) : null;
}

const RANK = { local: 0, tailnet: 1, network: 2 };

export function addMachine(known: Machine[], next: Machine): Machine[] {
  const twin = known.find((machine) => machine.id === next.id);
  if (twin && RANK[twin.kind] <= RANK[next.kind]) return known;
  return [...known.filter((machine) => machine.id !== next.id), next].sort((a, b) => RANK[a.kind] - RANK[b.kind] || a.label.localeCompare(b.label));
}

export function localOrigins(runtime: string | null): string[] {
  try {
    const port = JSON.parse(runtime ?? "").port;
    return Number.isInteger(port) && port > 0 && port < 65536 ? [...new Set([`http://127.0.0.1:${port}`, ...LOCAL])] : LOCAL;
  } catch {
    return LOCAL;
  }
}

export async function locate(http: Http, machine: Machine, origins: string[]): Promise<string | null> {
  for (const origin of [machine.origin, ...origins]) if ((await identify(http, origin))?.id === machine.id) return origin;
  return null;
}

function apps(home: string): string[] {
  return ["/Applications", `${home}/Applications`].flatMap((folder) => ["T3 Code", "T3 Code (Nightly)"].map((name) => `${folder}/${name}.app/Contents`));
}

const appName = (contents: string): string => contents.replace(/^.*\/(.+)\.app\/Contents$/, "$1");
const AS_NODE = { ELECTRON_RUN_AS_NODE: "1" };

export function commandPath(home: string): string {
  return [`${home}/.local/bin`, `${home}/.bun/bin`, `${home}/.volta/bin`, "/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(":");
}

export function t3Choices(home: string, args: string[]): Choice[] {
  return [
    ...["t3", `${home}/.local/bin/t3`, `${home}/.t3/bin/t3`, "/opt/homebrew/bin/t3", "/usr/local/bin/t3"].map((command): Choice => [command, args]),
    ...apps(home).map((app): Choice => [`${app}/MacOS/${appName(app)}`, [`${app}/Resources/app.asar/apps/server/dist/bin.mjs`, ...args], AS_NODE]),
  ];
}

export function nodeChoices(home: string, args: string[]): Choice[] {
  return [
    ...["node", "bun", "/opt/homebrew/bin/node", "/usr/local/bin/node", "/opt/homebrew/bin/bun", `${home}/.bun/bin/bun`, `${home}/.volta/bin/node`].map((command): Choice => [command, args]),
    ...apps(home).map((app): Choice => [`${app}/MacOS/${appName(app)}`, args, AS_NODE]),
  ];
}

export async function discover(http: Http, run: Runner, local: string[], onFound: (machines: Machine[]) => void): Promise<Machine[]> {
  let machines: Machine[] = [];
  const probe = async (origins: string[], kind: Machine["kind"]) => {
    const queue = [...origins];
    const worker = async () => {
      for (let origin = queue.shift(); origin; origin = queue.shift()) {
        const found = await identify(http, origin);
        if (!found) continue;
        machines = addMachine(machines, { ...found, origin, kind });
        onFound(machines);
      }
    };
    await Promise.all(Array.from({ length: Math.min(AT_ONCE, queue.length) }, worker));
  };
  await Promise.all([
    probe(local, "local"),
    run([
      ["tailscale", ["status", "--json"]],
      ["/Applications/Tailscale.app/Contents/MacOS/Tailscale", ["status", "--json"]],
    ]).then((status) => probe(tailnetOrigins(status.out), "tailnet")),
    run([
      ["arp", ["-an"]],
      ["arp", ["-a"]],
      ["ip", ["neigh"]],
    ]).then((table) => probe(networkOrigins(table.out), "network")),
  ]);
  return machines;
}

export function savedMachines(raw: unknown): Array<Machine & { sync: boolean }> {
  return (Array.isArray(raw) ? raw : [])
    .filter((row) => row && [row.id, row.label, row.origin].every((value) => typeof value === "string") && row.kind in RANK && /^https?:\/\/[\w.-]+(:\d+)?$/.test(row.origin))
    .map((row) => ({ id: row.id, label: row.label, origin: row.origin, kind: row.kind, sync: row.sync !== false }));
}

export class CodeError extends Error {}

export async function pairingCode(run: Runner, home: string): Promise<string> {
  const { out, why, started } = await run(t3Choices(home, ["auth", "pairing", "create", "--ttl", "5m", "--label", "Ardia", "--json"]), PAIR_MS);
  if (!started) throw new CodeError("Ardia can't find the t3 command. Type a code from T3 Code's Settings › Sharing & access.");
  try {
    const code = JSON.parse(out ?? "").credential;
    if (typeof code === "string" && /^[\w-]{8,256}$/.test(code)) return code;
  } catch {}
  throw new CodeError(`T3 Code didn't give Ardia a code${why ? ` (${why})` : ""}. Type one from its Settings › Sharing & access.`);
}
