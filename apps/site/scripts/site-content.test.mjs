import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const generated = new Set(["node_modules", "dist", ".astro", ".local"]);
const retired = /(?:^|[^a-z0-9])(?:[a]rc|[d]ia)(?:browser)?(?![a-z0-9])|browser[\s.-]*company|\b[b]cny\b/i;

function* siteFiles(dir = "") {
  for (const entry of readdirSync(join(root, dir), { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory() && !generated.has(path)) yield* siteFiles(path);
    if (entry.isFile()) yield path;
  }
}

function mentionsRetiredBrowser(text) {
  return retired.test(text.replace(/([a-z])([A-Z])/g, "$1 $2"));
}

function withoutGeometry(path, text) {
  if (path.endsWith(".css")) return text.replace(/\b[a]rc by /g, "");
  if (!path.endsWith(".ts")) return text;
  return text
    .replace(/pen\.[a]rc\(|moonSky\.[a]rc\b|\$\{[a]rc\}/g, "")
    .replace(/(?:const|float) [a]rc = |\b(?:sin|cos)\([a]rc\)/g, "")
    .replace(/\* [a]rc\b|^\s*[a]rc,$/gm, "");
}

test("site paths and content stay free of retired browser references", () => {
  const hits = [];
  for (const path of siteFiles()) {
    const bytes = readFileSync(join(root, path));
    if (mentionsRetiredBrowser(path) || (!bytes.includes(0) && mentionsRetiredBrowser(withoutGeometry(path, bytes.toString())))) hits.push(path);
  }
  assert.deepEqual(hits, []);
});

test("each release video has a clip and poster on the site", () => {
  const notes = join(root, "src/content/release-notes");
  const assets = new Set(readdirSync(join(root, "public/release-videos")));
  for (const name of readdirSync(notes).filter((name) => name.endsWith(".md"))) {
    const video = readFileSync(join(notes, name), "utf8").match(/^video: (.+)$/m)?.[1];
    if (!video) continue;
    for (const ext of ["mp4", "jpg"]) assert.ok(assets.has(`${video}.${ext}`), `${name} needs ${video}.${ext}`);
  }
});
