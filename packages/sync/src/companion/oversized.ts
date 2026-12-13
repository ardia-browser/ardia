import type { ScopeState } from "../scopeState.ts";

const oversizedKinds = new Map([
  ["tabs", "tab list"],
  ["h", "history item"],
  ["bm", "bookmark"],
  ["send", "sent tab"],
  ["dev", "device"],
]);

export function oversizedByKind(scopes: (ScopeState | undefined)[]): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const scope of scopes) {
    if (!scope) continue;
    for (const [key, stamp] of Object.entries(scope.skippedOversized ?? {})) {
      if (scope.records[key]?.h !== stamp) continue;
      const kind = oversizedKinds.get(key.slice(0, key.indexOf(":"))) ?? "item";
      counts[kind] = (counts[kind] ?? 0) + 1;
    }
  }
  return counts;
}
