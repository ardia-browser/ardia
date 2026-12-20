(async () => {
  const rows = [];
  const seen = new Set();
  const text = el => el?.textContent?.replace(/\s+/g, " ").trim().slice(0, 180) || "";
  const add = (title, detail, path, badge = "") => {
    if (!title || !path || rows.length >= 5) return;
    if (!URL.canParse(path, location.href)) return;
    const url = new URL(path, location.href);
    if (url.origin !== location.origin || seen.has(url.href)) return;
    seen.add(url.href);
    rows.push({ title: String(title).slice(0, 180), detail, badge, url: url.href });
  };
  if (location.hostname === "news.ycombinator.com") {
    for (const story of document.querySelectorAll("tr.athing")) {
      const title = text(story.querySelector(".titleline > a"));
      if (!title) continue;
      const meta = story.nextElementSibling;
      const score = text(meta?.querySelector(".score"));
      const comments = text(Array.from(meta?.querySelectorAll(".subline a") || []).at(-1));
      const source = text(story.querySelector(".sitestr"));
      const discussion = /comment|discuss/.test(comments) ? comments : "";
      if (/^\d+$/.test(story.id)) {
        add(title, [source, discussion].filter(Boolean).join(" · "), "/item?id=" + story.id, score.replace(/ points?$/, " pts"));
      }
      if (rows.length === 5) break;
    }
    return { label: "Discussions", rows, empty: "Open a story list to see discussions" };
  }
  const figma = location.hostname === "www.figma.com";
  if (!figma && !["app.notion.com", "notion.so", "www.notion.so"].includes(location.hostname)) return null;
  const readLinks = () => {
    const links = figma ? 'a[href*="/design/"], a[href*="/file/"], a[href*="/board/"], a[href*="/slides/"]' :
      '.notion-sidebar a[href], a.notion-page-block, .notion-page-block a[href]';
    for (const link of document.querySelectorAll(links)) {
      if (!link.href || !URL.canParse(link.href, location.href)) continue;
      const url = new URL(link.href, location.href);
      if (figma ? !/^\/(design|file|board|slides)\/[^/]+/.test(url.pathname) : !/[a-f0-9]{32}$/i.test(url.pathname)) continue;
      const title = text(link.querySelector('[data-testid="file-name"], .notranslate')) || text(link) || link.getAttribute("aria-label");
      add(title, figma ? (url.pathname.startsWith("/board/") ? "FigJam" : "Figma") : "Notion", url);
      if (rows.length === 5) break;
    }
  };
  if (!figma) {
    readLinks();
    if (rows.length) return { label: "Workspace pages", rows, empty: "" };
  }
  const options = { mode: "same-origin", redirect: "error", signal: AbortSignal.timeout(3200) };
  const query = async (path, body) => {
    const request = body ? { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) } : {};
    const response = await fetch(path, { ...options, ...request });
    if (!response.ok) throw new Error();
    return response.json();
  };
  const recent = async () => {
    if (figma) {
      const data = await query("/api/recent_files");
      return data.meta.recent_files.map(file => ({
        title: file.name || "Untitled",
        path: /^[a-zA-Z0-9_-]+$/.test(file.key || "") && "/file/" + file.key,
        time: Date.parse(file.touched_at || file.updated_at),
      }));
    }
    const { recordMap } = await query("/api/v3/loadUserContent", {});
    const spaces = Object.keys(recordMap.space || {});
    if (spaces.length !== 1) return [];
    const [spaceId] = spaces;
    const { pages } = await query("/api/v3/getRecentPageVisits", { spaceId });
    return pages.map(page => ({
      title: page.name || "Untitled",
      path: /^[a-f0-9-]{32,36}$/i.test(page.id) && "/p/" + page.id.replaceAll("-", ""),
      time: Number(page.visitedAt),
    }));
  };
  const items = await recent().catch(() => []);
  const date = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
  for (const item of items.sort((a, b) => (b.time || 0) - (a.time || 0))) {
    const touched = new Date(item.time);
    const when = item.time && Number.isFinite(touched.getTime()) ? date.format(touched) : "";
    add(item.title, "", item.path, when);
    if (rows.length === 5) break;
  }
  if (rows.length) return { label: figma ? "Recent files" : "Recent pages", rows, empty: "" };
  if (figma) readLinks();
  return { label: figma ? "Files in this view" : "Workspace pages", rows, empty: figma ? "Open your file browser to see files" : "Open the sidebar to see pages" };
})
