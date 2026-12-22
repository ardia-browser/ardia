(async () => {
  const root = "https://github.com";
  if (location.origin !== root) return null;
  const meta = name => document.querySelector(`meta[name="${name}"]`)?.content;
  const pageRepo = meta("octolytics-dimension-repository_nwo");
  const item = location.pathname.match(/^\/([\w-]+\/[\w.-]+)\/(pull|issues)\/(\d+)(?:\/|$)/);
  const rows = [];
  const add = (title, detail, url, mark, badge = "") => rows.push({ title, detail, url, mark, badge });
  const summary = (...parts) => parts.filter(Boolean).join(" · ");
  const count = (n, noun) => Number.isInteger(n) ? n + " " + noun + (n === 1 ? "" : "s") : "";
  const state = pr => {
    if (/(?:CLOSED|MERGED)$/.test(pr.state)) return pr.state.endsWith("MERGED") ? "Merged" : "Closed";
    const value = pr.isDraft ? "DRAFT" : (pr.displayState || pr.state || "").split("_").pop();
    return { OPEN: "Open", CLOSED: "Closed", MERGED: "Merged", DRAFT: "Draft" }[value] || "";
  };
  const validRepo = name => /^[\w-]+\/(?!\.{1,2}$)[\w.-]+$/.test(name);
  const pull = (pr, detail, repo) => {
    if (!pr?.title || !Number.isSafeInteger(pr.number) || pr.number < 1 || !validRepo(repo)) return;
    const badge = state(pr);
    add(pr.title, detail, `${root}/${repo}/pull/${pr.number}`, badge.toLowerCase(), badge);
  };

  if (item) {
    const [, repo, type, number] = item;
    const url = `${root}/${repo}/${type}/${number}`;
    const label = `${repo} #${number}`;
    let payload;
    for (const data of document.querySelectorAll('script[data-target="react-app.embeddedData"]')) {
      try {
        const candidate = JSON.parse(data.textContent).payload;
        if (type === "pull" ? candidate?.pullRequestsLayoutRoute : candidate?.issueViewerRoute) {
          payload = candidate;
          break;
        }
      } catch {}
    }
    const layout = payload?.pullRequestsLayoutRoute;
    const legacy = selector => document.querySelector(".gh-header-meta " + selector)?.textContent.trim();
    const title = document.querySelector(".gh-header-title .js-issue-title")?.textContent.trim();
    const fallback = title && document.querySelector(".gh-header-title")?.textContent.trim().endsWith("#" + number) ? {
      title, number: Number(number), repository: { nameWithOwner: pageRepo }, state: legacy(".State")?.toUpperCase(),
      author: { login: legacy(".author") }, baseBranch: legacy(".base-ref"), headBranch: legacy(".head-ref"),
    } : null;
    const record = type === "pull" ? (layout?.pullRequest ?? fallback) : payload?.issueViewerRoute?.data?.repository?.issue;
    const owner = layout ? `${layout.repository?.ownerLogin}/${layout.repository?.name}` : record?.repository?.nameWithOwner;
    if (String(record?.number) !== number || owner?.toLowerCase() !== repo.toLowerCase()) return null;
    const author = record.author?.login && "@" + record.author.login;

    if (type === "pull") {
      pull(record, summary(author, count(record.commitsCount, "commit")), repo);
      const sha = record.headSha;
      const icon = /^[a-f0-9]{40}$/i.test(sha) && document.querySelector(`[data-url$="commit_status_icon?oid=${sha}"] summary [aria-label]`);
      const checks = document.querySelector('a[href$="/checks"]')?.textContent.match(/[\d,]+/)?.[0];
      const result = icon && icon.getAttribute("aria-label");
      if (result || checks) {
        const colors = result ? icon.closest("summary")?.classList : null;
        const mark = colors?.contains("color-fg-success") ? "passed" : colors?.contains("color-fg-danger") ? "failed" :
          colors?.contains("color-fg-attention") ? "pending" : "checks";
        add("Checks", result || (checks === "0" ? "No checks" : checks + " total"), url + "/checks", mark);
      }
      const sidebar = document.querySelector('[data-channel-event-name="reviewers_updated"]');
      if (sidebar) {
        const text = selector => Array.from(sidebar.querySelectorAll(selector), node => node.textContent.trim());
        const reviews = text("tool-tip").filter(t => /approved|requested changes|requested review|left (a review|review comments)|commented/i.test(t));
        add("Reviewers", summary(...reviews) || text("a.assignee").join(", ") || "No reviews", url, "review");
      }
      if (record.headBranch && record.baseBranch) add("Branches", `${record.headBranch} → ${record.baseBranch}`, url + "/files", "branch");
    } else {
      const labels = (record.labels?.edges || []).map(edge => edge.node?.name);
      add(record.title, summary(author, count(record.totalCommentsCount, "comment"), ...labels), url, "issue", state(record));
      for (const pr of (record.linkedPullRequests?.nodes || []).slice(0, 4)) {
        pull(pr, "Linked PR #" + pr.number, pr.repository?.nameWithOwner ?? repo);
      }
    }
    return { label, rows, empty: "" };
  }

  const dashboard = !pageRepo;
  const label = dashboard ? "Your pull requests" : pageRepo;
  const page = { label, rows, empty: "No open pull requests" };
  if (dashboard && !meta("user-login")) return { ...page, empty: "Sign in to see your pull requests" };
  if (pageRepo && !validRepo(pageRepo)) return null;
  try {
    const response = await fetch(root + (dashboard ? "/pulls/authored" : "/" + pageRepo + "/pulls"), {
      headers: { Accept: "application/json" }, mode: "same-origin", redirect: "error", signal: AbortSignal.timeout(2500),
    });
    if (!response.ok) throw new Error();
    const { payload } = await response.json();
    const pulls = (dashboard ? payload?.pullsDashboardSurfaceContentRoute : payload?.repoPullsDashboardContentRoute)?.results;
    if (!Array.isArray(pulls)) throw new Error();
    for (const pr of pulls) {
      if (!pr || !["Open", "Draft"].includes(state(pr))) continue;
      const by = pr.author?.displayLogin;
      const ref = (dashboard ? pr.repoNameWithOwner : "") + "#" + pr.number;
      pull(pr, summary(ref, !dashboard && by && "@" + by, pr.commentCount && count(pr.commentCount, "comment")), pageRepo || pr.repoNameWithOwner);
      if (rows.length === 5) break;
    }
    return { ...page, cacheEmpty: true };
  } catch {
    return { ...page, empty: "Couldn't load pull requests" };
  }
})
