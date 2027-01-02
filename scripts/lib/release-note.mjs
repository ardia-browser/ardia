#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const REPO_ROOT = fileURLToPath(new URL("../..", import.meta.url));
const KEYS = new Set(["date", "headline", "video"]);
const PLATFORM_LABELS = Object.freeze({ macos: "macOS", linux: "Linux", windows: "Windows" });

function validatePlatformLabels(body, path) {
  const spans = [...body.matchAll(/<span\b[^>]*platform-label[^>]*>/gi)];
  const metadata = [...body.matchAll(/<span class="platform-label" data-platforms="([^"]+)">([^<]+)<\/span>/g)];
  if (spans.length !== metadata.length) throw new Error(`${path}: platform labels use <span class="platform-label" data-platforms="macos,linux,windows">…</span>`);

  for (const match of metadata) {
    const [tag, values, label] = match;
    const start = match.index ?? 0;
    const lineStart = body.lastIndexOf("\n", start - 1) + 1;
    const linePrefix = body.slice(lineStart, start);
    const hasSection = /^## .+$/m.test(body.slice(0, lineStart));
    if (linePrefix !== "- " || !hasSection) throw new Error(`${path}: platform labels belong at the start of a release-note item`);

    const platforms = values.split(",");
    if (!platforms.length || platforms.some((platform) => !Object.hasOwn(PLATFORM_LABELS, platform)) || new Set(platforms).size !== platforms.length) {
      throw new Error(`${path}: unknown or repeated platform in ${tag}`);
    }
    const expected = platforms.map((platform) => PLATFORM_LABELS[platform]).join(", ");
    if (label !== expected) throw new Error(`${path}: platform label must read "${expected}"`);
  }
}

function trackedVideoExists(rel, repoRoot = REPO_ROOT) {
  const env = { ...process.env, GIT_NO_LAZY_FETCH: "1" };
  const tree = spawnSync("git", ["-C", repoRoot, "ls-tree", "--name-only", "HEAD", "--", rel], { encoding: "utf8", env });
  if (tree.status !== 0 || tree.stdout.trim() !== rel) return false;
  const deleted = spawnSync("git", ["-C", repoRoot, "ls-files", "-d", "--", rel], { encoding: "utf8", env });
  return deleted.status === 0 && deleted.stdout.trim() === "";
}

function scalar(raw, where) {
  const text = raw.trim();
  if (text.startsWith('"')) {
    if (!/^"(?:[^"\\]|\\.)*"$/.test(text)) throw new Error(`${where}: unterminated double-quoted value`);
    return JSON.parse(text);
  }
  if (text.startsWith("'")) {
    if (!/^'(?:[^']|'')*'$/.test(text)) throw new Error(`${where}: unterminated single-quoted value`);
    return text.slice(1, -1).replaceAll("''", "'");
  }
  if (/^[&*!|>%@`{[]/.test(text) || / #|: /.test(text) || text.endsWith(":")) {
    throw new Error(`${where}: quote this value; YAML reads it as something other than plain text`);
  }
  return text;
}

export function releaseNote(path, { checkVideo = true, repoRoot = REPO_ROOT } = {}) {
  const text = readFileSync(path, "utf8");
  const block = /^---\n([\s\S]*?)\n---\n/.exec(text);
  if (!block) throw new Error(`${path} has no --- frontmatter block`);
  const meta = {};
  block[1].split("\n").forEach((line, i) => {
    const where = `${path}:${i + 2}`;
    const field = /^([a-z]+):(.*)$/.exec(line);
    if (!field) throw new Error(`${where}: frontmatter lines are \`key: value\`, one per line`);
    if (!KEYS.has(field[1])) throw new Error(`${where}: unknown key ${field[1]} (date, headline, video)`);
    meta[field[1]] = scalar(field[2], where);
  });
  if (!/^\d{4}-\d{2}-\d{2}$/.test(meta.date ?? "")) throw new Error(`${path} needs date: YYYY-MM-DD`);
  if (!meta.headline) throw new Error(`${path} needs a headline`);
  if (meta.video !== undefined) {
    if (!/^[a-z0-9-]+$/.test(meta.video)) throw new Error(`${path}: video is a file name like fixes-0243n1`);
    if (checkVideo) {
      const rel = `apps/site/public/release-videos/${meta.video}.mp4`;
      const film = join(repoRoot, rel);
      if (!existsSync(film) && !trackedVideoExists(rel, repoRoot)) throw new Error(`${path}: no ${rel}`);
    }
  }
  const body = text.slice(block[0].length).replace(/^\n+/, "");
  validatePlatformLabels(body, path);
  return { date: meta.date, headline: meta.headline, video: meta.video ?? "", body };
}

function main() {
  const [path, field] = process.argv.slice(2);
  if (!path || !["date", "headline", "video", "body"].includes(field)) {
    console.error("usage: release-note.mjs <notes.md> date|headline|video|body");
    process.exitCode = 64;
    return;
  }
  try {
    process.stdout.write(`${releaseNote(path)[field]}${field === "body" ? "" : "\n"}`);
  } catch (e) {
    console.error(`error: ${e.message}`);
    process.exitCode = 1;
  }
}

if (process.argv[1] && existsSync(process.argv[1]) && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) main();
