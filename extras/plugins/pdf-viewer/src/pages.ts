export type PageOrder = ReadonlyArray<number | null>;

export function orderAfterDelete(count: number, pages: readonly number[]): PageOrder {
  const gone = new Set(pages);
  return Array.from({ length: count }, (_, page) => page).filter((page) => !gone.has(page));
}

export function orderAfterInsert(count: number, at: number, added: number): PageOrder {
  const before = Array.from({ length: at }, (_, page) => page);
  const after = Array.from({ length: Math.max(0, count - at) }, (_, page) => at + page);
  return [...before, ...Array.from({ length: added }, () => null), ...after];
}

export function inverseOrder(order: PageOrder, count: number): PageOrder {
  const back: Array<number | null> = Array.from({ length: count }, () => null);
  order.forEach((old, page) => {
    if (old !== null && old < count && back[old] === null) back[old] = page;
  });
  return back;
}

export function follow(order: PageOrder, page: number): number {
  const at = order.indexOf(page);
  if (at >= 0) return at;
  for (let before = page - 1; before >= 0; before--) {
    const near = order.indexOf(before);
    if (near >= 0) return Math.min(order.length - 1, near + 1);
  }
  return 0;
}
