import type { ProcessRow } from "./types";

export interface TreeRow {
  row: ProcessRow;
  depth: number;
  hasChildren: boolean;
  expanded: boolean;
}

/**
 * Flattens processes into parent → child order for the hierarchical view.
 * Siblings are sorted with `compare`. When `keep` is given (search results),
 * only matching rows and their ancestors are shown, all expanded.
 */
export function flattenTree(
  rows: ProcessRow[],
  compare: (a: ProcessRow, b: ProcessRow) => number,
  collapsed: Set<number>,
  keep?: Set<number>,
): TreeRow[] {
  const byPid = new Map(rows.map((r) => [r.pid, r]));
  const children = new Map<number, ProcessRow[]>();
  const roots: ProcessRow[] = [];
  for (const r of rows) {
    const parent = r.ppid !== r.pid ? byPid.get(r.ppid) : undefined;
    if (parent) {
      const list = children.get(parent.pid) ?? [];
      list.push(r);
      children.set(parent.pid, list);
    } else {
      roots.push(r);
    }
  }

  let visible: Set<number> | undefined;
  if (keep) {
    visible = new Set();
    for (const pid of keep) {
      let cur = byPid.get(pid);
      const seen = new Set<number>();
      while (cur && !seen.has(cur.pid)) {
        seen.add(cur.pid);
        visible.add(cur.pid);
        cur = cur.ppid !== cur.pid ? byPid.get(cur.ppid) : undefined;
      }
    }
  }

  const out: TreeRow[] = [];
  const walk = (list: ProcessRow[], depth: number, guard: Set<number>) => {
    list.sort(compare);
    for (const r of list) {
      if (visible && !visible.has(r.pid)) continue;
      if (guard.has(r.pid)) continue;
      const kids = (children.get(r.pid) ?? []).filter((k) => !visible || visible.has(k.pid));
      const expanded = visible ? true : !collapsed.has(r.pid);
      out.push({ row: r, depth, hasChildren: kids.length > 0, expanded });
      if (kids.length && expanded) {
        const next = new Set(guard);
        next.add(r.pid);
        walk(kids, depth + 1, next);
      }
    }
  };
  walk(roots, 0, new Set());
  return out;
}
