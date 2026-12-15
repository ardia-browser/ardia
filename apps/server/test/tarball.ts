import { gzipSync } from "node:zlib";

export type TarFile = {
  path: string;
  body?: string | Uint8Array;
  kind?: "file" | "dir" | "symlink" | string;
  pax?: boolean;
  paxRecords?: string[];
};

function paxRecord(text: string): string {
  const record = (len: number) => `${len} ${text}\n`;
  let length = record(0).length;
  while (record(length).length !== length) length = record(length).length;
  return record(length);
}

function field(target: Uint8Array, offset: number, length: number, text: string) {
  target.set(new TextEncoder().encode(text).subarray(0, length), offset);
}

function octal(value: number, length: number) {
  return `${value.toString(8).padStart(length - 1, "0")}\0`;
}

function header(path: string, size: number, kind: string): Uint8Array {
  const block = new Uint8Array(512);
  field(block, 0, 100, path);
  field(block, 100, 8, octal(0o644, 8));
  field(block, 108, 8, octal(0, 8));
  field(block, 116, 8, octal(0, 8));
  field(block, 124, 12, octal(size, 12));
  field(block, 136, 12, octal(0, 12));
  block.fill(0x20, 148, 156);
  field(block, 156, 1, kind);
  field(block, 257, 6, "ustar\0");
  field(block, 263, 2, "00");
  let sum = 0;
  for (const byte of block) sum += byte;
  field(block, 148, 8, `${sum.toString(8).padStart(6, "0")}\0 `);
  return block;
}

function padded(bytes: Uint8Array): Uint8Array[] {
  const pad = (512 - (bytes.length % 512)) % 512;
  return [bytes, new Uint8Array(pad)];
}

export function tarBytes(files: TarFile[]): Uint8Array {
  const parts: Uint8Array[] = [];
  for (const file of files) {
    const body = typeof file.body === "string" ? new TextEncoder().encode(file.body) : (file.body ?? new Uint8Array());
    const kind =
      file.kind === undefined || file.kind === "file" ? "0" : file.kind === "dir" ? "5" : file.kind === "symlink" ? "2" : file.kind;
    let name = file.path;
    const records = [...(file.pax ? [`path=${file.path}`] : []), ...(file.paxRecords ?? [])];
    if (records.length > 0) {
      const pax = new TextEncoder().encode(records.map(paxRecord).join(""));
      parts.push(header("PaxHeader/x", pax.length, "x"), ...padded(pax));
      if (file.pax) name = "placeholder";
    }
    parts.push(header(name, kind === "0" ? body.length : 0, kind));
    if (kind === "0") parts.push(...padded(body));
  }
  parts.push(new Uint8Array(1024));
  return new Uint8Array(Buffer.concat(parts));
}

export function tarGz(files: TarFile[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array(gzipSync(tarBytes(files)));
}

export function pluginTarball(slug: string, manifest: Record<string, unknown>, extra: TarFile[] = []): Uint8Array<ArrayBuffer> {
  return tarGz([
    { path: `${slug}/`, kind: "dir" },
    { path: `${slug}/plugin.json`, body: JSON.stringify(manifest) },
    { path: `${slug}/bin/run`, body: `run ${slug}` },
    ...extra,
  ]);
}
