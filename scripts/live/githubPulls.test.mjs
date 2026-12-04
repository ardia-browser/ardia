import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const SCRIPT = readFileSync(new URL("../../crates/ardia-state/src/live/github_pulls.js", import.meta.url), "utf8");

const row = (over = {}) => ({
  author: { displayLogin: "octofixture" },
  category: null,
  commentCount: 2,
  id: "PR_kwDOFIXTURE1",
  isDraft: false,
  number: 101,
  permalink: "https://github.com/fixtures-org/fixtures-repo/pull/101",
  repoNameWithOwner: "fixtures-org/fixtures-repo",
  title: "Fixture authored pull",
  updatedAt: "2026-11-14T10:00:00+00:00",
  ...over,
});

const slim = (r) => ({
  id: r.id,
  number: r.number,
  title: r.title,
  url: r.permalink,
  repo: r.repoNameWithOwner,
  author: r.author && r.author.displayLogin,
  updatedAt: r.updatedAt,
  draft: !!r.isDraft,
  comments: r.commentCount == null ? null : r.commentCount,
  category: r.category || null,
  labels: [],
});

const dashboard = (results, totalPages = 1, currentPage = 1) => ({ payload: { pullsDashboardSurfaceContentRoute: { results, pageInfo: { currentPage, totalPages, totalCount: results.length } } } });
const deferred = (results) => ({ payload: { pullsInboxSurfaceContentDeferredData: { results } } });
const inbox = (results) => ({ payload: { pullsInboxSurfaceContentRoute: { results } } });

function run(fixtures, login = "octofixture") {
  const requests = [];
  const document = { querySelector: () => (login ? { content: login } : null), location: { pathname: login ? "/pulls/authored" : "/login" } };
  class FakeXHR {
    open(method, url) {
      this.url = url;
    }
    setRequestHeader() {}
    send() {
      requests.push(this.url);
      const hit = fixtures[this.url] ?? fixtures[this.url.split("?")[0]];
      this.status = hit ? 200 : 404;
      this.responseText = hit ? JSON.stringify(hit) : "";
      this.responseURL = hit ? `https://github.com${this.url}` : "https://github.com/login";
    }
  }
  let posted;
  new Function("post", "document", "XMLHttpRequest", SCRIPT)((kind, json) => {
    assert.equal(kind, "result");
    posted = JSON.parse(json);
  }, document, FakeXHR);
  return { posted, requests };
}

test("the script posts its result as text and parses as a function body", () => {
  assert.ok(SCRIPT.startsWith("post('result', JSON.stringify("));
  assert.doesNotThrow(() => new Function("post", "document", "XMLHttpRequest", SCRIPT));
});

test("a signed-in page returns slim authored and review sections with review decisions", () => {
  const { posted } = run({
    "/pulls/authored": dashboard([row()]),
    "/pulls/reviews": dashboard([row({ id: "PR_kwDOFIXTURE2", number: 102, title: "Fixture review pull", commentCount: null })]),
    "/pulls/inbox/deferred": deferred([{ id: "PR_kwDOFIXTURE1", reviewDecisionState: "APPROVED" }]),
    "/pulls/inbox/queries": inbox([{ id: "PR_kwDOFIXTURE2", category: "MERGE_CONFLICTS" }]),
  });
  assert.equal(posted.signedOut, false);
  assert.equal(posted.login, "octofixture");
  assert.deepEqual(posted.authored, [slim(row())]);
  assert.equal(posted.reviewRequested[0].comments, null);
  assert.deepEqual(posted.deferred, [{ id: "PR_kwDOFIXTURE1", review: "APPROVED" }]);
  assert.deepEqual(posted.conflicts, ["PR_kwDOFIXTURE2"]);
});

test("only the two known inbox filters are requested", () => {
  const { requests } = run({ "/pulls/authored": dashboard([row()]) });
  const filters = requests.filter((url) => url.startsWith("/pulls/inbox/queries")).map((url) => new URL(url, "https://github.com").searchParams.get("filter"));
  assert.deepEqual(filters.sort(), ["ready-to-merge", "waiting-for-review"]);
});

test("pages are read until totalPages and capped at four", () => {
  const pages = {};
  for (let page = 1; page <= 6; page++) pages[page === 1 ? "/pulls/authored" : `/pulls/authored?page=${page}`] = dashboard([row({ id: `PR_${page}`, number: page })], 6, page);
  Object.assign(pages, { "/pulls/reviews": dashboard([]), "/pulls/inbox/queries": inbox([]), "/pulls/inbox/deferred": deferred([]) });
  const { posted, requests } = run(pages);
  assert.equal(posted.authored.length, 4);
  assert.equal(requests.filter((url) => url.startsWith("/pulls/authored")).length, 4);
});

test("without the user-login meta the page is signed out", () => {
  assert.deepEqual(run({ "/pulls/authored": dashboard([]) }, null).posted, { signedOut: true });
});

test("a login redirect on the authored request is signed out", () => {
  const document = { querySelector: () => ({ content: "octofixture" }) };
  class LoginXHR {
    open() {}
    setRequestHeader() {}
    send() {
      this.status = 200;
      this.responseText = "<html></html>";
      this.responseURL = "https://github.com/login";
    }
  }
  let posted;
  new Function("post", "document", "XMLHttpRequest", SCRIPT)((kind, json) => (posted = JSON.parse(json)), document, LoginXHR);
  assert.deepEqual(posted, { signedOut: true });
});

test("a page whose payload changes shape reports an error, not an empty list", () => {
  const { posted } = run({ "/pulls/authored": { payload: { pullsDashboardSurfaceContentRoute: { results: [row()].concat([null, 5]) } } }, "/pulls/reviews": { payload: { pullsDashboardSurfaceContentRoute: { results: "nope" } } } });
  assert.equal(posted.signedOut, false);
  assert.ok(posted.error);
  assert.deepEqual([posted.authored, posted.reviewRequested], [[], []]);
});

const ok = (json) => ({ status: 200, body: JSON.stringify(json) });
const status = (code) => ({ status: code, body: "" });
const routes = (table) => (url) => table[url] ?? table[url.split("?")[0]] ?? status(404);

function serve(route) {
  const requests = [];
  const document = { querySelector: () => ({ content: "octofixture" }) };
  class RouteXHR {
    open(method, url) {
      this.url = url;
    }
    setRequestHeader() {}
    send() {
      requests.push(this.url);
      const hit = route(this.url);
      this.status = hit.status;
      this.responseText = hit.body;
      this.responseURL = hit.responseURL ?? `https://github.com${this.url}`;
    }
  }
  let posted;
  new Function("post", "document", "XMLHttpRequest", SCRIPT)((kind, json) => {
    assert.equal(kind, "result");
    posted = JSON.parse(json);
  }, document, RouteXHR);
  return { posted, requests };
}

const quietInbox = { "/pulls/inbox/queries": ok(inbox([])), "/pulls/inbox/deferred": ok(deferred([])) };

test("a rate limit or outage on the authored request is an error, not a sign-out", () => {
  for (const code of [429, 503]) {
    const { posted } = serve(routes({ ...quietInbox, "/pulls/authored": status(code), "/pulls/reviews": ok(dashboard([row({ id: "PR_kwDOFIXTURE2", number: 102 })])) }));
    assert.equal(posted.signedOut, false, `status ${code}`);
    assert.match(posted.error, new RegExp(`GitHub answered ${code} for /pulls/authored`));
    assert.deepEqual([posted.authored, posted.reviewRequested, posted.deferred, posted.conflicts], [[], [], [], []]);
  }
});

test("a failing reviews request is an error, not an empty review section", () => {
  const { posted } = serve(routes({ ...quietInbox, "/pulls/authored": ok(dashboard([row()])), "/pulls/reviews": status(500) }));
  assert.equal(posted.signedOut, false);
  assert.match(posted.error, /GitHub answered 500 for \/pulls\/reviews/);
  assert.deepEqual([posted.authored, posted.reviewRequested], [[], []]);
});

test("a failing second page of authored is an error", () => {
  const { posted, requests } = serve(routes({ ...quietInbox, "/pulls/authored": ok(dashboard([row()], 2, 1)), "/pulls/authored?page=2": status(503) }));
  assert.ok(requests.includes("/pulls/authored?page=2"));
  assert.equal(posted.signedOut, false);
  assert.match(posted.error, /GitHub answered 503 for \/pulls\/authored\?page=2/);
  assert.deepEqual(posted.authored, []);
});

test("a payload missing the expected keys is an error, not an empty success", () => {
  const missingRoute = serve(routes({ ...quietInbox, "/pulls/authored": ok({ payload: {} }), "/pulls/reviews": ok(dashboard([])) })).posted;
  assert.equal(missingRoute.signedOut, false);
  assert.match(missingRoute.error, /pulls\/authored has a shape Ardia does not read/);
  const reviewMissing = serve(routes({ ...quietInbox, "/pulls/authored": ok(dashboard([])), "/pulls/reviews": ok({ results: [] }) })).posted;
  assert.equal(reviewMissing.signedOut, false);
  assert.match(reviewMissing.error, /pulls\/reviews has a shape Ardia does not read/);
});

test("a 200 page that is not JSON is an error", () => {
  const { posted } = serve(routes({ ...quietInbox, "/pulls/authored": { status: 200, body: "<html>Sign in</html>" } }));
  assert.equal(posted.signedOut, false);
  assert.match(posted.error, /GitHub sent a page that is not JSON for \/pulls\/authored/);
  assert.deepEqual(posted.authored, []);
});

test("a login redirect after the first request is an error, not a silent empty section", () => {
  const document = { querySelector: () => ({ content: "octofixture" }), location: { pathname: "/pulls/authored" } };
  const answers = {
    "/pulls/authored": dashboard([row()]),
    "/pulls/reviews": "redirect",
  };
  class MidReadXHR {
    open(method, url) {
      this.url = url;
    }
    setRequestHeader() {}
    send() {
      const hit = answers[this.url] ?? answers[this.url.split("?")[0]];
      if (hit === "redirect") {
        this.status = 200;
        this.responseText = "<html></html>";
        this.responseURL = "https://github.com/login";
        return;
      }
      this.status = hit ? 200 : 404;
      this.responseText = hit ? JSON.stringify(hit) : "";
      this.responseURL = hit ? `https://github.com${this.url}` : "https://github.com/login";
    }
  }
  let posted;
  new Function("post", "document", "XMLHttpRequest", SCRIPT)((kind, json) => (posted = JSON.parse(json)), document, MidReadXHR);
  assert.equal(posted.signedOut, false);
  assert.ok(posted.error);
});

test("a page without the login marker that did not land on the login page is an error", () => {
  const document = { querySelector: () => null, location: { pathname: "/pulls/authored" } };
  let posted;
  new Function("post", "document", "XMLHttpRequest", SCRIPT)((kind, json) => (posted = JSON.parse(json)), document, class {});
  assert.equal(posted.signedOut, false);
  assert.ok(posted.error);
});
