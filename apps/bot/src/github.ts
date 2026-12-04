import { tool, type ToolSet } from "ai";
import { z } from "zod";
import { lookup } from "./lookup.js";
import { REPOSITORY, REPOSITORY_URL } from "./repository.js";

interface Issue {
  number: number;
  title: string;
  body: string | null;
  state: string;
  html_url: string;
  pull_request?: { merged_at?: string | null };
  updated_at: string;
}

async function github<T>(path: string): Promise<T> {
  const response = await fetch(`https://api.github.com${path}`, {
    headers: { Accept: "application/vnd.github+json", "User-Agent": "Ardia-Discord-Bot" },
    redirect: "error",
    signal: AbortSignal.timeout(8_000),
  });
  if (!response.ok) throw new Error(`GitHub returned ${response.status}`);
  return await response.json() as T;
}

function summarize(issue: Issue, bodyLimit: number) {
  const kind = issue.pull_request ? "pull" : "issues";
  if (issue.html_url !== `${REPOSITORY_URL}/${kind}/${issue.number}`) return undefined;
  return {
    number: issue.number,
    kind: issue.pull_request ? "pull request" : "issue",
    title: issue.title,
    body: issue.body?.slice(0, bodyLimit),
    state: issue.pull_request?.merged_at ? "merged" : issue.state,
    updatedAt: issue.updated_at,
    url: issue.html_url,
  };
}

interface Release {
  tag_name: string;
  name: string | null;
  body: string | null;
  html_url: string;
  draft: boolean;
  published_at: string | null;
}

const USER_FACING_TAG = /^(v\d+\.\d+\.\d+(-nightly\.\d+)?|android-v\d+\.\d+\.\d+)$/;

export function userFacingReleases(releases: Release[], limit = 6) {
  return releases
    .filter((release) => !release.draft && USER_FACING_TAG.test(release.tag_name))
    .slice(0, limit)
    .map((release) => ({
      version: release.tag_name,
      title: release.name ?? release.tag_name,
      publishedAt: release.published_at,
      notes: release.body?.slice(0, 2_500),
      url: release.html_url,
    }));
}

export function createGitHubTools(canSearch?: () => Promise<boolean>): ToolSet {
  return {
    read_release_notes: tool({
      description: "Read the latest Ardia release notes (stable, nightly and Android builds), newest first. Use it for what's new, what got fixed, platforms, and when a build shipped.",
      inputSchema: z.object({ limit: z.number().int().min(1).max(10).optional() }),
      execute: ({ limit }) => lookup("read_release_notes", async () => ({
        releases: userFacingReleases(await github<Release[]>(`/repos/${REPOSITORY}/releases?per_page=60`), limit ?? 6),
      })),
    }),
    ...(canSearch && {
      search_github: tool({
        description: "Search public Ardia GitHub issues and pull requests. Use GitHub qualifiers like is:pr or is:open to narrow results.",
        inputSchema: z.object({ query: z.string().trim().min(1).max(200) }),
        execute: ({ query }) => lookup("search_github", async () => {
          if (!await canSearch()) return { error: "GitHub keyword search is unavailable for this conversation." };
          const params = new URLSearchParams({
            q: `${query} repo:${REPOSITORY}`,
            per_page: "8",
          });
          const { items, incomplete_results } = await github<{ items: Issue[]; incomplete_results: boolean }>(
            `/search/issues?${params}`,
          );
          return { results: items.flatMap((issue) => summarize(issue, 600) ?? []), incomplete: incomplete_results };
        }),
      }),
    }),
    read_github: tool({
      description: "Read a public Ardia GitHub issue or pull request by number, including its description and recent conversation.",
      inputSchema: z.object({ number: z.number().int().min(1).max(2_147_483_647) }),
      execute: ({ number }) => lookup("read_github", async () => {
        const path = `/repos/${REPOSITORY}/issues/${number}`;
        const issue = await github<Issue & { comments: number }>(path);
        const item = summarize(issue, 6_000);
        if (!item) return { error: "Issue or pull request is outside Ardia." };
        const page = Math.max(1, Math.floor((issue.comments - 5) / 5) + 1);
        const pages = issue.comments ? await Promise.all(
          Array.from({ length: Math.ceil(issue.comments / 5) - page + 1 }, (_, index) =>
            github<Array<{ body: string; html_url: string }>>(`${path}/comments?per_page=5&page=${page + index}`),
          ),
        ).catch(() => undefined) : [];
        const comments = pages?.flat().slice(-5);
        return {
          ...item,
          comments: comments?.map(({ body, html_url }) => ({ text: body.slice(0, 800), url: html_url })),
        };
      }),
    }),
  };
}
