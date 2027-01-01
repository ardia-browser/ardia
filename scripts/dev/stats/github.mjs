import { execFile } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { promisify } from "node:util";
import { REPO } from "../../lib/repo.mjs";

const TRAFFIC_CACHE = join(homedir(), ".cache/ardia/github-traffic.json");
const RELEASES_CACHE = join(homedir(), ".cache/ardia/github-releases.json");

export function readCache(file) {
  try {
    return existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : null;
  } catch {
    return null;
  }
}

export const downloadsOf = (assets, ext) => assets.find((a) => a.name.endsWith(ext))?.downloads ?? 0;

const APP_TAG = /^(?:nightly|v?\d+\.\d+\.\d+(?:-[\w.]+)?)$/;
const PAGE_SIZE = 100;
const LAST_PAGE = 1000 / PAGE_SIZE;
const BATCH_SIZE = 4;
const versionOf = (tag) => tag.replace(/^v/, "");

async function releaseData(path, headers) {
  const res = await fetch(`https://api.github.com/repos/${REPO}/${path}`, { headers });
  if (res.status === 404 && path.startsWith("releases/tags/")) return null;
  if (!res.ok) throw new Error(`GitHub: ${res.status} ${await res.text()}`);
  return res.json();
}

function appRelease(release) {
  return {
    version: versionOf(release.tag_name),
    published: release.published_at ?? "",
    stable: !release.draft && !release.prerelease,
    assets: release.assets.map((a) => ({ name: a.name, downloads: a.download_count })),
  };
}

async function releasePage(page, headers) {
  const batch = await releaseData(`releases?per_page=${PAGE_SIZE}&page=${page}`, headers);
  const releases = batch.filter((r) => APP_TAG.test(r.tag_name)).map(appRelease);
  return { releases, last: batch.length < PAGE_SIZE };
}

async function olderReleases(headers, seen) {
  const refs = await releaseData("git/matching-refs/tags/", headers);
  const missing = refs
    .map(({ ref }) => ref.slice("refs/tags/".length))
    .filter((tag) => APP_TAG.test(tag) && !seen.has(versionOf(tag)));
  const older = [];
  for (let i = 0; i < missing.length; i += BATCH_SIZE) {
    const batch = missing.slice(i, i + BATCH_SIZE);
    const found = await Promise.all(batch.map((tag) => releaseData(`releases/tags/${tag}`, headers)));
    older.push(...found.filter(Boolean).map(appRelease));
  }
  return older.sort((a, b) => b.published.localeCompare(a.published));
}

async function allReleases(headers) {
  const releases = new Map();
  const add = (release) => {
    if (!releases.has(release.version)) releases.set(release.version, release);
  };
  for (let first = 1; first <= LAST_PAGE; first += BATCH_SIZE) {
    const length = Math.min(BATCH_SIZE, LAST_PAGE - first + 1);
    const pages = await Promise.all(Array.from({ length }, (_, i) => releasePage(first + i, headers)));
    for (const page of pages) page.releases.forEach(add);
    if (pages.some((page) => page.last)) return [...releases.values()];
  }
  (await olderReleases(headers, releases)).forEach(add);
  return [...releases.values()];
}

export function releaseDownloads() {
  const token = process.env.GH_TOKEN;
  return allReleases({ Accept: "application/vnd.github+json", ...(token ? { Authorization: `Bearer ${token}` } : {}) });
}

const REPO_QUERY = `{ repository(owner: "${REPO.split("/")[0]}", name: "${REPO.split("/")[1]}") { stargazerCount forkCount issues(states: OPEN) { totalCount }
  stargazers(last: 100) { edges { starredAt } } } }`;

export async function github({ now, since }) {
  const token = process.env.GH_TOKEN ?? (await promisify(execFile)("gh", ["auth", "token"])).stdout.trim();
  const headers = { Authorization: `Bearer ${token}`, Accept: "application/vnd.github+json" };
  const graphql = async (query) => {
    const res = await fetch("https://api.github.com/graphql", { method: "POST", headers, body: JSON.stringify({ query }) });
    const body = await res.json();
    if (!res.ok || body.errors) throw new Error(`GitHub GraphQL: ${res.status} ${JSON.stringify(body.errors ?? body).slice(0, 160)}`);
    return body.data.repository;
  };
  const rest = (path) => fetch(`https://api.github.com/repos/${REPO}/${path}`, { headers }).then((r) => (r.ok ? r.json() : null));
  const cachedFor = async (file, maxAge, load) => {
    const cached = readCache(file);
    if (cached && now - cached.at < maxAge) return cached;
    const fresh = load().then((value) => {
      const entry = { ...value, at: Date.now() };
      mkdirSync(dirname(file), { recursive: true });
      writeFileSync(file, JSON.stringify(entry));
      return entry;
    });
    if (!cached) return fresh;
    return Promise.race([fresh.catch(() => cached), new Promise((resolve) => setTimeout(resolve, 800, cached))]);
  };
  const [repo, newest, all, { views, referrers }] = await Promise.all([
    graphql(REPO_QUERY),
    releasePage(1, headers),
    cachedFor(RELEASES_CACHE, 3600e3, async () => ({ releases: await allReleases(headers) })),
    cachedFor(TRAFFIC_CACHE, 3600e3, async () => {
      const [views, referrers] = await Promise.all([rest("traffic/views"), rest("traffic/popular/referrers")]);
      return { views, referrers };
    }),
  ]);
  const fresh = new Set(newest.releases.map((r) => r.version));
  const releases = [...newest.releases, ...all.releases.filter((r) => !fresh.has(r.version))];
  const starTimes = repo.stargazers.edges.map((e) => Date.parse(e.starredAt));
  const latest = releases.find((r) => r.stable);
  return {
    stars: repo.stargazerCount,
    starsInWindow: starTimes.filter((t) => t >= since).length,
    stars24h: starTimes.filter((t) => t >= now - 864e5).length,
    forks: repo.forkCount,
    openIssues: repo.issues.totalCount,
    dmg: releases.reduce((sum, r) => sum + downloadsOf(r.assets, ".dmg"), 0),
    zips: releases.reduce((sum, r) => sum + downloadsOf(r.assets, ".zip"), 0),
    latest: latest && { version: latest.version, dmg: downloadsOf(latest.assets, ".dmg"), zip: downloadsOf(latest.assets, ".zip"), published: latest.published },
    views: views && { count: views.count, uniques: views.uniques },
    referrers: (referrers ?? []).slice(0, 3).map((r) => [r.referrer, r.uniques]),
  };
}
