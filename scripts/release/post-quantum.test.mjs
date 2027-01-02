import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { testFolder } from "../lib/test-folder.mjs";
import { generateKeys, SIGNATURE_BYTES, signManifest, verifyManifest } from "./post-quantum.mjs";

const SCRIPT = fileURLToPath(new URL("./post-quantum.mjs", import.meta.url));
const VECTORS = new URL("../../crates/import-core/tests/post-quantum-vectors.json", import.meta.url);
const [major, minor] = process.versions.node.split(".").map(Number);
const skip = (major < 24 || (major === 24 && minor < 8)) && "Node has ML-DSA and SLH-DSA from 24.8";
const SHA = "ab".repeat(32);
const MANIFESTS = {
  linux: `ardia-linux-update 1\nversion 0.2.48\ndeb Ardia-0.2.48-linux-x64.deb ${SHA} 1000\n`,
  windows: `${JSON.stringify({ version: "0.2.48", build: 60, x64: { url: "https://github.com/ardia-browser/ardia/releases/download/v0.2.48/Ardia-0.2.48-windows-x64-setup.exe", sha256: SHA, bytes: 1000 } })}\n`,
};

if (process.env.ARDIA_WRITE_POST_QUANTUM_VECTORS === "1") {
  const { privateKey, publicKey } = generateKeys();
  const signed = Object.entries(MANIFESTS).map(([platform, manifest]) => [platform, { manifest, signature: signManifest(platform, Buffer.from(manifest), privateKey, publicKey).toString("base64") }]);
  writeFileSync(VECTORS, `${JSON.stringify({ publicKey, ...Object.fromEntries(signed) }, null, 2)}\n`);
}

const vectors = JSON.parse(readFileSync(VECTORS, "utf8"));
const vector = (platform) => ({ manifest: Buffer.from(vectors[platform].manifest), signature: Buffer.from(vectors[platform].signature, "base64") });

function run(...args) {
  const { status, stderr } = spawnSync(process.execPath, [SCRIPT, ...args], { encoding: "utf8" });
  return { status, stderr };
}

test("the vectors the Rust verifier reads verify here too, each only for its own platform", { skip }, () => {
  for (const [platform, other] of [["linux", "windows"], ["windows", "linux"]]) {
    const { manifest, signature } = vector(platform);
    assert.equal(vectors[platform].manifest, MANIFESTS[platform]);
    assert.equal(signature.length, SIGNATURE_BYTES);
    assert.equal(verifyManifest(platform, manifest, signature, vectors.publicKey), true);
    assert.equal(verifyManifest(other, manifest, signature, vectors.publicKey), false);
  }
});

test("both signatures must verify", { skip }, () => {
  const { manifest, signature } = vector("linux");
  for (const at of [100, 4627 + 100]) {
    const changed = Buffer.from(signature);
    changed[at] ^= 1;
    assert.equal(verifyManifest("linux", manifest, changed, vectors.publicKey), false, `byte ${at}`);
  }
  for (const wrong of [signature.subarray(0, 4627), signature.subarray(1), Buffer.concat([signature, Buffer.alloc(1)]), Buffer.alloc(0)]) {
    assert.equal(verifyManifest("linux", manifest, wrong, vectors.publicKey), false, `${wrong.length} bytes`);
  }
});

test("a new key signs, stays private and is never replaced", { skip }, () => {
  const dir = testFolder("post-quantum-test-");
  const [key, pub, manifest, signature] = ["key.pem", "pub.pem", "manifest", "signature"].map((name) => join(dir, name));
  writeFileSync(manifest, MANIFESTS.linux);
  assert.deepEqual(run("keygen", "--key", key, "--public-key", pub), { status: 0, stderr: "" });
  const made = readFileSync(key, "utf8");
  if (process.platform !== "win32") assert.equal(statSync(key).mode & 0o777, 0o600);
  assert.match(run("keygen", "--key", key, "--public-key", join(dir, "other.pem")).stderr, /already exists/);
  assert.equal(readFileSync(key, "utf8"), made);
  const files = ["--platform", "linux", "--public-key", pub, "--manifest", manifest, "--signature", signature];
  assert.deepEqual(run("sign", "--key", key, ...files), { status: 0, stderr: "" });
  assert.deepEqual(run("verify", ...files), { status: 0, stderr: "" });
  writeFileSync(manifest, MANIFESTS.windows);
  assert.equal(run("verify", ...files).status, 1);
});

test("a key pair whose public half can't be written leaves no private key behind", { skip }, () => {
  const dir = testFolder("post-quantum-test-");
  const key = join(dir, "key.pem");
  for (const pub of [join(dir, "missing", "pub.pem"), key]) {
    assert.equal(run("keygen", "--key", key, "--public-key", pub).status, 1);
    assert.equal(existsSync(key), false);
  }
});

test("a write that fails partway leaves nothing, so the same command works again", { skip: skip || process.platform === "win32" }, () => {
  const dir = testFolder("post-quantum-test-");
  const [key, pub, manifest, signature] = ["key.pem", "pub.pem", "manifest", "signature"].map((name) => join(dir, name));
  writeFileSync(manifest, MANIFESTS.linux);
  const sign = ["sign", "--platform", "linux", "--key", key, "--public-key", pub, "--manifest", manifest, "--signature", signature];
  for (const [args, made] of [[["keygen", "--key", key, "--public-key", pub], [key, pub]], [sign, [signature]]]) {
    const full = spawnSync("/bin/bash", ["-c", 'ulimit -f 1 && exec "$@"', "bash", process.execPath, SCRIPT, ...args], { encoding: "utf8" });
    assert.equal(full.status, 1, full.stderr);
    assert.deepEqual(made.filter((path) => existsSync(path)), []);
    assert.deepEqual(run(...args), { status: 0, stderr: "" });
  }
  assert.equal(statSync(signature).size, SIGNATURE_BYTES);
});

test("signing refuses another public key, a missing half and an unknown platform", { skip }, () => {
  const { privateKey, publicKey } = generateKeys();
  const manifest = Buffer.from(MANIFESTS.linux);
  const first = (pem) => pem.slice(0, pem.indexOf("-----BEGIN", 1));
  assert.throws(() => signManifest("linux", manifest, privateKey, vectors.publicKey), /doesn't match the public key/);
  assert.throws(() => signManifest("linux", manifest, first(privateKey), publicKey), /found ml-dsa-87$/);
  assert.throws(() => verifyManifest("linux", manifest, Buffer.alloc(SIGNATURE_BYTES), first(publicKey)), /found ml-dsa-87$/);
  assert.throws(() => signManifest("macos", manifest, privateKey, publicKey), /bad platform/);
});

test("a private key others can read is refused", { skip: skip || process.platform === "win32" }, () => {
  const dir = testFolder("post-quantum-test-");
  const [key, pub, manifest] = ["key.pem", "pub.pem", "manifest"].map((name) => join(dir, name));
  const keys = generateKeys();
  writeFileSync(key, keys.privateKey);
  chmodSync(key, 0o644);
  writeFileSync(pub, keys.publicKey);
  writeFileSync(manifest, MANIFESTS.linux);
  const { status, stderr } = run("sign", "--platform", "linux", "--key", key, "--public-key", pub, "--manifest", manifest, "--signature", join(dir, "signature"));
  assert.equal(status, 1);
  assert.match(stderr, /can be read by others/);
});

test("wrong usage exits 64", () => {
  for (const args of [[], ["toString"], ["sign"], ["verify", "--platform", "macos"], ["keygen", "--nope", "x"]]) assert.equal(run(...args).status, 64, args.join(" "));
  assert.equal(run("--help").status, 0);
});
