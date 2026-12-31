import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { plan } from "./plan.mjs";

export const REPO = fileURLToPath(new URL("../../", import.meta.url));

export const tracked = (root = REPO) => {
  const run = spawnSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });
  assert.equal(run.status, 0, run.stderr);
  return run.stdout.split("\0").filter(Boolean);
};

function balanced(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at++) {
    if (text[at] === '"') {
      for (at++; at < text.length && text[at] !== '"'; at++) if (text[at] === "\\") at++;
    } else if (text[at] === "(") depth++;
    else if (text[at] === ")" && --depth === 0) return text.slice(open + 1, at);
  }
  return null;
}

function topLevelArgs(text) {
  const args = [];
  let depth = 0;
  let start = 0;
  for (let at = 0; at < text.length; at++) {
    if (text[at] === '"') {
      for (at++; at < text.length && text[at] !== '"'; at++) if (text[at] === "\\") at++;
    } else if (text[at] === "(") depth++;
    else if (text[at] === ")") depth--;
    else if (text[at] === "," && depth === 0) {
      args.push(text.slice(start, at).trim());
      start = at + 1;
    }
  }
  args.push(text.slice(start).trim());
  return args.filter(Boolean);
}

function embeddedTarget(inner, crate, dir) {
  const concat = inner.match(/^concat!\s*/);
  const args = concat ? topLevelArgs(balanced(inner, concat[0].length) ?? "") : [inner.trim()];
  let base = dir;
  let path = "";
  for (const arg of args) {
    const literal = arg.match(/^"((?:[^"\\]|\\.)*)"$/);
    if (literal) path += literal[1];
    else if (/^env!\s*\(\s*"CARGO_MANIFEST_DIR"\s*\)$/.test(arg) && path === "") base = crate;
    else if (/^env!\s*\(\s*"OUT_DIR"\s*\)$/.test(arg)) return null;
    else path += "any";
  }
  return posix.normalize(posix.join(base, path));
}

function inTestCode(file, text, offset) {
  if (/(?:^|\/)tests\/|(?:^|\/)(?:tests|[\w]+_tests|test_[\w]+)\.rs$/.test(file)) return true;
  for (const module of text.matchAll(/#\[cfg\((?:all\()?test\b[^\]]*\]\s*\n\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g)) {
    const open = module.index + module[0].length - 1;
    if (open < offset && offset < blockEnd(text, open)) return true;
  }
  return false;
}

function blockEnd(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at++) {
    if (text[at] === '"') {
      for (at++; at < text.length && text[at] !== '"'; at++) if (text[at] === "\\") at++;
    } else if (text.startsWith("//", at)) {
      at = text.indexOf("\n", at);
      if (at < 0) break;
    } else if (/^'(?:\\.|[^\\'])'/.test(text.slice(at, at + 4))) {
      at = text.indexOf("'", at + 1 + (text[at + 1] === "\\" ? 2 : 1));
    } else if (text[at] === "{") depth++;
    else if (text[at] === "}" && --depth === 0) return at;
  }
  return text.length;
}

function itemEnd(text, from) {
  let depth = 0;
  for (let at = from; at < text.length; at++) {
    if (text[at] === '"') {
      for (at++; at < text.length && text[at] !== '"'; at++) if (text[at] === "\\") at++;
    } else if (text[at] === "(" || text[at] === "[") depth++;
    else if (text[at] === ")" || text[at] === "]") depth--;
    else if (depth === 0 && text[at] === ";") return at;
    else if (depth === 0 && text[at] === "{") return blockEnd(text, at);
  }
  return text.length;
}

function cfgPredicate(tokens, at = 0) {
  const name = tokens[at];
  if (name === undefined || "(),=".includes(name)) throw new Error("not a cfg predicate");
  if (tokens[at + 1] === "=") return [{ key: name, value: tokens[at + 2]?.slice(1, -1) }, at + 3];
  if (tokens[at + 1] !== "(") return [{ flag: name }, at + 1];
  const children = [];
  for (at += 2; tokens[at] !== ")"; ) {
    if (at >= tokens.length) throw new Error("unclosed cfg predicate");
    const [child, next] = cfgPredicate(tokens, at);
    children.push(child);
    at = tokens[next] === "," ? next + 1 : next;
  }
  return [{ call: name, children }, at + 1];
}

function impliesMacos(predicate) {
  if (predicate.key) return predicate.key === "target_os" && predicate.value === "macos";
  if (predicate.call === "all") return predicate.children.some(impliesMacos);
  if (predicate.call === "any") return predicate.children.length > 0 && predicate.children.every(impliesMacos);
  if (predicate.call === "not") return predicate.children.length === 1 && holdsOffMacos(predicate.children[0]);
  return false;
}

function holdsOffMacos(predicate) {
  if (predicate.call === "all") return predicate.children.every(holdsOffMacos);
  if (predicate.call === "any") return predicate.children.some(holdsOffMacos);
  if (predicate.call === "not") return predicate.children.length === 1 && impliesMacos(predicate.children[0]);
  return false;
}

function macosCfg(condition) {
  const tokens = condition.match(/\w+|"(?:[^"\\]|\\.)*"|[(),=]/g) ?? [];
  try {
    const [predicate, at] = cfgPredicate(tokens);
    return at === tokens.length && impliesMacos(predicate);
  } catch {
    return false;
  }
}

const MACOS_FILE = /^\s*#!\[cfg\(target_os\s*=\s*"macos"\)\]/m;
const gatedByMacos = (attributes) => [...attributes.matchAll(/#\[cfg\(([^\]]*)\)\]/g)].some((found) => macosCfg(found[1]));

function declaredBehindMacos(file, crate, known, read, seen = new Map()) {
  if (seen.has(file)) return seen.get(file);
  seen.set(file, false);
  const stem = posix.basename(file, ".rs");
  const dir = posix.dirname(file);
  if (dir === `${crate}/src` && (stem === "lib" || stem === "main")) return false;
  const name = stem === "mod" ? posix.basename(dir) : stem;
  const above = stem === "mod" ? posix.dirname(dir) : dir;
  const declaration = new RegExp(`((?:#\\[[^\\]]*\\]\\s*)*)(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${name}\\s*;`, "g");
  const routes = [`${above}/mod.rs`, `${above}/lib.rs`, `${above}/main.rs`, `${above}.rs`]
    .filter((parent) => known.has(parent))
    .flatMap((parent) => [...read(parent).matchAll(declaration)].map((found) => ({ parent, attributes: found[1] })));
  const behind = routes.length > 0 && routes.every(({ parent, attributes }) => gatedByMacos(attributes) || MACOS_FILE.test(read(parent)) || declaredBehindMacos(parent, crate, known, read, seen));
  seen.set(file, behind);
  return behind;
}

function blocks(text) {
  const pairs = [];
  const open = [];
  for (let at = 0; at < text.length; at++) {
    if (text[at] === '"') {
      for (at++; at < text.length && text[at] !== '"'; at++) if (text[at] === "\\") at++;
    } else if (text.startsWith("//", at)) {
      at = text.indexOf("\n", at);
      if (at < 0) break;
    } else if (/^'(?:\\.|[^\\'])'/.test(text.slice(at, at + 4))) {
      at = text.indexOf("'", at + 1 + (text[at + 1] === "\\" ? 2 : 1));
    } else if (text[at] === "{") open.push(at);
    else if (text[at] === "}" && open.length) pairs.push([open.pop(), at]);
  }
  return pairs;
}

const TARGET_OS_IS_MACOS = /^(?:std::)?env::var\(\s*"CARGO_CFG_TARGET_OS"\s*\)\.as_deref\(\)\s*==\s*Ok\(\s*"macos"\s*\)$/;
const TARGET_OS_IS_NOT_MACOS = /^(?:std::)?env::var\(\s*"CARGO_CFG_TARGET_OS"\s*\)\.as_deref\(\)\s*!=\s*Ok\(\s*"macos"\s*\)$/;

function macosRegions(text) {
  if (MACOS_FILE.test(text)) return [[0, text.length]];
  const regions = [];
  for (const found of text.matchAll(/#\[cfg\(([^\]]*)\)\]/g)) {
    if (macosCfg(found[1])) regions.push([found.index, itemEnd(text, found.index + found[0].length)]);
  }
  const functions = [...text.matchAll(/\bfn\s+(\w+)[^{;]*\{/g)].map((found) => ({ name: found[1], start: found.index, end: blockEnd(text, found.index + found[0].length - 1) }));
  const within = (offset) => regions.some(([start, end]) => start <= offset && offset < end);
  if (text.includes("CARGO_CFG_TARGET_OS")) {
    const pairs = blocks(text);
    for (const found of text.matchAll(/\bif\s+([^{;]*?)\s*\{/g)) {
      const condition = found[1].trim();
      if (!condition.includes("||") && condition.split("&&").some((part) => TARGET_OS_IS_MACOS.test(part.trim()))) {
        regions.push([found.index, blockEnd(text, found.index + found[0].length - 1)]);
      }
      const body = text.slice(found.index + found[0].length).match(/^\s*return\b[^{};]*;?\s*\}/);
      if (body && !/\belse\s*$/.test(text.slice(0, found.index)) && !condition.includes("&&") && condition.split("||").some((part) => TARGET_OS_IS_NOT_MACOS.test(part.trim()))) {
        const enclosing = pairs.filter(([open, close]) => open < found.index && found.index < close).sort((a, b) => b[0] - a[0])[0];
        regions.push([found.index, enclosing ? enclosing[1] : text.length]);
      }
    }
  }
  for (let grew = true; grew;) {
    grew = false;
    for (const fn of functions) {
      if (fn.name === "main" || within(fn.start)) continue;
      const uses = [...text.matchAll(new RegExp(`\\b${fn.name}\\b`, "g"))].map((use) => use.index).filter((at) => at < fn.start || at > fn.end);
      if (uses.length && uses.every(within)) {
        regions.push([fn.start, fn.end]);
        grew = true;
      }
    }
  }
  return regions;
}

export function workspaceCrates(root, files) {
  const manifests = new Set(files.filter((file) => file === "Cargo.toml" || file.endsWith("/Cargo.toml")));
  const rootManifest = readFileSync(join(root, "Cargo.toml"), "utf8");
  const members = JSON.parse(rootManifest.match(/^members = (\[[^\]]*\])/m)[1].replace(/,\s*\]/, "]"));
  const crates = new Set();
  const pending = [""];
  while (pending.length) {
    const dir = pending.pop();
    const manifest = readFileSync(join(root, dir, "Cargo.toml"), "utf8");
    const reached = dir === "" ? members : [];
    for (const [, path] of manifest.matchAll(/\bpath\s*=\s*"([^"]+)"/g)) reached.push(posix.normalize(posix.join(dir, path)));
    for (const next of reached) {
      if (!crates.has(next) && manifests.has(`${next}/Cargo.toml`)) {
        crates.add(next);
        pending.push(next);
      }
    }
  }
  return { crates: [...crates].sort() };
}

export function embeddedInputs(root = REPO) {
  const files = tracked(root);
  const known = new Set(files);
  const { crates } = workspaceCrates(root, files);
  const crateOf = (file) => crates.filter((crate) => file.startsWith(`${crate}/`)).sort((a, b) => b.length - a.length)[0];
  const exists = (path) => path !== "" && !path.startsWith("..") && (known.has(path) || files.some((file) => file.startsWith(`${path}/`)));
  const inputs = [];
  const texts = new Map();
  const read = (file) => texts.get(file) ?? texts.set(file, readFileSync(join(root, file), "utf8")).get(file);
  for (const file of files.filter((file) => file.endsWith(".rs") && crateOf(file))) {
    const crate = crateOf(file);
    const text = read(file);
    let regions;
    let behind;
    const macos = (offset) => (behind ??= declaredBehindMacos(file, crate, known, read)) || (regions ??= macosRegions(text)).some(([start, end]) => start <= offset && offset < end);
    for (const found of text.matchAll(/\binclude(?:_str|_bytes)?!\s*\(/g)) {
      const inner = balanced(text, found.index + found[0].length - 1);
      const path = inner && embeddedTarget(inner, crate, posix.dirname(file));
      if (path) inputs.push({ file, crate, path, reads: [path], test: inTestCode(file, text, found.index), build: false, macos: macos(found.index) });
    }
    if (posix.basename(file) !== "build.rs") continue;
    const extensions = [...text.matchAll(/\bext\s*==\s*"(\w+)"/g)].map((found) => found[1]);
    for (const found of text.matchAll(/"([\w.@-]+(?:\/[\w.@-]+)+)"/g)) {
      const path = [posix.join(crate, found[1]), posix.normalize(found[1])].find(exists);
      if (!path) continue;
      const probe = known.has(path) ? path : `${path}/any`;
      const reads = known.has(path) ? [path] : files.filter((tracked) => tracked.startsWith(`${path}/`) && (!extensions.length || extensions.includes(posix.extname(tracked).slice(1))));
      inputs.push({ file, crate, path: probe, reads, test: false, build: true, macos: macos(found.index) });
    }
  }
  return { inputs };
}

const PLATFORMS = ["macos", "linux", "windows", "ios", "android"];

export function unwatchedEmbeds({ inputs }, planned = (path) => plan([path])) {
  const plans = new Map();
  const scope = (path) => plans.get(path) ?? plans.set(path, planned(path)).get(path);
  const misses = new Set();
  for (const { file, path, reads, test, macos } of inputs) {
    if (path.startsWith("..")) {
      misses.add(`${file} embeds ${path}, outside the repository`);
      continue;
    }
    const platforms = PLATFORMS.filter((platform) => scope(file)[platform] && (platform === "macos" || !macos));
    for (const read of new Set([path, ...reads])) {
      if (!scope(read).rust) misses.add(`${file} reads ${read}, but plan.mjs skips the Rust checks when only it changes`);
      const skipped = platforms.filter((platform) => !scope(read)[platform]);
      if (skipped.length && (!test || skipped.length === platforms.length)) misses.add(`${file} reads ${read}, but plan.mjs skips ${skipped.join(", ")} when only it changes`);
    }
  }
  return [...misses].sort();
}
