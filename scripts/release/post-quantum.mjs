#!/usr/bin/env node
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";
import { existsSync, realpathSync } from "node:fs";
import { open, readFile, rm, stat } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const USAGE = `usage: node scripts/release/post-quantum.mjs keygen --key NEW_PEM --public-key NEW_PUB_PEM
       node scripts/release/post-quantum.mjs sign --platform linux|windows --key PEM --public-key PUB_PEM --manifest FILE --signature NEW_FILE
       node scripts/release/post-quantum.mjs verify --platform linux|windows --public-key PUB_PEM --manifest FILE --signature FILE

The post-quantum half of an update manifest's signature, beside its Ed25519 one.
A key file holds two PEM blocks, ML-DSA-87 then SLH-DSA-SHAKE-256s. A signature
is their two raw signatures over the manifest's exact bytes, 4627 then 29792
bytes, each made for one platform. Both must verify. sign refuses a key whose
public half isn't --public-key. No command replaces a file. Needs Node 24.8.`;

const ALGORITHMS = [
  { name: "ml-dsa-87", signatureBytes: 4627 },
  { name: "slh-dsa-shake-256s", signatureBytes: 29792 },
];
export const SIGNATURE_BYTES = ALGORITHMS.reduce((sum, { signatureBytes }) => sum + signatureBytes, 0);
const CONTEXTS = { linux: "ardia-linux-update", windows: "ardia-windows-update" };

function contextFor(platform) {
  if (!Object.hasOwn(CONTEXTS, platform)) throw new Error(`bad platform ${JSON.stringify(platform)}: expected linux or windows`);
  return Buffer.from(CONTEXTS[platform]);
}

function readKeys(pem, label, create) {
  const blocks = String(pem).match(/-----BEGIN ([A-Z ]+)-----[^-]*-----END \1-----/g) ?? [];
  const keys = blocks.filter((block) => block.startsWith(`-----BEGIN ${label}-----`)).map((block) => create(block));
  const names = keys.map((key) => key.asymmetricKeyType);
  if (blocks.length !== ALGORITHMS.length || names.join() !== ALGORITHMS.map(({ name }) => name).join()) {
    throw new Error(`expected a ${label} for ${ALGORITHMS.map(({ name }) => name).join(" then ")}, found ${names.join(", ") || "none"}`);
  }
  return keys;
}

const publicPem = (keys) => keys.map((key) => (key.type === "private" ? createPublicKey(key) : key).export({ type: "spki", format: "pem" })).join("");

export function generateKeys() {
  const keys = ALGORITHMS.map(({ name }) => generateKeyPairSync(name).privateKey);
  return { privateKey: keys.map((key) => key.export({ type: "pkcs8", format: "pem" })).join(""), publicKey: publicPem(keys) };
}

export function verifyManifest(platform, manifest, signature, publicKey) {
  const context = contextFor(platform);
  const keys = readKeys(publicKey, "PUBLIC KEY", createPublicKey);
  if (signature.length !== SIGNATURE_BYTES) return false;
  let start = 0;
  return ALGORITHMS.every(({ signatureBytes }, index) => {
    const part = signature.subarray(start, (start += signatureBytes));
    return verify(null, manifest, { key: keys[index], context }, part);
  });
}

export function signManifest(platform, manifest, privateKey, publicKey) {
  const context = contextFor(platform);
  const keys = readKeys(privateKey, "PRIVATE KEY", createPrivateKey);
  if (publicPem(keys) !== publicPem(readKeys(publicKey, "PUBLIC KEY", createPublicKey))) {
    throw new Error("the signing key doesn't match the public key installs verify with");
  }
  const signature = Buffer.concat(keys.map((key) => sign(null, manifest, { key, context })));
  if (!verifyManifest(platform, manifest, signature, publicKey)) throw new Error("the signature doesn't verify");
  return signature;
}

async function readPrivateKey(path) {
  if (process.platform !== "win32" && (await stat(path)).mode & 0o077) throw new Error(`${path} can be read by others: chmod 600 it`);
  return readFile(path, "utf8");
}

async function writeNew(path, data, mode = 0o666) {
  const file = await open(path, "wx", mode);
  try {
    await file.writeFile(data).finally(() => file.close());
  } catch (error) {
    await rm(path);
    throw error;
  }
}

const OPTIONS = {
  keygen: ["key", "public-key"],
  sign: ["platform", "key", "public-key", "manifest", "signature"],
  verify: ["platform", "public-key", "manifest", "signature"],
};

const COMMANDS = {
  async keygen(options) {
    for (const path of [options.key, options["public-key"]]) if (existsSync(path)) throw new Error(`${path} already exists`);
    const keys = generateKeys();
    await writeNew(options.key, keys.privateKey, 0o600);
    try {
      await writeNew(options["public-key"], keys.publicKey);
    } catch (error) {
      await rm(options.key);
      throw error;
    }
  },
  async sign(options) {
    const [manifest, privateKey, publicKey] = await Promise.all([readFile(options.manifest), readPrivateKey(options.key), readFile(options["public-key"], "utf8")]);
    await writeNew(options.signature, signManifest(options.platform, manifest, privateKey, publicKey));
  },
  async verify(options) {
    const [manifest, signature, publicKey] = await Promise.all([readFile(options.manifest), readFile(options.signature), readFile(options["public-key"], "utf8")]);
    if (!verifyManifest(options.platform, manifest, signature, publicKey)) throw new Error("the signature doesn't verify");
  },
};

function parseCommand([command, ...args]) {
  if (!Object.hasOwn(COMMANDS, command ?? "")) throw new Error("expected keygen, sign or verify");
  const names = OPTIONS[command];
  const { values } = parseArgs({ args, options: Object.fromEntries(names.map((name) => [name, { type: "string" }])) });
  for (const name of names) {
    if (!values[name]) throw new Error(`${command} needs --${name}`);
    if (name === "platform") contextFor(values[name]);
    else values[name] = resolve(values[name]);
  }
  return () => COMMANDS[command](values);
}

async function main(argv) {
  if (argv.includes("-h") || argv.includes("--help")) return console.log(USAGE);
  let run;
  try {
    run = parseCommand(argv);
  } catch (error) {
    console.error(`post-quantum.mjs: ${error.message}\n\n${USAGE}`);
    process.exitCode = 64;
    return;
  }
  try {
    await run();
  } catch (error) {
    console.error(`post-quantum.mjs: ${error.message}`);
    process.exitCode = 1;
  }
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) await main(process.argv.slice(2));
