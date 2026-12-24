import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { testFolder } from "../lib/test-folder.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const signing = join(root, "engine", "scripts", "signing");
const appEntitlements = ["Ardia", "Ardia-ICloudPasskeys"].map((name) => join(root, "crates", "app", "resources", "release", `${name}.entitlements`));
const helpers = ["Chromium Helper.app", "Chromium Helper (Alerts).app", "Chromium Helper (Renderer).app", "Chromium Helper (GPU).app", "Chromium Helper (Aperitif Renderer).app"];
const protections = {
  "com.apple.security.hardened-process": "<true/>",
  "com.apple.security.hardened-process.checked-allocations": "<true/>",
  "com.apple.security.hardened-process.checked-allocations.soft-mode": "<true/>",
  "com.apple.security.hardened-process.dyld-ro": "<true/>",
  "com.apple.security.hardened-process.enhanced-security-version-string": "<string>2</string>",
  "com.apple.security.hardened-process.hardened-heap": "<true/>",
};
const release = (name) => readFileSync(join(root, "scripts", "release", name), "utf8");
const checks = release("verify.sh").match(/for code in "\$app" "\$fwv"\/Helpers\/\*\.app [\s\S]*?\ndone\n/)[0];

const plistOf = (file) => readFileSync(file, "utf8").replace(/\s+/g, "");

function assertProtected(file, name) {
  const plist = plistOf(file);
  for (const [key, value] of Object.entries(protections)) assert.ok(plist.includes(`<key>${key}</key>${value}`), `${name}: ${key} in ${file}`);
}

function verify(box, entitlements) {
  return spawnSync("bash", ["-c", `set -eu
die() { echo "$*" >&2; exit 1; }
entitlements() { ${entitlements}; }
app="$1/Ardia.app"; fwv="$1"
${checks}`, "bash", box], { encoding: "utf8" });
}

test("the app, every helper and the crash handler are signed with Enhanced Security", () => {
  for (const file of appEntitlements) assertProtected(file, "Ardia.app");
  for (const swiftShader of [false, true]) {
    const box = testFolder("ardia-enhanced-security-");
    if (swiftShader) {
      mkdirSync(join(box, "Libraries"));
      writeFileSync(join(box, "Libraries", "libvk_swiftshader.dylib"), "");
    }
    for (const helper of helpers) mkdirSync(join(box, "Helpers", helper), { recursive: true });
    const script = release("prepare-export.sh").match(/for helper in "\$fwv"\/Helpers\/\*\.app; do\n[\s\S]*?chrome_crashpad_handler" &\n/)[0];
    const signed = spawnSync("bash", ["-c", `set -eu
sign_as() { printf '%s\\n' "$*"; }
identity=id; entitlements_dir="$2"; fwv="$1"; sign_pids=()
${script}wait`, "bash", box, signing], { encoding: "utf8" });
    assert.equal(signed.status, 0, signed.stderr);
    const lines = signed.stdout.trim().split("\n");
    assert.equal(lines.length, helpers.length + 1);
    for (const name of [...helpers, "chrome_crashpad_handler"]) {
      const line = lines.find((text) => text.endsWith(`/${name}`));
      const file = line?.match(/--entitlements (.*?\.entitlements)/)?.[1];
      assert.ok(file, `${name} is signed with entitlements: ${line}`);
      assertProtected(file, name);
      const makesCode = name.includes("Renderer") || (swiftShader && name.includes("GPU"));
      const jit = plistOf(file).match(/<key>com\.apple\.security\.cs\.allow-jit<\/key>(<\w+\/>)/)?.[1];
      assert.equal(jit, makesCode ? "<true/>" : undefined, `${name}: only helpers that make code at run time may`);
    }
  }
});

test("verify.sh refuses a build where one executable lacks a protection", () => {
  const box = testFolder("ardia-enhanced-security-verify-");
  for (const helper of helpers) mkdirSync(join(box, "Helpers", helper), { recursive: true });
  const all = Object.entries(protections).map(([key, value]) => `<key>${key}</key>\n\t${value}`).join("\n");
  writeFileSync(join(box, "all"), all);
  assert.equal(verify(box, `cat "${box}/all"`).status, 0);
  for (const key of Object.keys(protections)) {
    const entry = `<key>${key}</key>\n\t${protections[key]}`;
    for (const changed of ["", `<key>${key}</key>\n\t<false/>`, `<key>${key}</key>\n\t<string>1</string>`]) {
      assert.ok(all.includes(entry));
      writeFileSync(join(box, "some"), all.replace(entry, changed));
      for (const name of ["Ardia.app", helpers[0], "chrome_crashpad_handler"]) {
        const refused = verify(box, `case "$1" in */"${name}") cat "${box}/some" ;; *) cat "${box}/all" ;; esac`);
        assert.equal(refused.status, 1);
        assert.equal(refused.stderr.trim(), `${name} isn't signed with ${key} ${protections[key]}`);
      }
    }
  }
});

test("verify.sh reads the protections back from what codesign signed", { skip: process.platform !== "darwin" && "macOS only" }, () => {
  const box = testFolder("ardia-enhanced-security-signed-");
  mkdirSync(join(box, "Helpers"));
  const sign = (name, file) => {
    const code = join(box, name);
    copyFileSync("/usr/bin/true", code);
    const signed = spawnSync("codesign", ["--force", "--sign", "-", "--timestamp=none", "--options", "runtime", "--entitlements", file, code], { encoding: "utf8" });
    assert.equal(signed.status, 0, signed.stderr);
  };
  sign("Ardia.app", appEntitlements[0]);
  sign("Helpers/Chromium Helper (Renderer).app", join(signing, "renderer.entitlements"));
  sign("Helpers/Chromium Helper (GPU).app", join(signing, "gpu.entitlements"));
  sign("Helpers/chrome_crashpad_handler", join(signing, "helper.entitlements"));
  const read = release("verify.sh").match(/^entitlements\(\) \{ (.*); \}$/m)[1];
  const passed = verify(box, read);
  assert.equal(passed.status, 0, passed.stderr);
});
