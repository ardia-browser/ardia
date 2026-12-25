#!/usr/bin/env node
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import { TRIPLES, noticesFor } from "./licenses.mjs";

const HERE = fileURLToPath(new URL("./", import.meta.url));
const REPO = join(HERE, "../../..");
const NAME = "pdf-viewer";
const BLOCK = 512;
const USAGE = `Usage: package.mjs <platform> <ardia-darkline binary> <out dir>
  Packs the official plugin folder Ardia downloads: ${NAME}-plugin-<version>-<platform>.tar.gz and its .sha256.
  Platforms: ${Object.keys(TRIPLES).join(", ")}. Needs cargo to list the engine's licenses, and compiles nothing.
  The same inputs always give the same bytes, on any system.`;

const MACHINES = {
  "macos-arm64": (bytes) => bytes.readUInt32LE(0) === 0xfeedfacf && bytes.readUInt32LE(4) === 0x0100000c,
  "macos-x64": (bytes) => bytes.readUInt32LE(0) === 0xfeedfacf && bytes.readUInt32LE(4) === 0x01000007,
  "linux-x64": (bytes) => bytes.readUInt32BE(0) === 0x7f454c46 && bytes.readUInt16LE(18) === 62,
  "linux-arm64": (bytes) => bytes.readUInt32BE(0) === 0x7f454c46 && bytes.readUInt16LE(18) === 183,
  "windows-x64": (bytes) => peMachine(bytes) === 0x8664,
  "windows-arm64": (bytes) => peMachine(bytes) === 0xaa64,
};

function peMachine(bytes) {
  if (bytes.toString("latin1", 0, 2) !== "MZ") return null;
  const at = bytes.readUInt32LE(60);
  return at + 6 <= bytes.length && bytes.toString("latin1", at, at + 4) === "PE\0\0" ? bytes.readUInt16LE(at + 4) : null;
}

export function runsOn(platform, bytes) {
  return bytes.length >= 64 && MACHINES[platform](bytes);
}

export function officialManifest(text) {
  const { $schema, official, ...manifest } = JSON.parse(text);
  if (manifest.manifest !== 3 || manifest.id !== NAME) throw new Error(`plugin.json isn't ${NAME}'s manifest 3`);
  return { ...manifest, official: true };
}

function sources(folder, prefix) {
  return readdirSync(folder, { withFileTypes: true })
    .filter((entry) => entry.name !== ".DS_Store")
    .flatMap((entry) => {
      const path = join(folder, entry.name);
      const name = `${prefix}/${entry.name}`;
      if (entry.isDirectory()) return sources(path, name);
      if (!entry.isFile() || !/\.tsx?$/.test(entry.name)) throw new Error(`${name} isn't a TypeScript file, so it can't ship`);
      return [{ name, body: readFileSync(path) }];
    });
}

function header(name, size, executable) {
  if (Buffer.byteLength(name) > 100) throw new Error(`${name} is too long for the archive`);
  const block = Buffer.alloc(BLOCK);
  const octal = (value, at, width) => block.write(`${value.toString(8).padStart(width - 1, "0")}\0`, at, "latin1");
  block.write(name, 0);
  octal(executable ? 0o755 : 0o644, 100, 8);
  octal(0, 108, 8);
  octal(0, 116, 8);
  octal(size, 124, 12);
  octal(0, 136, 12);
  block.fill(" ", 148, 156);
  block.write("0", 156);
  block.write("ustar\0" + "00", 257, "latin1");
  block.write(`${block.reduce((sum, byte) => sum + byte, 0).toString(8).padStart(6, "0")}\0 `, 148, "latin1");
  return block;
}

export function archive(files) {
  const blocks = files.flatMap(({ name, body, executable = false }) => [header(`${NAME}/${name}`, body.length, executable), body, Buffer.alloc((BLOCK - (body.length % BLOCK)) % BLOCK)]);
  const packed = gzipSync(Buffer.concat([...blocks, Buffer.alloc(BLOCK * 2)]), { level: 9 });
  packed[9] = 255;
  return packed;
}

export function pluginFiles(platform, binary, notices) {
  if (!Object.hasOwn(TRIPLES, platform)) throw new Error(`${platform} isn't one of ${Object.keys(TRIPLES).join(", ")}`);
  if (!lstatSync(binary).isFile()) throw new Error(`${binary} isn't a regular file`);
  const program = readFileSync(binary);
  if (!runsOn(platform, program)) throw new Error(`${basename(binary)} isn't a ${platform} program`);
  const manifest = officialManifest(readFileSync(join(HERE, "plugin.json"), "utf8"));
  const engine = /^version = "([^"]+)"/m.exec(readFileSync(join(HERE, "engine/daemon/Cargo.toml"), "utf8"))?.[1];
  if (engine !== manifest.version) throw new Error(`the engine is ${engine}, but plugin.json says ${manifest.version}`);
  const files = [
    { name: "plugin.json", body: Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`) },
    { name: "README.md", body: readFileSync(join(HERE, "README.md")) },
    { name: "LICENSE", body: readFileSync(join(REPO, "LICENSE")) },
    { name: "THIRD_PARTY_NOTICES.txt", body: Buffer.from(notices) },
    { name: platform.startsWith("windows-") ? "bin/ardia-darkline.exe" : "bin/ardia-darkline", body: program, executable: true },
    { name: "assets/wheel.png", body: readFileSync(join(HERE, "assets/wheel.png")) },
    ...sources(join(HERE, "src"), "src"),
  ].sort((a, b) => (a.name < b.name ? -1 : 1));
  return { version: manifest.version, files };
}

export function writePackage(platform, binary, out, notices) {
  const { version, files } = pluginFiles(platform, binary, notices);
  const file = `${NAME}-plugin-${version}-${platform}.tar.gz`;
  const bytes = archive(files);
  const sha256 = createHash("sha256").update(bytes).digest("hex");
  mkdirSync(out, { recursive: true });
  writeFileSync(join(out, file), bytes);
  writeFileSync(join(out, `${file}.sha256`), `${sha256}  ${file}\n`);
  return { file, sha256, bytes: bytes.length };
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const args = process.argv.slice(2);
  const help = args.includes("-h") || args.includes("--help");
  if (help || args.length !== 3) {
    (help ? process.stdout : process.stderr).write(`${USAGE}\n`);
    process.exit(help ? 0 : 64);
  }
  try {
    const [platform, binary, out] = args;
    const made = writePackage(platform, binary, out, noticesFor(platform));
    process.stdout.write(`${made.file} ${made.bytes} bytes ${made.sha256}\n`);
  } catch (error) {
    process.stderr.write(`package.mjs: ${error.message}\n`);
    process.exit(1);
  }
}
