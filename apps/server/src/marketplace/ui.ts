import { desc, eq, inArray } from "drizzle-orm";
import { Elysia } from "elysia";
import { getSessionUser, type AppAuth } from "../auth/index.ts";
import type { ServerConfig } from "../config.ts";
import type { AppDatabase } from "../db/client.ts";
import { pluginArtifacts, pluginReleases, plugins } from "../db/schema.ts";
import { loadTierCatalogData } from "./catalog.ts";

function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function renderShell(title: string, body: string, status = 200): Response {
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(title)} · Ardia Plugins</title>
<style>
  :root { color-scheme: light dark; --bg: #0b0c0f; --card: #14161c; --fg: #f2f4f8; --muted: #98a2b3; --border: #242834; --accent: #3b82f6; --ok: #10b981; --purple: #a855f7; }
  @media (prefers-color-scheme: light) { :root { --bg: #f8fafc; --card: #ffffff; --fg: #0f172a; --muted: #64748b; --border: #e2e8f0; --accent: #2563eb; --ok: #059669; --purple: #7c3aed; } }
  * { box-sizing: border-box; }
  body { margin: 0; font-family: system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.5; }
  .wrap { max-width: 960px; margin: 0 auto; padding: 32px 20px 64px; }
  header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 16px; margin-bottom: 28px; border-bottom: 1px solid var(--border); padding-bottom: 18px; }
  .brand { font-weight: 600; font-size: 18px; color: var(--fg); text-decoration: none; }
  nav { display: flex; flex-wrap: wrap; gap: 14px; align-items: center; font-size: 14px; }
  nav a { color: var(--muted); text-decoration: none; }
  nav a:hover { color: var(--fg); }
  .pill { display: inline-block; font-size: 11px; font-weight: 600; padding: 2px 8px; border-radius: 99px; border: 1px solid var(--border); }
  .pill-official { color: var(--accent); border-color: color-mix(in srgb, var(--accent) 40%, transparent); }
  .pill-community { color: var(--purple); border-color: color-mix(in srgb, var(--purple) 40%, transparent); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 14px; }
  .card { background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 16px; display: flex; flex-direction: column; gap: 8px; text-decoration: none; color: inherit; }
  .card:hover { border-color: var(--accent); }
  .card-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .card-title { font-weight: 600; font-size: 15px; }
  .muted { color: var(--muted); font-size: 13px; }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; background: color-mix(in srgb, var(--border) 45%, transparent); padding: 2px 6px; border-radius: 5px; }
  .search { display: flex; gap: 8px; margin-bottom: 20px; }
  .search input { flex: 1; padding: 10px 12px; border-radius: 8px; border: 1px solid var(--border); background: var(--card); color: var(--fg); font-size: 14px; }
  .search button { padding: 10px 16px; border-radius: 8px; border: none; background: var(--accent); color: #fff; font-weight: 600; cursor: pointer; }
  table { width: 100%; border-collapse: collapse; margin-top: 12px; font-size: 13px; }
  th, td { text-align: left; padding: 10px; border-bottom: 1px solid var(--border); }
  th { color: var(--muted); font-weight: 500; }
</style>
</head>
<body>
<div class="wrap">
${body}
</div>
</body>
</html>`;
  return new Response(html, {
    status,
    headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
  });
}

export function createMarketplaceUiRoutes(deps: { db: AppDatabase; auth: AppAuth; config: ServerConfig }) {
  const { db, auth } = deps;

  return new Elysia({ name: "marketplace-ui" })
    .get("/plugins", async ({ query, request }) => {
      const actor = await getSessionUser(auth, request.headers);
      const q = typeof query.q === "string" ? query.q.trim().toLowerCase() : "";
      const official = await loadTierCatalogData(db, "official");
      const community = await loadTierCatalogData(db, "community");
      const all = [...official.catalogPlugins, ...community.catalogPlugins].filter((plugin) => {
        if (!q) return true;
        return [plugin.name, plugin.title, plugin.blurb, ...plugin.keywords]
          .join(" ")
          .toLowerCase()
          .includes(q);
      });

      const cards = all
        .map(
          (p) => `<a class="card" href="/plugins/${encodeURIComponent(p.name)}">
            <div class="card-head">
              <span class="card-title">${escapeHtml(p.title)}</span>
              <span class="pill ${p.tier === "official" ? "pill-official" : "pill-community"}">${escapeHtml(p.tier)}</span>
            </div>
            <div class="muted">${escapeHtml(p.blurb || "Ardia plugin")}</div>
            <div class="muted"><code>${escapeHtml(p.name)}</code> · v${escapeHtml(p.version)}</div>
          </a>`,
        )
        .join("");

      const accountNav = actor && !actor.isAnonymous
        ? `<span>${escapeHtml(actor.email)} (${escapeHtml(actor.role)})</span>${actor.role === "admin" || actor.role === "owner" ? '<a href="/admin">Admin</a>' : ""}`
        : '<a href="/admin/sign-in">Sign in</a>';

      return renderShell(
        "Marketplace",
        `<header>
          <a class="brand" href="/">Ardia</a>
          <nav>
            <a href="/docs">Docs</a>
            <a href="/plugins">Plugins</a>
            <a href="/api/plugins/v1/official/catalog.json">Official JSON</a>
            <a href="/api/plugins/v1/community/catalog.json">Community JSON</a>
            ${accountNav}
          </nav>
        </header>
        <h1>Plugin Marketplace</h1>
        <p class="muted">Signed official &amp; curated community plugins backed by GitHub Releases and verified direct links.</p>
        <form class="search" method="get" action="/plugins">
          <input type="search" name="q" value="${escapeHtml(q)}" placeholder="Search plugins..." />
          <button type="submit">Search</button>
        </form>
        <div class="grid">${cards || '<p class="muted">No matching plugins yet.</p>'}</div>`,
      );
    })
    .get("/plugins/:slug", async ({ params }) => {
      const found = await db.select().from(plugins).where(eq(plugins.slug, params.slug)).limit(1);
      const plugin = found[0];
      if (!plugin) {
        return renderShell("Not found", `<h1>Plugin not found</h1><p><a href="/plugins">Back to marketplace</a></p>`, 404);
      }
      const releases = await db
        .select()
        .from(pluginReleases)
        .where(eq(pluginReleases.pluginSlug, plugin.slug))
        .orderBy(desc(pluginReleases.createdAt));
      const publishedIds = releases.filter((r) => r.status === "published").map((r) => r.id);
      const allArtifacts = publishedIds.length
        ? await db.select().from(pluginArtifacts).where(inArray(pluginArtifacts.releaseId, publishedIds))
        : [];
      const byRelease = new Map<string, (typeof allArtifacts)[number][]>();
      for (const a of allArtifacts) {
        const list = byRelease.get(a.releaseId) ?? [];
        list.push(a);
        byRelease.set(a.releaseId, list);
      }

      const rows = releases
        .filter((r) => r.status === "published")
        .map((r) => {
          const arts = (byRelease.get(r.id) ?? [])
            .map((a) => `<code>${escapeHtml(a.platform)}</code> (${escapeHtml(a.sha256.slice(0, 12))}…)`)
            .join(", ");
          return `<tr>
            <td><strong>${escapeHtml(r.version)}</strong></td>
            <td>v${r.manifestVersion}${r.requires ? ` · Ardia ≥ ${escapeHtml(r.requires)}` : ""}</td>
            <td>${escapeHtml(r.sourceType)}${r.sourceRef ? ` (<code>${escapeHtml(r.sourceRef)}</code>)` : ""}</td>
            <td>${arts || "—"}</td>
          </tr>`;
        })
        .join("");

      return renderShell(
        plugin.title,
        `<header>
          <a class="brand" href="/plugins">← Marketplace</a>
          <span class="pill ${plugin.tier === "official" ? "pill-official" : "pill-community"}">${escapeHtml(plugin.tier)}</span>
        </header>
        <h1>${escapeHtml(plugin.title)}</h1>
        <p class="muted">${escapeHtml(plugin.blurb)}</p>
        <p class="muted">Slug: <code>${escapeHtml(plugin.slug)}</code>${plugin.sourceRepo ? ` · Repo: <code>${escapeHtml(plugin.sourceRepo)}</code>` : ""}</p>
        <h2>Published releases</h2>
        <table>
          <thead><tr><th>Version</th><th>Compatibility</th><th>Source</th><th>Artifacts</th></tr></thead>
          <tbody>${rows || '<tr><td colspan="4" class="muted">No published releases yet.</td></tr>'}</tbody>
        </table>`,
      );
    });
}
