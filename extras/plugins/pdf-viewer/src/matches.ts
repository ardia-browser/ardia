import { partitionPoint } from "./layout.ts";
import type { FindMatch } from "./types.ts";

const before = (a: FindMatch, b: FindMatch): boolean => a.page < b.page || (a.page === b.page && a.index < b.index);

export function addMatches(matches: FindMatch[], found: readonly FindMatch[], active: number): number {
  let chosen = active;
  let start = 0;
  while (start < found.length) {
    let end = start + 1;
    while (end < found.length && found[end].page === found[start].page && before(found[end - 1], found[end])) end++;
    const run = found.slice(start, end);
    const last = matches[matches.length - 1];
    if (!last || before(last, run[0])) {
      for (const match of run) matches.push(match);
    } else {
      const at = partitionPoint(matches.length, (index) => before(matches[index], run[0]));
      matches.splice(at, 0, ...run);
      if (chosen >= at) chosen += run.length;
    }
    start = end;
  }
  return chosen;
}

export function firstMatchFrom(matches: readonly FindMatch[], page: number): number {
  return partitionPoint(matches.length, (index) => matches[index].page < page);
}

export function matchesOn(matches: readonly FindMatch[], page: number): FindMatch[] {
  const from = firstMatchFrom(matches, page);
  let to = from;
  while (to < matches.length && matches[to].page === page) to++;
  return matches.slice(from, to);
}
