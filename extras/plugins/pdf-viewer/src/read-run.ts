import { partitionPoint } from "./layout.ts";

export const RUNWAY = 60_000;
export const RUN_EDGE = 15_000;
export const RUN_AHEAD = 700;
export const RUN_BEHIND = 500;

export type Run = { first: number; end: number; y: number };
export type RunView = { top: number; height: number };
export type RunPages = { count: number; has: (page: number) => boolean; known: (page: number) => number | null; guess: (page: number) => number };

export function startRun(page: number): Run {
  return { first: page, end: page, y: page === 0 ? 0 : RUNWAY / 2 };
}

const highOf = (pages: RunPages, page: number): number => pages.known(page) ?? pages.guess(page);

export function runBottom(run: Run, pages: RunPages): number {
  let y = run.y;
  for (let page = run.first; page < run.end; page++) y += highOf(pages, page);
  return y;
}

export function advanceRun(run: Run, view: RunView, pages: RunPages, whole: boolean): { run: Run; shift: number } {
  let { first, end, y } = run;
  let bottom = runBottom(run, pages);
  const foot = view.top + view.height;
  while (end < pages.count && pages.has(end) && (whole || bottom < foot + RUN_AHEAD)) bottom += highOf(pages, end++);
  if (!whole) {
    while (end - first > 1 && bottom - highOf(pages, end - 1) > foot + 2 * RUN_AHEAD) bottom -= highOf(pages, --end);
    for (let high = pages.known(first); end - first > 1 && high !== null && y + high < view.top - 2 * RUN_BEHIND; high = pages.known(first)) {
      y += high;
      first++;
    }
  }
  for (let high = first > 0 && pages.has(first - 1) ? pages.known(first - 1) : null; high !== null && (whole || y > view.top - RUN_BEHIND); high = first > 0 && pages.has(first - 1) ? pages.known(first - 1) : null) {
    y -= high;
    first--;
  }
  const shift = first === 0 ? -y : y < RUN_EDGE || y > RUNWAY - RUN_EDGE ? RUNWAY / 2 - y : 0;
  return { run: { first, end, y: y + shift }, shift };
}

export function exactRun(tops: readonly number[], view: RunView): Run {
  const last = tops.length - 1;
  const first = Math.max(0, Math.min(last - 1, partitionPoint(last, (page) => tops[page + 1] <= view.top - RUN_AHEAD)));
  const end = Math.max(first + 1, partitionPoint(last, (page) => tops[page] < view.top + view.height + RUN_AHEAD));
  return { first, end, y: tops[first] };
}

export function unmeasured(run: Run, pages: RunPages, whole: boolean, most: number): number[] {
  const wanted: number[] = [];
  const add = (page: number) => {
    if (wanted.length < most && pages.has(page) && pages.known(page) === null) wanted.push(page);
  };
  if (run.first > 0) add(run.first - 1);
  if (!whole) for (let page = run.first; page < run.end; page++) add(page);
  return wanted;
}

export function runPageAt(run: Run, pages: RunPages, y: number): number {
  let bottom = run.y;
  for (let page = run.first; page < run.end; page++) {
    bottom += highOf(pages, page);
    if (y < bottom) return page;
  }
  return Math.max(run.first, run.end - 1);
}
