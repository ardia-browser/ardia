#!/usr/bin/env node
import { existsSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

const MAC_NIGHTLY = /^v(\d+)\.(\d+)\.(\d+)-nightly\.(\d+)$/;
export const PAGE_SIZE = 100;
export const MAX_PAGES = 10;

function nightlyParts(tag) {
  const match = MAC_NIGHTLY.exec(tag ?? "");
  return match ? match.slice(1, 5).map(Number) : null;
}

function compareNightly(a, b) {
  const x = nightlyParts(a);
  const y = nightlyParts(b);
  for (let i = 0; i < 4; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return 0;
}

export function previousNightly(releases, candidate) {
  const newest = releases
    .filter((release) => release && !release.draft && nightlyParts(release.tag_name))
    .filter((release) => (release.assets ?? []).some((asset) => asset.name === `Ardia-${release.tag_name.slice(1)}.dmg`))
    .map((release) => release.tag_name)
    .filter((tag) => tag !== `v${candidate}`)
    .sort(compareNightly)
    .at(-1);
  return newest ? newest.slice(1) : "";
}

export async function findPreviousNightly(candidate, fetchPage, { maxPages = MAX_PAGES } = {}) {
  for (let page = 1; page <= maxPages; page++) {
    const releases = await fetchPage(page);
    if (!Array.isArray(releases)) throw new Error(`page ${page} of the releases isn't a list`);
    const found = previousNightly(releases, candidate);
    if (found || releases.length < PAGE_SIZE) return found;
  }
  return "";
}

export function githubPages(repo, token = process.env.GH_TOKEN) {
  return async (page) => {
    const response = await fetch(`https://api.github.com/repos/${repo}/releases?per_page=${PAGE_SIZE}&page=${page}`, {
      headers: { Accept: "application/vnd.github+json", ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    });
    if (!response.ok) throw new Error(`GitHub answered ${response.status} for page ${page} of the releases`);
    return response.json();
  };
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const candidate = process.argv[2];
  if (!candidate) {
    console.error("usage: node quick-gate-previous.mjs <candidate version>: prints the newest published Mac nightly with a DMG that isn't the candidate");
    process.exit(64);
  }
  try {
    process.stdout.write(await findPreviousNightly(candidate, githubPages("ardia-browser/ardia")));
  } catch (error) {
    console.error(`quick-gate-previous: ${error.message}`);
    process.exit(1);
  }
}
