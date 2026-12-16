export interface Range {
  first: number;
  last: number;
}

export type PlanItem = { kind: "row"; index: number } | { kind: "gap"; rows: number };

/** The rows to draw for a scroll position, `last` not included. Unmeasured (0) draws all. */
export function visibleRange(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  count: number,
  overscan: number,
): Range {
  if (viewportHeight <= 0) return { first: 0, last: count };
  const first = Math.floor(scrollTop / rowHeight) - overscan;
  const last = Math.ceil((scrollTop + viewportHeight) / rowHeight) + overscan;
  return { first: Math.min(count, Math.max(0, first)), last: Math.min(count, Math.max(0, last)) };
}

/** Rows to draw in order (the range plus pinned ones outside it), with gaps counted in rows. */
export function renderPlan(range: Range, count: number, pinned: readonly number[]): PlanItem[] {
  const outside = [...new Set(pinned)]
    .filter((index) => index >= 0 && index < count && (index < range.first || index >= range.last))
    .sort((a, b) => a - b);
  const plan: PlanItem[] = [];
  let cursor = 0;
  const skipTo = (index: number) => {
    if (index > cursor) plan.push({ kind: "gap", rows: index - cursor });
    cursor = index;
  };
  const draw = (index: number) => {
    skipTo(index);
    plan.push({ kind: "row", index });
    cursor = index + 1;
  };
  for (const index of outside) if (index < range.first) draw(index);
  skipTo(range.first);
  for (let index = range.first; index < range.last; index++) draw(index);
  for (const index of outside) if (index >= range.last) draw(index);
  skipTo(count);
  return plan;
}

/** The scrollTop that brings row `index` fully below the sticky header, or null if it is. */
export function scrollTopToShow(
  index: number,
  rowHeight: number,
  headHeight: number,
  scrollTop: number,
  viewportHeight: number,
): number | null {
  if (viewportHeight <= 0) return null;
  const top = headHeight + index * rowHeight;
  const bottom = top + rowHeight;
  if (top < scrollTop + headHeight) return index * rowHeight;
  if (bottom > scrollTop + viewportHeight) return bottom - viewportHeight;
  return null;
}
