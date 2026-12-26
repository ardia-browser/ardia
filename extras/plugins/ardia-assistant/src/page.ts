export type Page = {
  url: string;
  title: string;
  text: string;
};

const TEXT_ROLES = new Set([
  "statictext",
  "text",
  "paragraph",
  "heading",
  "listitem",
  "cell",
  "caption",
  "code",
  "emphasis",
  "strong",
  "time",
  "term",
  "definition",
  "blockquote",
]);

export function hostOf(url: string): string {
  const match = /^[a-z][a-z0-9+.-]*:\/\/([^/?#]+)/i.exec(url);
  return match ? match[1] : url;
}

export function textOf(snapshot: unknown, limit: number): string {
  const result = object(snapshot);
  const rows: unknown[] = [];
  for (const key of ["refs", "added", "changed", "unchanged"]) {
    const list = result[key];
    if (Array.isArray(list)) rows.push(...list);
  }
  const parts: string[] = [];
  let size = 0;
  let last = "";
  for (const row of rows) {
    const item = object(row);
    if (item.redacted === true) continue;
    const role = text(item.role).toLowerCase();
    if (!TEXT_ROLES.has(role)) continue;
    const name = text(item.name).replace(/\s+/g, " ").trim();
    if (!name || name === last) continue;
    last = name;
    parts.push(name);
    size += name.length + 1;
    if (size >= limit) break;
  }
  return parts.join("\n");
}

function object(value: unknown): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return {};
  return value as Record<string, unknown>;
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}
