import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { basename, dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ENGINE = fileURLToPath(new URL("./engine/", import.meta.url));
const LICENSE_FILE = /^(un)?licen[cs]e|^copying|^copyright|^notice|_licen[cs]e(\.txt|\.md)?$/i;
const SOURCE_FILE = /\.(rs|c|h|go|py|pl|js|ts|toml)$/i;
const SKIPPED_FOLDERS = new Set(["target", "node_modules", ".git", "tests", "test", "benches", "examples"]);

export const TRIPLES = {
  "macos-arm64": "aarch64-apple-darwin",
  "macos-x64": "x86_64-apple-darwin",
  "linux-x64": "x86_64-unknown-linux-gnu",
  "linux-arm64": "aarch64-unknown-linux-gnu",
  "windows-x64": "x86_64-pc-windows-msvc",
  "windows-arm64": "aarch64-pc-windows-msvc",
};

export function licenseFiles(folder) {
  const found = [];
  const walk = (at) => {
    for (const entry of readdirSync(at, { withFileTypes: true })) {
      const path = join(at, entry.name);
      if (entry.isDirectory() && !SKIPPED_FOLDERS.has(entry.name)) walk(path);
      else if (entry.isFile() && LICENSE_FILE.test(entry.name) && !SOURCE_FILE.test(entry.name)) found.push(path);
    }
  };
  walk(folder);
  return found.sort();
}

export function shippedPackages(metadata) {
  const packages = new Map(metadata.packages.map((pkg) => [pkg.id, pkg]));
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const root = metadata.packages.find((pkg) => pkg.name === "ardia-darkline");
  const reached = new Set([root.id]);
  const queue = [root.id];
  while (queue.length) {
    for (const dep of nodes.get(queue.pop()).deps) {
      if (reached.has(dep.pkg) || !dep.dep_kinds.some((kind) => kind.kind === null)) continue;
      reached.add(dep.pkg);
      queue.push(dep.pkg);
    }
  }
  return [...reached].map((id) => packages.get(id)).sort((a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en"));
}

export function notices(packages, engine = ENGINE) {
  const texts = new Map();
  const add = (path, owner) => {
    const text = readFileSync(path, "utf8").replaceAll("\r\n", "\n").trim();
    if (!text) return;
    if (!texts.has(text)) texts.set(text, new Set());
    texts.get(text).add(owner);
  };
  const inventory = [];
  const unlicensed = [];
  for (const pkg of packages) {
    if (!pkg.license && !pkg.license_file) unlicensed.push(`${pkg.name} ${pkg.version}`);
    const folder = dirname(pkg.manifest_path);
    const ours = folder.startsWith(engine.replace(/[\\/]$/, ""));
    const files = ours ? [] : licenseFiles(folder);
    for (const path of files) add(path, `${pkg.name} ${pkg.version}`);
    const credit = ours || files.length ? "" : ` (ships no license file; ${[(pkg.authors ?? []).join(", "), pkg.repository].filter(Boolean).join("; ")})`;
    inventory.push(`${pkg.name} ${pkg.version}: ${pkg.license ?? basename(pkg.license_file ?? "none")}${credit}`);
  }
  if (unlicensed.length) throw new Error(`these crates name no license: ${unlicensed.join(", ")}`);
  for (const path of licenseFiles(engine)) add(path, relative(engine, path).split(sep).join("/"));
  const sections = [...texts].map(([text, owners]) => `${[...owners].sort().join("\n")}\n\n${text}`).sort();
  const rule = `\n\n${"=".repeat(80)}\n\n`;
  return `Third-party software in ardia-darkline\n\n${inventory.join("\n")}${rule}${sections.join(rule)}\n`;
}

export function noticesFor(platform) {
  const triple = TRIPLES[platform];
  if (!triple) throw new Error(`${platform} isn't one of ${Object.keys(TRIPLES).join(", ")}`);
  const text = execFileSync("cargo", ["metadata", "--locked", "--format-version", "1", "--filter-platform", triple], { cwd: ENGINE, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 });
  return notices(shippedPackages(JSON.parse(text)));
}
