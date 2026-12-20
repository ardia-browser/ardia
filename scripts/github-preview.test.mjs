import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const script = new vm.Script(readFileSync(new URL("../crates/ardia-app/src/github_preview.js", import.meta.url), "utf8") + "()");
const repo = "org/project";

function read(pathname, { payload, elements = {}, fetch, origin = "https://github.com" } = {}) {
  const document = {
    querySelectorAll() {
      return [{ textContent: "{" }, { textContent: "{}" }, { textContent: JSON.stringify({ payload }) }];
    },
    querySelector(selector) {
      return elements[selector];
    },
  };
  return script.runInNewContext({ document, location: { origin, pathname }, fetch, AbortSignal });
}

test("PR reports only the head commit’s checks and links to its own checks tab", async () => {
  const headSha = "a".repeat(40);
  const pullRequestsLayoutRoute = {
    repository: { ownerLogin: "org", name: "project" },
    pullRequest: { number: 42, title: "Trim logs", author: { login: "sam" }, state: "OPEN", headSha, commitsCount: 2 },
  };
  const elements = {
    [`[data-url$="commit_status_icon?oid=${headSha}"] summary [aria-label]`]: { getAttribute: () => "3 / 4 checks OK", closest: () => ({ classList: { contains: name => name === "color-fg-danger" } }) },
    '[data-channel-event-name="reviewers_updated"]': {
      querySelectorAll: selector => selector === "tool-tip" ? [{ textContent: "Alex approved these changes" }] : [],
    },
  };
  const data = { elements, payload: { pullRequestsLayoutRoute } };
  const { rows } = await read("/org/project/pull/42", data);
  assert.equal(rows[0].detail, "@sam · 2 commits");
  assert.equal(rows[0].badge, "Open");
  assert.equal(rows[1].mark, "failed");
  assert.equal(rows[1].detail, "3 / 4 checks OK");
  assert.equal(rows[1].url, "https://github.com/org/project/pull/42/checks");
  assert.match(rows[2].detail, /approved/);
  assert.equal(await read("/org/project/pull/43", data), null);
  assert.equal(await read("/other/project/pull/42", data), null);
});

test("issue links the related pull request", async () => {
  const issue = {
    number: 9, repository: { nameWithOwner: repo }, title: "Bug", state: "CLOSED", totalCommentsCount: 1,
    linkedPullRequests: { nodes: [{ number: 10, title: "Fix", state: "MERGED", url: "https://github.com/org/project/pull/10" }] },
  };
  const payload = { issueViewerRoute: { data: { repository: { issue } } } };
  const { rows } = await read("/org/project/issues/9", { payload });
  assert.equal(rows[0].detail, "1 comment");
  assert.equal(rows[0].badge, "Closed");
  assert.equal(rows[1].badge, "Merged");
  assert.equal(rows[1].url, "https://github.com/org/project/pull/10");
});

test("repository and authored lists keep up to five open requests", async () => {
  const results = Array.from({ length: 8 }, (_, number) => ({
    number, title: "Fix", repoNameWithOwner: repo, commentCount: 1, isDraft: number === 1,
    state: number ? "REPO_PULL_REQUEST_STATE_OPEN" : "REPO_PULL_REQUEST_STATE_CLOSED",
  }));
  for (const [path, name, meta] of [
    ["/org/project/pulls", "repoPullsDashboardContentRoute", "octolytics-dimension-repository_nwo"],
    ["/pulls/authored", "pullsDashboardSurfaceContentRoute", "user-login"],
  ]) {
    const elements = { [`meta[name="${meta}"]`]: { content: repo } };
    const fetch = async (url, options) => {
      assert.equal(url, "https://github.com" + path);
      assert.equal(options.mode, "same-origin");
      return { ok: true, json: async () => ({ payload: { [name]: { results } } }) };
    };
    const { rows } = await read(path, { elements, fetch });
    assert.equal(rows.length, 5);
    assert.equal(rows[0].url, "https://github.com/org/project/pull/1");
    assert.equal(rows[0].badge, "Draft");
    assert.match(rows[0].detail, /1 comment/);
  }
});

test("no request on a sign-in screen or another origin", async () => {
  let calls = 0;
  const fetch = () => { calls++; };
  assert.match((await read("/", { fetch })).empty, /Sign in/);
  assert.equal(await read("/", { fetch, origin: "https://github.com.example.org" }), null);
  assert.equal(calls, 0);
});

test("an aggregate check count without head status stays neutral", async () => {
  const pullRequestsLayoutRoute = {
    repository: { ownerLogin: "org", name: "project" },
    pullRequest: { number: 42, title: "Trim logs", state: "MERGED", isDraft: true },
  };
  const elements = { 'a[href$="/checks"]': { textContent: "Checks 10 (10)" } };
  const { rows } = await read("/org/project/pull/42/files", { elements, payload: { pullRequestsLayoutRoute } });
  assert.equal(rows[0].badge, "Merged");
  assert.equal(rows[1].mark, "checks");
  assert.equal(rows[1].detail, "10 total");
});

test("dashboard uses canonical PR paths and rejects invalid references and closed drafts", async () => {
  const elements = { 'meta[name="user-login"]': { content: "sam" } };
  const pr = { title: "Test", repoNameWithOwner: repo, number: 9, state: "OPEN", permalink: "https://github.com/logout" };
  const results = [pr, { ...pr, repoNameWithOwner: "org/.." }, { ...pr, state: "CLOSED", isDraft: true }, { ...pr, number: -1 }];
  const payload = { pullsDashboardSurfaceContentRoute: { results } };
  const fetch = async () => ({ ok: true, json: async () => ({ payload }) });
  const { rows } = await read("/", { elements, fetch });
  assert.equal(rows.length, 1);
  assert.equal(rows[0].url, "https://github.com/org/project/pull/9");
});
