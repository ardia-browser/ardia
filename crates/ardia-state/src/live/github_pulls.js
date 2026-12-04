post('result', JSON.stringify((() => {
  let loggedOut = false;
  let error = null;
  const fail = (problem) => { error = error || problem; };
  const getJson = (path) => {
    const xhr = new XMLHttpRequest();
    xhr.open('GET', path, false);
    xhr.setRequestHeader('Accept', 'application/json');
    try { xhr.send(); } catch (e) { fail('The request to ' + path + ' failed'); return null; }
    if ((xhr.responseURL || '').indexOf('/login') !== -1) { loggedOut = true; fail('GitHub signed the profile out during the read'); return null; }
    if (xhr.status !== 200) { fail('GitHub answered ' + xhr.status + ' for ' + path); return null; }
    try { return JSON.parse(xhr.responseText); } catch (e) { fail('GitHub sent a page that is not JSON for ' + path); return null; }
  };
  const pick = (json, keys) => {
    let cur = json;
    for (const key of keys) { if (!cur || typeof cur !== 'object' || !(key in cur)) return undefined; cur = cur[key]; }
    return cur;
  };
  const list = (json, keys, what) => {
    const rows = pick(json, keys);
    if (!Array.isArray(rows)) { fail(what + ' has a shape Ardia does not read'); return []; }
    if (!rows.every((r) => r && typeof r === 'object')) { fail(what + ' has a row Ardia does not read'); return []; }
    return rows;
  };
  const slimLabels = (r) => {
    if (!Array.isArray(r.labels)) return [];
    return r.labels
      .map((l) => (l && typeof l === 'object') ? { name: l.name, color: l.color } : null)
      .filter((l) => l && typeof l.name === 'string' && typeof l.color === 'string');
  };
  const slim = (r) => (r.id ? slimRow(r) : (fail('a pull request has no id'), null));
  const slimRow = (r) => ({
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
    labels: slimLabels(r),
  });
  const slimDeferred = (r) => ({ id: r.id, review: r.reviewDecisionState || null });
  const login = document.querySelector('meta[name="user-login"]')?.content;
  if (!login) {
    const landed = (document.location && document.location.pathname) || '';
    return landed.indexOf('/login') !== -1 ? { signedOut: true } : { signedOut: false, error: 'GitHub did not show a signed-in page', authored: [], reviewRequested: [], deferred: [], conflicts: [] };
  }
  const MAX_PAGES = 4;
  const DASHBOARD_KEYS = ['payload', 'pullsDashboardSurfaceContentRoute', 'results'];
  const listAll = (first, path) => {
    const out = [];
    for (let page = 1; page <= MAX_PAGES; page++) {
      const json = page === 1 ? first : getJson(path + '?page=' + page);
      if (!json) break;
      const rows = list(json, DASHBOARD_KEYS, path).map(slim).filter(Boolean);
      out.push(...rows);
      const info = pick(json, ['payload', 'pullsDashboardSurfaceContentRoute', 'pageInfo']) || {};
      if (!rows.length || Number(info.currentPage) !== page || !(Number(info.totalPages) > page)) break;
    }
    return out;
  };
  const authoredJson = getJson('/pulls/authored');
  if (!authoredJson) return loggedOut ? { signedOut: true } : { signedOut: false, login, error: error || 'GitHub did not answer', authored: [], reviewRequested: [], deferred: [], conflicts: [] };
  const authored = listAll(authoredJson, '/pulls/authored');
  const reviewsJson = getJson('/pulls/reviews');
  const reviewRequested = reviewsJson ? listAll(reviewsJson, '/pulls/reviews') : [];
  const conflicts = [];
  for (const filter of ['waiting-for-review', 'ready-to-merge']) {
    const json = getJson('/pulls/inbox/queries?filter=' + filter + '&max_pr_age=1m');
    if (!json) continue;
    for (const r of list(json, ['payload', 'pullsInboxSurfaceContentRoute', 'results'], 'the inbox')) {
      if (r.id && r.category === 'MERGE_CONFLICTS' && conflicts.indexOf(r.id) === -1) conflicts.push(r.id);
    }
  }
  const deferred = [];
  const ids = [].concat(authored, reviewRequested).map((r) => r.id).filter(Boolean);
  for (let i = 0; i < ids.length; i += 25) {
    const chunk = ids.slice(i, i + 25);
    const json = getJson('/pulls/inbox/deferred?page=1&' + chunk.map((id) => 'ids[]=' + encodeURIComponent(id)).join('&'));
    if (!json) continue;
    deferred.push(...list(json, ['payload', 'pullsInboxSurfaceContentDeferredData', 'results'], 'the review decisions').map(slimDeferred));
  }
  return error ? { signedOut: false, login, error, authored: [], reviewRequested: [], deferred: [], conflicts: [] } : { signedOut: false, login, authored, reviewRequested, deferred, conflicts };
})()))
