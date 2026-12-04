import { REPOSITORY } from "../repository.js";

export interface GitHubIssue {
  number: number;
  title: string;
  state: "open" | "closed";
  state_reason?: string | null;
  html_url: string;
  pull_request?: unknown;
}

async function request<T>(path: string, token: string | undefined, init: RequestInit = {}): Promise<T> {
  const response = await fetch(`https://api.github.com${path}`, {
    ...init,
    headers: {
      Accept: "application/vnd.github+json",
      "User-Agent": "Ardia-Discord-Bot",
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    redirect: "error",
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) throw new Error(`GitHub returned ${response.status}`);
  return await response.json() as T;
}

export function getIssue(number: number, token?: string): Promise<GitHubIssue> {
  return request(`/repos/${REPOSITORY}/issues/${number}`, token);
}

export function createIssue(token: string, issue: { title: string; body: string; labels: string[] }): Promise<GitHubIssue> {
  return request(`/repos/${REPOSITORY}/issues`, token, { method: "POST", body: JSON.stringify(issue) });
}

export async function searchIssues(words: string[], token?: string): Promise<GitHubIssue[]> {
  const params = new URLSearchParams({ q: `${words.join(" ")} repo:${REPOSITORY} is:issue in:title`, per_page: "10" });
  const result = await request<{ items: GitHubIssue[] }>(`/search/issues?${params}`, token);
  return result.items.filter((item) => !item.pull_request);
}
